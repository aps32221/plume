//! CPU rasterizer. The target is cut into horizontal bands that threads render independently.
use super::list::*;
use super::Rect;
use crate::css::color::Rgba;
use crate::css::props::Blend;
use crate::text::GlyphImage;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[inline]
pub fn premul(c: Rgba) -> u32 {
    let a = c.a as u32;
    if a == 255 {
        return 0xff00_0000 | (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32;
    }
    let m = |v: u8| div255(v as u32 * a);
    a << 24 | m(c.r) << 16 | m(c.g) << 8 | m(c.b)
}
#[inline(always)]
fn div255(v: u32) -> u32 {
    let v = v + 128;
    (v + (v >> 8)) >> 8
}
/// All four channels times `a`/255.
#[inline(always)]
pub fn scale(p: u32, a: u32) -> u32 {
    let rb = (p & 0x00ff_00ff) * a + 0x0080_0080;
    let rb = ((rb + ((rb >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
    let ag = ((p >> 8) & 0x00ff_00ff) * a + 0x0080_0080;
    let ag = (ag + ((ag >> 8) & 0x00ff_00ff)) & 0xff00_ff00;
    rb | ag
}
#[inline(always)]
pub fn over(d: u32, s: u32) -> u32 {
    let a = s >> 24;
    if a == 255 {
        s
    } else if a == 0 {
        // Premultiplied transparent pixels may still carry nothing.
        d
    } else {
        s + scale(d, 255 - a)
    }
}

const BAND: i32 = 64;

/// Render `list` into `px` (row-major, `target` in device space, `stride` pixels per row).
pub fn render(list: &List, px: &mut [u32], target: IRect, stride: usize) {
    if target.is_empty() {
        return;
    }
    let n = ((target.h() + BAND - 1) / BAND) as usize;
    let threads = if list.items.len() < 4 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).min(n).min(8) };
    let run = |i: usize, buf: &mut [u32]| {
        let y0 = target.y0 + i as i32 * BAND;
        let r = IRect { x0: target.x0, y0, x1: target.x1, y1: (y0 + BAND).min(target.y1) };
        Band { list, r, layers: vec![], mask: None, cov: vec![] }.run(buf, stride);
    };
    if threads <= 1 {
        for (i, b) in px.chunks_mut(stride * BAND as usize).take(n).enumerate() {
            run(i, b);
        }
        return;
    }
    let bands: Vec<Mutex<Option<&mut [u32]>>> = px.chunks_mut(stride * BAND as usize).take(n).map(|b| Mutex::new(Some(b))).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        let work = || loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= bands.len() {
                break;
            }
            let b = bands[i].lock().unwrap().take().unwrap();
            run(i, b);
        };
        for _ in 1..threads {
            s.spawn(work);
        }
        work();
    });
}

/// Render a list into a new transparent bitmap covering `r`.
pub fn to_bitmap(list: &List, r: IRect) -> Bitmap {
    let (w, h) = (r.w().max(1) as u32, r.h().max(1) as u32);
    let mut px = vec![0u32; w as usize * h as usize].into_boxed_slice();
    render(list, &mut px, r, w as usize);
    Bitmap { w, h, px, opaque: false }
}

struct Layer {
    r: IRect,
    px: Vec<u32>,
    opacity: f32,
    op: LayerOp,
}

struct Band<'a> {
    list: &'a List,
    r: IRect,
    layers: Vec<Layer>,
    /// Coverage of the current complex clip: clip id, its rectangle, one byte per pixel.
    mask: Option<(u32, IRect, Vec<u8>)>,
    cov: Vec<f32>,
}

/// Destination view of one band or layer.
struct Dst<'b> {
    px: &'b mut [u32],
    r: IRect,
    stride: usize,
}
impl Dst<'_> {
    #[inline(always)]
    fn row(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let o = (y - self.r.y0) as usize * self.stride;
        &mut self.px[o + (x0 - self.r.x0) as usize..o + (x1 - self.r.x0) as usize]
    }
}

type Mask<'m> = Option<(&'m IRect, &'m [u8])>;

impl Band<'_> {
    fn run(mut self, buf: &mut [u32], stride: usize) {
        let list = self.list;
        let mut i = 0;
        while i < list.items.len() {
            let it = &list.items[i];
            i += 1;
            let clip = list.clips[it.clip as usize].r;
            match &it.op {
                Op::Hit { .. } => continue,
                Op::Push { bounds, opacity, op } => {
                    let cur = self.layers.last().map_or(self.r, |l| l.r);
                    let r = bounds.intersect(&clip).intersect(&cur);
                    let whole = matches!(op, LayerOp::DstIn | LayerOp::SrcOut | LayerOp::SrcIn | LayerOp::Copy);
                    if r.is_empty() && !whole {
                        // Skip the whole group.
                        let mut depth = 1;
                        while depth > 0 && i < list.items.len() {
                            match list.items[i].op {
                                Op::Push { .. } => depth += 1,
                                Op::Pop => depth -= 1,
                                _ => {}
                            }
                            i += 1;
                        }
                        continue;
                    }
                    let r = if whole { cur } else { r };
                    self.layers.push(Layer { r, px: vec![0; (r.w() * r.h()) as usize], opacity: *opacity, op: *op });
                    continue;
                }
                Op::Pop => {
                    let l = self.layers.pop().unwrap();
                    let has = list.clips[it.clip as usize].shape.is_some() || self.complex(it.clip);
                    if has {
                        self.set_mask(it.clip);
                    }
                    let mask = if has { self.mask.take() } else { None };
                    let mut d = match self.layers.last_mut() {
                        Some(p) => Dst { r: p.r, stride: p.r.w() as usize, px: &mut p.px },
                        None => Dst { r: self.r, stride, px: buf },
                    };
                    composite(&mut d, &l, mask.as_ref().map(|m| (&m.1, &m.2[..])));
                    if has {
                        self.mask = mask;
                    }
                    continue;
                }
                _ => {}
            }
            let r = clip.intersect(&self.layers.last().map_or(self.r, |l| l.r));
            if r.is_empty() {
                continue;
            }
            let complex = self.complex(it.clip);
            if complex {
                self.set_mask(it.clip);
            }
            let mask = if complex { self.mask.take() } else { None };
            let mut cov = std::mem::take(&mut self.cov);
            {
                let mut d = match self.layers.last_mut() {
                    Some(p) => Dst { r: p.r, stride: p.r.w() as usize, px: &mut p.px },
                    None => Dst { r: self.r, stride, px: buf },
                };
                draw(list, &it.op, &mut d, r, mask.as_ref().map(|m| (&m.1, &m.2[..])), &mut cov);
            }
            self.cov = cov;
            if complex {
                self.mask = mask;
            }
        }
    }

    fn complex(&self, mut c: u32) -> bool {
        loop {
            let k = &self.list.clips[c as usize];
            if k.shape.is_some() {
                return true;
            }
            if c == k.parent {
                return false;
            }
            c = k.parent;
        }
    }

    /// Compute the coverage mask of a clip chain for this band.
    fn set_mask(&mut self, c: u32) {
        if self.mask.as_ref().is_some_and(|m| m.0 == c) {
            return;
        }
        let r = self.list.clips[c as usize].r.intersect(&self.r);
        if r.is_empty() {
            self.mask = Some((c, IRect::default(), vec![]));
            return;
        }
        let w = r.w() as usize;
        let mut m = vec![255u8; w * r.h() as usize];
        let mut k = c;
        let mut row = vec![0f32; w + 2];
        loop {
            let cl = &self.list.clips[k as usize];
            if let Some(s) = &cl.shape {
                let mut sc = Scan::new(s, r);
                for y in r.y0..r.y1 {
                    row.fill(0.0);
                    sc.row(y, r.x0, &mut row[..w]);
                    let o = (y - r.y0) as usize * w;
                    for (m, c) in m[o..o + w].iter_mut().zip(&row) {
                        let v = (c * 255.0 + 0.5) as u32;
                        *m = if v >= 255 { *m } else { div255(*m as u32 * v) as u8 };
                    }
                }
            }
            if k == cl.parent {
                break;
            }
            k = cl.parent;
        }
        self.mask = Some((c, r, m));
    }
}

/// Scan converter producing per-row coverage (0..=1).
enum Scan<'a> {
    Rect(IRect),
    RRect(RRect),
    Path { segs: Vec<&'a [f32; 4]>, evenodd: bool, xs: Vec<(f32, i32)> },
}
const SUB: usize = 8;

/// Add the horizontal span `a..b` with weight `k` to a coverage row starting at `x0`.
#[inline]
fn span(row: &mut [f32], x0: i32, a: f32, b: f32, k: f32) {
    let n = row.len() as f32;
    let (a, b) = ((a - x0 as f32).clamp(0.0, n), (b - x0 as f32).clamp(0.0, n));
    if b <= a {
        return;
    }
    let (i, j) = (a as usize, b as usize);
    if i == j {
        row[i] += (b - a) * k;
        return;
    }
    row[i] += (i as f32 + 1.0 - a) * k;
    for v in &mut row[i + 1..j] {
        *v += k;
    }
    if j < row.len() {
        row[j] += (b - j as f32) * k;
    }
}

impl<'a> Scan<'a> {
    fn new(s: &'a Shape, r: IRect) -> Scan<'a> {
        match s {
            Shape::Rect(q) => Scan::Rect(*q),
            Shape::RRect(q) => Scan::RRect(*q),
            Shape::Path(p) => {
                let (y0, y1) = (r.y0 as f32, r.y1 as f32);
                Scan::Path { segs: p.segs.iter().filter(|s| s[1].min(s[3]) < y1 && s[1].max(s[3]) > y0).collect(), evenodd: p.evenodd, xs: vec![] }
            }
        }
    }
    /// Returns true when the row is uniformly covered over `[a, b)` only (then `row` is untouched).
    fn row(&mut self, y: i32, x0: i32, row: &mut [f32]) {
        match self {
            Scan::Rect(q) => {
                if y >= q.y0 && y < q.y1 {
                    span(row, x0, q.x0 as f32, q.x1 as f32, 1.0);
                }
            }
            Scan::RRect(q) => {
                let r = &q.r;
                let (yt, yb) = (y as f32, y as f32 + 1.0);
                let h = yb.min(r.bottom()) - yt.max(r.y);
                if h <= 0.0 {
                    return;
                }
                let top = q.rad[0].1.max(q.rad[1].1);
                let bot = q.rad[2].1.max(q.rad[3].1);
                if yt >= r.y + top && yb <= r.bottom() - bot {
                    span(row, x0, r.x, r.right(), 1.0);
                    return;
                }
                let n = SUB * 2;
                for i in 0..n {
                    let yy = yt + (i as f32 + 0.5) / n as f32;
                    if yy < r.y || yy > r.bottom() {
                        continue;
                    }
                    let edge = |rad: (f32, f32), top: bool| -> f32 {
                        if rad.0 <= 0.0 || rad.1 <= 0.0 {
                            return 0.0;
                        }
                        let d = if top { r.y + rad.1 - yy } else { yy - (r.bottom() - rad.1) };
                        if d <= 0.0 {
                            0.0
                        } else {
                            rad.0 * (1.0 - (1.0 - (d / rad.1).min(1.0).powi(2)).sqrt())
                        }
                    };
                    let l = edge(q.rad[0], true).max(edge(q.rad[3], false));
                    let rr = edge(q.rad[1], true).max(edge(q.rad[2], false));
                    span(row, x0, r.x + l, r.right() - rr, 1.0 / n as f32);
                }
            }
            Scan::Path { segs, evenodd, xs } => {
                for i in 0..SUB {
                    let yy = y as f32 + (i as f32 + 0.5) / SUB as f32;
                    xs.clear();
                    for s in segs.iter() {
                        let (y0, y1) = (s[1], s[3]);
                        if (y0 <= yy) != (y1 <= yy) {
                            let x = s[0] + (yy - y0) * (s[2] - s[0]) / (y1 - y0);
                            xs.push((x, if y1 > y0 { 1 } else { -1 }));
                        }
                    }
                    xs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                    let mut wind = 0;
                    for k in 0..xs.len().saturating_sub(1) {
                        wind += if *evenodd { 1 } else { xs[k].1 };
                        let inside = if *evenodd { wind & 1 == 1 } else { wind != 0 };
                        if inside {
                            span(row, x0, xs[k].0, xs[k + 1].0, 1.0 / SUB as f32);
                        }
                    }
                }
            }
        }
    }
}

#[inline(always)]
fn mask_at(m: &Mask, x: i32, y: i32) -> u32 {
    match m {
        None => 255,
        Some((r, d)) => {
            if r.contains(x, y) {
                d[(y - r.y0) as usize * r.w() as usize + (x - r.x0) as usize] as u32
            } else {
                0
            }
        }
    }
}

fn draw(list: &List, op: &Op, d: &mut Dst, r: IRect, mask: Mask, cov: &mut Vec<f32>) {
    match op {
        Op::Fill(shape, brush) => {
            let r = r.intersect(&shape.bounds());
            if r.is_empty() {
                return;
            }
            if let (Shape::Rect(_), Brush::Solid(c), None) = (shape, brush, &mask) {
                let c = premul(*c);
                for y in r.y0..r.y1 {
                    let row = d.row(y, r.x0, r.x1);
                    if c >> 24 == 255 {
                        row.fill(c);
                    } else {
                        for p in row {
                            *p = over(*p, c);
                        }
                    }
                }
                return;
            }
            let w = r.w() as usize;
            let mut sc = Scan::new(shape, r);
            let plain = matches!(shape, Shape::Rect(_));
            for y in r.y0..r.y1 {
                if !plain {
                    cov.clear();
                    cov.resize(w, 0.0);
                    sc.row(y, r.x0, cov);
                }
                let row = d.row(y, r.x0, r.x1);
                match brush {
                    Brush::Solid(c) => {
                        let c = premul(*c);
                        for (i, p) in row.iter_mut().enumerate() {
                            let mut a = if plain { 255 } else { (cov[i] * 255.0 + 0.5) as u32 };
                            if a == 0 {
                                continue;
                            }
                            if mask.is_some() {
                                a = div255(a.min(255) * mask_at(&mask, r.x0 + i as i32, y));
                            }
                            *p = over(*p, if a >= 255 { c } else { scale(c, a) });
                        }
                    }
                    Brush::Grad(g) => {
                        let mut gs = GradScan::new(g, r.x0, y);
                        for (i, p) in row.iter_mut().enumerate() {
                            let c = gs.next();
                            let mut a = if plain { 255 } else { (cov[i] * 255.0 + 0.5) as u32 };
                            if a == 0 {
                                continue;
                            }
                            if mask.is_some() {
                                a = div255(a.min(255) * mask_at(&mask, r.x0 + i as i32, y));
                            }
                            *p = over(*p, if a >= 255 { c } else { scale(c, a) });
                        }
                    }
                }
            }
        }
        Op::Glyphs { a, b, c } => {
            let c = premul(*c);
            for g in &list.glyphs[*a as usize..*b as usize] {
                glyph(d, &g.img, g.x, g.y, r, c, &mask);
            }
        }
        Op::Tile { img, area, ox, oy, sx, sy } => {
            let r = r.intersect(area);
            if r.is_empty() || *sx <= 0 || *sy <= 0 {
                return;
            }
            let (iw, ih) = (img.w as i32, img.h as i32);
            for y in r.y0..r.y1 {
                let ty = (y - oy).rem_euclid(*sy);
                if ty >= ih {
                    continue;
                }
                let src = &img.px[(ty * iw) as usize..((ty + 1) * iw) as usize];
                let row = d.row(y, r.x0, r.x1);
                let mut x = r.x0;
                while x < r.x1 {
                    let tx = (x - ox).rem_euclid(*sx);
                    if tx >= iw {
                        x += sx - tx;
                        continue;
                    }
                    let n = (iw - tx).min(r.x1 - x);
                    let s = &src[tx as usize..(tx + n) as usize];
                    let t = &mut row[(x - r.x0) as usize..(x - r.x0 + n) as usize];
                    if mask.is_none() {
                        if img.opaque {
                            t.copy_from_slice(s);
                        } else {
                            for (p, s) in t.iter_mut().zip(s) {
                                *p = over(*p, *s);
                            }
                        }
                    } else {
                        for (i, (p, s)) in t.iter_mut().zip(s).enumerate() {
                            let a = mask_at(&mask, x + i as i32, y);
                            if a > 0 {
                                *p = over(*p, scale(*s, a));
                            }
                        }
                    }
                    x += n;
                }
            }
        }
        Op::Sample { img, inv, shape, nearest } => {
            let r = r.intersect(&shape.bounds());
            if r.is_empty() {
                return;
            }
            let w = r.w() as usize;
            let mut sc = Scan::new(shape, r);
            for y in r.y0..r.y1 {
                cov.clear();
                cov.resize(w, 0.0);
                sc.row(y, r.x0, cov);
                let row = d.row(y, r.x0, r.x1);
                for (i, p) in row.iter_mut().enumerate() {
                    let mut a = (cov[i] * 255.0 + 0.5) as u32;
                    if a == 0 {
                        continue;
                    }
                    a = div255(a.min(255) * mask_at(&mask, r.x0 + i as i32, y));
                    let (sx, sy) = inv.pt(r.x0 as f32 + i as f32 + 0.5, y as f32 + 0.5);
                    let c = if *nearest { sample_nearest(img, sx, sy) } else { sample_bilinear(img, sx, sy) };
                    *p = over(*p, scale(c, a));
                }
            }
        }
        Op::Shadow(s) => shadow(d, s, r, &mask, cov),
        _ => {}
    }
}

fn sample_nearest(b: &Bitmap, x: f32, y: f32) -> u32 {
    let xi = (x.floor() as i32).clamp(0, b.w as i32 - 1);
    let yi = (y.floor() as i32).clamp(0, b.h as i32 - 1);
    b.px[yi as usize * b.w as usize + xi as usize]
}
fn sample_bilinear(b: &Bitmap, x: f32, y: f32) -> u32 {
    let (x, y) = (x - 0.5, y - 0.5);
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = (((x - fx) * 256.0) as u32, ((y - fy) * 256.0) as u32);
    let at = |x: i32, y: i32| b.px[y.clamp(0, b.h as i32 - 1) as usize * b.w as usize + x.clamp(0, b.w as i32 - 1) as usize];
    let (x, y) = (fx as i32, fy as i32);
    let lerp = |a: u32, b: u32, t: u32| -> u32 {
        let f = |s: u32| (((a >> s) & 255) * (256 - t) + ((b >> s) & 255) * t + 128) >> 8;
        f(24) << 24 | f(16) << 16 | f(8) << 8 | f(0)
    };
    lerp(lerp(at(x, y), at(x + 1, y), tx), lerp(at(x, y + 1), at(x + 1, y + 1), tx), ty)
}

fn glyph(d: &mut Dst, g: &GlyphImage, x: i32, y: i32, clip: IRect, c: u32, mask: &Mask) {
    let (gx, gy) = (x + g.left, y - g.top);
    let r = clip.intersect(&IRect::new(gx, gy, gx + g.w as i32, gy + g.h as i32));
    if r.is_empty() {
        return;
    }
    for yy in r.y0..r.y1 {
        let o = (yy - gy) as usize * g.w as usize;
        let row = d.row(yy, r.x0, r.x1);
        let sx = (r.x0 - gx) as usize;
        if g.color {
            let src = &g.data[(o + sx) * 4..];
            for (i, (p, s)) in row.iter_mut().zip(src.chunks_exact(4)).enumerate() {
                let mut s = (s[3] as u32) << 24 | (s[0] as u32) << 16 | (s[1] as u32) << 8 | s[2] as u32;
                let m = div255(mask_at(mask, r.x0 + i as i32, yy) * (c >> 24));
                if m < 255 {
                    s = scale(s, m);
                }
                *p = over(*p, s);
            }
        } else {
            let src = &g.data[o + sx..o + sx + r.w() as usize];
            for (i, (p, &a)) in row.iter_mut().zip(src).enumerate() {
                if a == 0 {
                    continue;
                }
                let mut a = a as u32;
                if mask.is_some() {
                    a = div255(a * mask_at(mask, r.x0 + i as i32, yy));
                }
                *p = over(*p, if a == 255 { c } else { scale(c, a) });
            }
        }
    }
}

struct GradScan<'a> {
    g: &'a Grad,
    x: f32,
    y: f32,
}
impl<'a> GradScan<'a> {
    fn new(g: &'a Grad, x: i32, y: i32) -> Self {
        GradScan { g, x: x as f32 + 0.5, y: y as f32 + 0.5 }
    }
    #[inline]
    fn next(&mut self) -> u32 {
        let g = self.g;
        let (mut x, mut y) = (self.x, self.y);
        self.x += 1.0;
        if let Some([ox, oy, sx, sy, tw, th]) = g.tile {
            x = (x - ox).rem_euclid(sx);
            y = (y - oy).rem_euclid(sy);
            if x > tw || y > th {
                return 0;
            }
            x += ox;
            y += oy;
        }
        let (u, v) = g.inv.pt(x, y);
        let t = match g.kind {
            GKind::Linear => u,
            GKind::Radial => u.hypot(v),
            GKind::Conic => {
                let a = u.atan2(-v) / std::f32::consts::TAU;
                if a < 0.0 {
                    a + 1.0
                } else {
                    a
                }
            }
        };
        let mut t = (t - g.t0) / (g.t1 - g.t0);
        if g.repeat {
            t = t.rem_euclid(1.0);
        }
        let n = g.lut.len();
        let i = (t * n as f32).clamp(0.0, (n - 1) as f32) as usize;
        g.lut[i]
    }
}

fn shadow(d: &mut Dst, s: &ShadowOp, r: IRect, mask: &Mask, cov: &mut Vec<f32>) {
    let c = premul(s.color);
    let r = if s.invert { r } else { r.intersect(&s.dst) };
    if r.is_empty() {
        return;
    }
    let hole = s.hole.map(Shape::RRect);
    let mut sc = hole.as_ref().map(|h| Scan::new(h, r));
    let (dw, dh) = (s.dst.w(), s.dst.h());
    let map = |v: i32, len: i32, m: u32, n: u32| -> Option<usize> {
        if v < 0 || v >= len {
            return None;
        }
        // Left part, stretched middle, right part.
        let after = n as i32 - m as i32 - 1;
        Some(if v < m as i32 {
            v as usize
        } else if v >= len - after {
            (n as i32 - (len - v)) as usize
        } else {
            m as usize
        })
    };
    for y in r.y0..r.y1 {
        if let Some(sc) = &mut sc {
            cov.clear();
            cov.resize(r.w() as usize, 0.0);
            sc.row(y, r.x0, cov);
        }
        let my = map(y - s.dst.y0, dh, s.my, s.h);
        let row = d.row(y, r.x0, r.x1);
        for (i, p) in row.iter_mut().enumerate() {
            let x = r.x0 + i as i32;
            let mut a = match (my, map(x - s.dst.x0, dw, s.mx, s.w)) {
                (Some(my), Some(mx)) => s.mask[my * s.w as usize + mx] as u32,
                _ => 0,
            };
            if s.invert {
                a = 255 - a;
            }
            if a == 0 {
                continue;
            }
            if sc.is_some() {
                let h = (cov[i] * 255.0 + 0.5) as u32;
                a = div255(a * (255 - h.min(255)));
            }
            if mask.is_some() {
                a = div255(a * mask_at(mask, x, y));
            }
            if a > 0 {
                *p = over(*p, scale(c, a));
            }
        }
    }
}

// ---------- layers ----------

fn composite(d: &mut Dst, l: &Layer, mask: Mask) {
    let r = l.r.intersect(&d.r);
    let op = (l.opacity.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    for y in r.y0..r.y1 {
        let o = (y - l.r.y0) as usize * l.r.w() as usize + (r.x0 - l.r.x0) as usize;
        let src = &l.px[o..o + r.w() as usize];
        let row = d.row(y, r.x0, r.x1);
        for (i, (p, &s)) in row.iter_mut().zip(src).enumerate() {
            let m = div255(op * mask_at(&mask, r.x0 + i as i32, y));
            match l.op {
                LayerOp::SrcIn => *p = scale(s, div255((*p >> 24) * m)),
                LayerOp::Copy => *p = scale(s, m),
                LayerOp::DstOut => *p = scale(*p, 255 - div255((s >> 24) * m)),
                LayerOp::DstOver => *p = over(scale(s, m), *p),
                LayerOp::SrcAtop => {
                    let s = scale(s, m);
                    *p = scale(s, *p >> 24) + scale(*p, 255 - (s >> 24));
                }
                LayerOp::SrcOut => *p = scale(s, div255((255 - (*p >> 24)) * m)),
                LayerOp::Xor => {
                    let s = scale(s, m);
                    *p = scale(s, 255 - (*p >> 24)) + scale(*p, 255 - (s >> 24));
                }
                LayerOp::DstIn => *p = scale(*p, div255((s >> 24) * m)),
                LayerOp::Blend(b) => {
                    if s >> 24 == 0 || m == 0 {
                        continue;
                    }
                    let s = if m < 255 { scale(s, m) } else { s };
                    *p = if b == Blend::Normal { over(*p, s) } else { blend(b, *p, s) };
                }
            }
        }
    }
}

fn blend(b: Blend, d: u32, s: u32) -> u32 {
    let un = |p: u32| -> ([f32; 3], f32) {
        let a = (p >> 24) as f32 / 255.0;
        if a == 0.0 {
            return ([0.0; 3], 0.0);
        }
        let f = |sh: u32| ((p >> sh) & 255) as f32 / 255.0 / a;
        ([f(16).min(1.0), f(8).min(1.0), f(0).min(1.0)], a)
    };
    let ((cb, ab), (cs, as_)) = (un(d), un(s));
    if b == Blend::PlusLighter {
        let f = |sh: u32| (((d >> sh) & 255) + ((s >> sh) & 255)).min(255) << sh;
        return f(24) | f(16) | f(8) | f(0);
    }
    let lum = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let sat = |c: [f32; 3]| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
    let set_lum = |c: [f32; 3], l: f32| -> [f32; 3] {
        let dl = l - lum(c);
        let c = c.map(|v| v + dl);
        let (n, x, l) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]), lum(c));
        c.map(|v| {
            let mut v = v;
            if n < 0.0 {
                v = l + (v - l) * l / (l - n);
            }
            if x > 1.0 {
                v = l + (v - l) * (1.0 - l) / (x - l);
            }
            v
        })
    };
    let set_sat = |c: [f32; 3], s: f32| -> [f32; 3] {
        let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
        if x <= n {
            [0.0; 3]
        } else {
            c.map(|v| (v - n) * s / (x - n))
        }
    };
    let bl = match b {
        Blend::Hue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
        Blend::Saturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
        Blend::Color => set_lum(cs, lum(cb)),
        Blend::Luminosity => set_lum(cb, lum(cs)),
        _ => {
            let hard = |b: f32, s: f32| if s <= 0.5 { b * 2.0 * s } else { let s = 2.0 * s - 1.0; b + s - b * s };
            let f = |cb: f32, cs: f32| match b {
                Blend::Multiply => cb * cs,
                Blend::Screen => cb + cs - cb * cs,
                Blend::Overlay => hard(cs, cb),
                Blend::Darken => cb.min(cs),
                Blend::Lighten => cb.max(cs),
                Blend::ColorDodge => {
                    if cb == 0.0 {
                        0.0
                    } else if cs >= 1.0 {
                        1.0
                    } else {
                        (cb / (1.0 - cs)).min(1.0)
                    }
                }
                Blend::ColorBurn => {
                    if cb >= 1.0 {
                        1.0
                    } else if cs <= 0.0 {
                        0.0
                    } else {
                        1.0 - ((1.0 - cb) / cs).min(1.0)
                    }
                }
                Blend::HardLight => hard(cb, cs),
                Blend::SoftLight => {
                    if cs <= 0.5 {
                        cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
                    } else {
                        let d = if cb <= 0.25 { ((16.0 * cb - 12.0) * cb + 4.0) * cb } else { cb.sqrt() };
                        cb + (2.0 * cs - 1.0) * (d - cb)
                    }
                }
                Blend::Difference => (cb - cs).abs(),
                Blend::Exclusion => cb + cs - 2.0 * cb * cs,
                _ => cs,
            };
            [f(cb[0], cs[0]), f(cb[1], cs[1]), f(cb[2], cs[2])]
        }
    };
    let ao = as_ + ab * (1.0 - as_);
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let mut o = q(ao) << 24;
    for i in 0..3 {
        let c = as_ * (1.0 - ab) * cs[i] + as_ * ab * bl[i] + (1.0 - as_) * ab * cb[i];
        o |= q(c) << (16 - 8 * i);
    }
    o
}

// ---------- filters and blurs ----------

/// Box radii whose triple convolution approximates a Gaussian of deviation `s`.
fn boxes(s: f32) -> [usize; 3] {
    let ideal = (12.0 * s * s / 3.0 + 1.0).sqrt();
    let mut wl = ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let m = ((12.0 * s * s - (3 * wl * wl + 12 * wl + 9) as f32) / (-4 * wl - 4) as f32).round() as i32;
    std::array::from_fn(|i| ((if (i as i32) < m { wl } else { wu }).max(1) as usize - 1) / 2)
}
fn blur_line(src: &[f32], dst: &mut [f32], r: usize) {
    let n = src.len();
    let k = 1.0 / (2 * r + 1) as f32;
    let mut acc: f32 = src[..r.min(n)].iter().sum();
    for i in 0..n {
        if i + r < n {
            acc += src[i + r];
        }
        dst[i] = acc * k;
        if i >= r {
            acc -= src[i - r];
        }
    }
}
/// Gaussian-like blur of one plane.
pub fn blur_plane(p: &mut [f32], w: usize, h: usize, s: f32) {
    if s < 0.1 || w == 0 || h == 0 {
        return;
    }
    let b = boxes(s);
    let mut t = vec![0f32; w.max(h)];
    for row in p.chunks_mut(w) {
        for r in b {
            blur_line(row, &mut t[..w], r);
            row.copy_from_slice(&t[..w]);
        }
    }
    let mut col = vec![0f32; h];
    for x in 0..w {
        for y in 0..h {
            col[y] = p[y * w + x];
        }
        for r in b {
            blur_line(&col, &mut t[..h], r);
            col.copy_from_slice(&t[..h]);
        }
        for y in 0..h {
            p[y * w + x] = col[y];
        }
    }
}
pub fn blur_bitmap(b: &mut Bitmap, s: f32) {
    let (w, h) = (b.w as usize, b.h as usize);
    for sh in [0u32, 8, 16, 24] {
        let mut p: Vec<f32> = b.px.iter().map(|v| ((v >> sh) & 255) as f32).collect();
        blur_plane(&mut p, w, h, s);
        for (d, v) in b.px.iter_mut().zip(&p) {
            *d = (*d & !(255 << sh)) | ((v + 0.5) as u32).min(255) << sh;
        }
    }
}

/// Blurred coverage of a rounded rectangle, small enough to be stretched to `r`.
pub fn shadow_mask(q: &RRect, sigma: f32) -> (IRect, u32, u32, u32, u32, std::sync::Arc<[u8]>) {
    let e = (sigma * 3.0).ceil() + 1.0;
    let dst = cover(&Rect::new(q.r.x - e, q.r.y - e, q.r.w + 2.0 * e, q.r.h + 2.0 * e));
    let rx = q.rad.iter().map(|r| r.0).fold(0.0, f32::max);
    let ry = q.rad.iter().map(|r| r.1).fold(0.0, f32::max);
    // Beyond this distance from the corners the profile is constant along the edge.
    let (mw, mh) = ((2.0 * (rx + 2.0 * e) + 3.0).ceil(), (2.0 * (ry + 2.0 * e) + 3.0).ceil());
    let cut_x = (q.r.w - mw).max(0.0).floor();
    let cut_y = (q.r.h - mh).max(0.0).floor();
    let small = RRect { r: Rect::new(q.r.x, q.r.y, q.r.w - cut_x, q.r.h - cut_y), rad: q.rad };
    let sr = IRect { x0: dst.x0, y0: dst.y0, x1: dst.x1 - cut_x as i32, y1: dst.y1 - cut_y as i32 };
    let (w, h) = (sr.w().max(1) as usize, sr.h().max(1) as usize);
    let mut p = vec![0f32; w * h];
    let shape = Shape::RRect(small);
    let mut sc = Scan::new(&shape, sr);
    for y in 0..h {
        sc.row(sr.y0 + y as i32, sr.x0, &mut p[y * w..(y + 1) * w]);
    }
    blur_plane(&mut p, w, h, sigma);
    let mask: Vec<u8> = p.iter().map(|v| (v * 255.0 + 0.5).min(255.0) as u8).collect();
    (dst, w as u32, h as u32, (w / 2) as u32, (h / 2) as u32, mask.into())
}

/// Per-pixel colour transform on unpremultiplied values.
pub fn map_colors(b: &mut Bitmap, f: impl Fn([f32; 3], f32) -> ([f32; 3], f32)) {
    let mut last = (0u32, 0u32);
    for p in b.px.iter_mut() {
        if *p >> 24 == 0 {
            continue;
        }
        if last.0 == *p {
            *p = last.1;
            continue;
        }
        let a = (*p >> 24) as f32 / 255.0;
        let g = |s: u32| (((*p >> s) & 255) as f32 / 255.0 / a).min(1.0);
        let (c, a2) = f([g(16), g(8), g(0)], a);
        let q = |v: f32| (v.clamp(0.0, 1.0) * a2 * 255.0 + 0.5) as u32;
        let o = ((a2 * 255.0 + 0.5) as u32) << 24 | q(c[0]) << 16 | q(c[1]) << 8 | q(c[2]);
        last = (*p, o);
        *p = o;
    }
}

/// Resample to `w` x `h`: area averaging when shrinking, bilinear when growing.
pub fn resize(b: &Bitmap, w: u32, h: u32, nearest: bool) -> Bitmap {
    let (w, h) = (w.max(1), h.max(1));
    if (w, h) == (b.w, b.h) {
        return b.clone();
    }
    if nearest {
        let mut px = Vec::with_capacity((w * h) as usize);
        for y in 0..h as u64 {
            let sy = ((2 * y + 1) * b.h as u64 / (2 * h as u64)) as usize;
            for x in 0..w as u64 {
                let sx = ((2 * x + 1) * b.w as u64 / (2 * w as u64)) as usize;
                px.push(b.px[sy * b.w as usize + sx]);
            }
        }
        return Bitmap { w, h, px: px.into(), opaque: b.opaque };
    }
    // Contributions per destination sample: first index and 8.8-ish fixed weights.
    let weights = |n: u32, m: u32| -> Vec<(usize, Vec<f32>)> {
        let sc = n as f32 / m as f32;
        let rad = sc.max(1.0);
        (0..m)
            .map(|i| {
                let c = (i as f32 + 0.5) * sc - 0.5;
                let (a, z) = ((c - rad).ceil() as i32, (c + rad).floor() as i32);
                let mut first = 0;
                let mut v: Vec<f32> = vec![];
                for k in a..=z {
                    let wt = 1.0 - (k as f32 - c).abs() / rad;
                    if wt <= 0.0 {
                        continue;
                    }
                    let kk = k.clamp(0, n as i32 - 1) as usize;
                    if v.is_empty() {
                        first = kk;
                    }
                    let j = kk - first;
                    if v.len() <= j {
                        v.resize(j + 1, 0.0);
                    }
                    v[j] += wt;
                }
                let s: f32 = v.iter().sum();
                v.iter_mut().for_each(|x| *x /= s);
                (first, v)
            })
            .collect()
    };
    let (wx, wy) = (weights(b.w, w), weights(b.h, h));
    let split = |p: u32| [(p >> 24) as f32, ((p >> 16) & 255) as f32, ((p >> 8) & 255) as f32, (p & 255) as f32];
    let hrow = |sy: usize| -> Vec<[f32; 4]> {
        let src = &b.px[sy * b.w as usize..(sy + 1) * b.w as usize];
        wx.iter()
            .map(|(f, ws)| {
                let mut a = [0f32; 4];
                for (p, k) in src[*f..].iter().zip(ws) {
                    let s = split(*p);
                    for i in 0..4 {
                        a[i] += s[i] * k;
                    }
                }
                a
            })
            .collect()
    };
    let mut cache: std::collections::VecDeque<(usize, Vec<[f32; 4]>)> = Default::default();
    let mut px = Vec::with_capacity(w as usize * h as usize);
    for (f, ws) in &wy {
        while cache.front().is_some_and(|c| c.0 < *f) {
            cache.pop_front();
        }
        for j in 0..ws.len() {
            let y = f + j;
            if cache.back().is_none_or(|c| c.0 < y) {
                cache.push_back((y, hrow(y)));
            }
        }
        let base = cache.front().unwrap().0;
        for x in 0..w as usize {
            let mut a = [0f32; 4];
            for (j, k) in ws.iter().enumerate() {
                let r = &cache[f + j - base].1[x];
                for i in 0..4 {
                    a[i] += r[i] * k;
                }
            }
            let q = |v: f32| (v + 0.5) as u32;
            px.push(q(a[0]) << 24 | q(a[1]) << 16 | q(a[2]) << 8 | q(a[3]));
        }
    }
    Bitmap { w, h, px: px.into(), opaque: b.opaque }
}
