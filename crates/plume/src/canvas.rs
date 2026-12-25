//! Canvas 2D: a drawing state machine that rasterizes straight into a bitmap.
use crate::css::color::{parse_color, Color, Rgba};
use crate::css::props::{self, Blend, FillRule, LineCap, LineJoin, Style};
use crate::css::token::{tokenize, P};
use crate::layout::Rect;
use crate::paint::build::make_gradient;
use crate::paint::list::*;
use crate::paint::raster::{self, premul};
use crate::paint::Mat;
use crate::svg::{path_data, Poly, Sink};
use crate::text::{FontCx, OutlineCmd};
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone)]
enum Fill {
    Solid(Rgba),
    /// Kind, geometry (two circles or two points) and stops.
    Grad(char, [f32; 6], Vec<(f32, Rgba)>),
}

#[derive(Clone)]
struct State {
    m: Mat,
    fill: Fill,
    stroke: Fill,
    alpha: f32,
    op: LayerOp,
    width: f32,
    cap: LineCap,
    join: LineJoin,
    miter: f32,
    dash: Vec<f32>,
    dash_off: f32,
    font: Rc<Style>,
    align: u8,
    baseline: u8,
    shadow: (Rgba, f32, f32, f32),
    clips: Vec<Shape>,
    smooth: bool,
}

pub struct Canvas {
    pub bmp: Arc<Bitmap>,
    st: State,
    stack: Vec<State>,
    /// Current path, already in device space.
    path: Poly,
}

/// A path in user space, transformed as it is added.
struct Xf<'a> {
    p: &'a mut Poly,
    m: Mat,
}
impl Sink for Xf<'_> {
    fn mv(&mut self, x: f32, y: f32) {
        let q = self.m.pt(x, y);
        self.p.mv(q.0, q.1)
    }
    fn ln(&mut self, x: f32, y: f32) {
        let q = self.m.pt(x, y);
        self.p.ln(q.0, q.1)
    }
    fn cu(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let (p, q, r) = (self.m.pt(a, b), self.m.pt(c, d), self.m.pt(x, y));
        self.p.cu(p.0, p.1, q.0, q.1, r.0, r.1)
    }
    fn cl(&mut self) {
        self.p.cl()
    }
}

fn color(s: &str) -> Option<Rgba> {
    let t = tokenize(s);
    let mut p = P::new(&t, s);
    let c = parse_color(&mut p)?;
    p.done().then(|| c.get(Rgba::BLACK))
}
fn paint(s: &str) -> Option<Fill> {
    if !s.starts_with("\u{1}") {
        return color(s).map(Fill::Solid);
    }
    // "\1L x0,y0,x1,y1,.. | off color | off color"
    let mut it = s[1..].split('|');
    let head = it.next()?;
    let mut g = [0.0; 6];
    for (i, v) in head[1..].split(',').take(6).enumerate() {
        g[i] = v.trim().parse().ok()?;
    }
    let mut stops: Vec<(f32, Rgba)> = it.filter_map(|s| s.split_once(' ')).filter_map(|(o, c)| Some((o.parse().ok()?, color(c)?))).collect();
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some(Fill::Grad(head.chars().next()?, g, stops))
}
/// A computed style holding just the font described by a CSS `font` shorthand.
fn font(s: &str) -> Option<Rc<Style>> {
    let mut d = vec![];
    let t = tokenize(s);
    if !props::parse_decl("font", &mut P::new(&t, s), &mut d) {
        return None;
    }
    let base = Rc::new(props::initial());
    let mut st = props::initial();
    let len = crate::css::values::LenCtx { em: 10.0, rem: 16.0, ex: 5.0, ch: 5.0, cap: 7.0, ic: 10.0, lh: 12.0, rlh: 18.0, vw: 1000.0, vh: 800.0 };
    for x in &d {
        x.apply(&mut st, &props::Cx { len, parent: &base });
    }
    Some(Rc::new(st))
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Canvas {
        let (w, h) = (w.min(8192), h.min(8192));
        let st = State {
            m: Mat::ID,
            fill: Fill::Solid(Rgba::BLACK),
            stroke: Fill::Solid(Rgba::BLACK),
            alpha: 1.0,
            op: LayerOp::Blend(Blend::Normal),
            width: 1.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter: 10.0,
            dash: vec![],
            dash_off: 0.0,
            font: font("10px sans-serif").unwrap(),
            align: 0,
            baseline: 0,
            shadow: (Rgba::TRANSPARENT, 0.0, 0.0, 0.0),
            clips: vec![],
            smooth: true,
        };
        Canvas { bmp: Arc::new(Bitmap { w, h, px: vec![0; w as usize * h as usize].into(), opaque: false }), st, stack: vec![], path: Poly::default() }
    }
    fn view(&self) -> IRect {
        IRect::new(0, 0, self.bmp.w as i32, self.bmp.h as i32)
    }
    fn xf(&mut self) -> Xf<'_> {
        Xf { m: self.st.m, p: &mut self.path }
    }
    fn arc(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, rot: f32, a0: f32, a1: f32, ccw: bool) {
        use std::f32::consts::TAU;
        let mut d = a1 - a0;
        if !ccw {
            d = if d >= TAU { TAU } else { d.rem_euclid(TAU) };
        } else {
            d = if d <= -TAU { -TAU } else { -((-d).rem_euclid(TAU)) };
        }
        let k = self.st.m.det().abs().sqrt();
        let n = ((d.abs() * (rx.max(ry) * k).sqrt() * 2.0).ceil() as usize).clamp(4, 512);
        let (s, c) = rot.sin_cos();
        let fresh = self.path.is_empty();
        let mut x = self.xf();
        for i in 0..=n {
            let a = a0 + d * i as f32 / n as f32;
            let (px, py) = (rx * a.cos(), ry * a.sin());
            let q = (cx + px * c - py * s, cy + px * s + py * c);
            if i == 0 && fresh {
                x.mv(q.0, q.1);
            } else {
                x.ln(q.0, q.1);
            }
        }
    }

    fn brush(&self, f: &Fill) -> Option<Brush> {
        let a = self.st.alpha;
        Some(match f {
            Fill::Solid(c) => Brush::Solid(Rgba { a: (c.a as f32 * a + 0.5) as u8, ..*c }),
            Fill::Grad(k, g, stops) => {
                if stops.is_empty() {
                    return None;
                }
                let col = |c: Rgba| {
                    let p = premul(Rgba { a: (c.a as f32 * a + 0.5) as u8, ..c });
                    [(p >> 16 & 255) as f32, (p >> 8 & 255) as f32, (p & 255) as f32, (p >> 24) as f32]
                };
                let (kind, m, r) = match k {
                    'L' => {
                        let (dx, dy) = (g[2] - g[0], g[3] - g[1]);
                        (GKind::Linear, Mat { a: dx, b: dy, c: -dy, d: dx, e: g[0], f: g[1] }, None)
                    }
                    'R' => (GKind::Radial, Mat { a: g[5], b: 0.0, c: 0.0, d: g[5], e: g[3], f: g[4] }, Some(g[2] / g[5].max(1e-6))),
                    _ => (GKind::Conic, Mat::translate(g[1], g[2]).mul(&Mat::rotate(g[0].to_degrees() + 90.0)), None),
                };
                let inv = self.st.m.mul(&m).invert()?;
                let mut v: Vec<(f32, Option<[f32; 4]>)> = stops.iter().map(|s| (r.map_or(s.0, |r| r + (1.0 - r) * s.0), Some(col(s.1)))).collect();
                if v.len() == 1 {
                    v.push((v[0].0 + 1e-3, v[0].1));
                }
                make_gradient(kind, inv, &v, false, None)
            }
        })
    }
    fn run(&mut self, op: Op) {
        let v = self.view();
        let mut l = List::new(v);
        let mut clip = 0;
        for c in &self.st.clips {
            clip = l.clip_shape(clip, c.clone());
        }
        let group = self.st.op != LayerOp::Blend(Blend::Normal);
        if group {
            l.items.push(Item { clip, op: Op::Push { bounds: v, opacity: 1.0, op: self.st.op } });
        }
        l.items.push(Item { clip, op });
        if group {
            l.items.push(Item { clip, op: Op::Pop });
        }
        let b = Arc::make_mut(&mut self.bmp);
        let w = b.w as usize;
        if w > 0 && b.h > 0 {
            raster::render(&l, &mut b.px, v, w);
        }
    }
    fn draw(&mut self, p: Path, stroke: bool) {
        let (c, dx, dy, blur) = self.st.shadow;
        if c.a > 0 && (blur > 0.0 || dx != 0.0 || dy != 0.0) {
            let mut q = p.clone();
            for s in &mut q.segs {
                *s = [s[0] + dx, s[1] + dy, s[2] + dx, s[3] + dy];
            }
            let g = (blur * 1.5).ceil() as i32 + 1;
            let b = q.bounds;
            q.bounds = IRect::new(b.x0 + dx as i32 - 1, b.y0 + dy as i32 - 1, b.x1 + dx as i32 + 1, b.y1 + dy as i32 + 1);
            let r = IRect::new(q.bounds.x0 - g, q.bounds.y0 - g, q.bounds.x1 + g, q.bounds.y1 + g);
            let r = r.intersect(&IRect::new(-g, -g, self.bmp.w as i32 + g, self.bmp.h as i32 + g));
            if !r.is_empty() {
                let mut l = List::new(r);
                let c = Rgba { a: (c.a as f32 * self.st.alpha) as u8, ..c };
                l.items.push(Item { clip: 0, op: Op::Fill(Shape::Path(Arc::new(q)), Brush::Solid(c)) });
                let mut b = raster::to_bitmap(&l, r);
                raster::blur_bitmap(&mut b, blur / 2.0);
                self.run(Op::Sample { img: Arc::new(b), inv: Box::new(Mat::translate(-r.x0 as f32, -r.y0 as f32)), shape: Shape::Rect(r), nearest: true });
            }
        }
        let Some(b) = self.brush(if stroke { &self.st.stroke } else { &self.st.fill }) else { return };
        self.run(Op::Fill(Shape::Path(Arc::new(p)), b));
    }
    fn stroke(&mut self, device: &Poly) {
        let Some(inv) = self.st.m.invert() else { return };
        let mut p = device.map(|x, y| inv.pt(x, y));
        p.set_tol(self.st.m.det().abs().sqrt().max(1.0) * 2.0);
        if !self.st.dash.is_empty() {
            p.dash(&self.st.dash, self.st.dash_off);
        }
        let q = p.stroke(self.st.width, self.st.cap, self.st.join, self.st.miter, self.st.m);
        self.draw(q, true);
    }
    fn text(&mut self, fonts: &FontCx, s: &str, x: f32, y: f32, max: Option<f32>, stroke: bool) {
        let st = self.st.font.clone();
        let id = fonts.id(&st.font);
        let m = fonts.metrics_of(id);
        let s: String = s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
        let sh = fonts.shape(id, &s, false);
        let k = max.filter(|m| *m < sh.width && sh.width > 0.0).map_or(1.0, |m| m / sh.width);
        let x = x - sh.width * k * match self.st.align { 1 => 0.5, 2 => 1.0, _ => 0.0 };
        let y = y + match self.st.baseline { 1 => m.ascent, 2 => (m.ascent - m.descent) / 2.0, 3 => -m.descent, _ => 0.0 };
        let mut poly = Poly::default();
        let size = fonts.size(id);
        let mat = self.st.m.mul(&Mat::translate(x, y)).mul(&Mat::scale(k, 1.0));
        let mut pen = 0.0;
        for g in sh.glyphs.iter() {
            let (gx, gy) = (pen + g.x, -g.y);
            let mut o = Xf { p: &mut poly, m: mat };
            let mut last = (gx, gy);
            for c in fonts.outline(g.face, g.id, if g.small { size * 0.7 } else { size }) {
                match c {
                    OutlineCmd::Move(a, b) => {
                        last = (gx + a, gy - b);
                        o.mv(last.0, last.1);
                    }
                    OutlineCmd::Line(a, b) => {
                        last = (gx + a, gy - b);
                        o.ln(last.0, last.1);
                    }
                    OutlineCmd::Quad(a, b, c, d) => {
                        let (qx, qy, ex, ey) = (gx + a, gy - b, gx + c, gy - d);
                        let k = 2.0 / 3.0;
                        o.cu(last.0 + (qx - last.0) * k, last.1 + (qy - last.1) * k, ex + (qx - ex) * k, ey + (qy - ey) * k, ex, ey);
                        last = (ex, ey);
                    }
                    OutlineCmd::Cubic(a, b, c, d, e, f) => {
                        last = (gx + e, gy - f);
                        o.cu(gx + a, gy - b, gx + c, gy - d, last.0, last.1);
                    }
                    OutlineCmd::Close => o.cl(),
                }
            }
            pen += g.advance + if g.first { st.font.letter_spacing } else { 0.0 };
        }
        if stroke {
            self.stroke(&poly);
        } else {
            self.draw(poly.fill(Mat::ID, false), false);
        }
    }
    /// Width, ascent and descent of a run in the current font.
    pub fn measure(&self, fonts: &FontCx, s: &str) -> [f32; 3] {
        let id = fonts.id(&self.st.font.font);
        let m = fonts.metrics_of(id);
        [fonts.shape(id, s, false).width, m.ascent, m.descent]
    }
    /// `a`: source rectangle, then destination rectangle.
    pub fn image(&mut self, img: Arc<Bitmap>, a: [f32; 8]) {
        let [sx, sy, sw, sh, dx, dy, dw, dh] = a;
        if sw == 0.0 || sh == 0.0 || dw == 0.0 || dh == 0.0 {
            return;
        }
        let m = self.st.m.mul(&Mat::translate(dx, dy)).mul(&Mat::scale(dw / sw, dh / sh)).mul(&Mat::translate(-sx, -sy));
        let Some(inv) = m.invert() else { return };
        let mut b = PathBuilder::new(self.st.m);
        b.poly(&[(dx, dy), (dx + dw, dy), (dx + dw, dy + dh), (dx, dy + dh)]);
        // Shrinking a lot needs prefiltering.
        let k = (dw / sw).abs().min((dh / sh).abs()) * self.st.m.det().abs().sqrt();
        let (img, inv) = if k < 0.5 && self.st.smooth && img.w > 2 && img.h > 2 {
            let (w, h) = (((img.w as f32 * k).ceil() as u32).max(1), ((img.h as f32 * k).ceil() as u32).max(1));
            let s = Mat::scale(w as f32 / img.w as f32, h as f32 / img.h as f32);
            (Arc::new(raster::resize(&img, w, h, false)), s.mul(&inv))
        } else {
            (img, inv)
        };
        let shape = Shape::Path(Arc::new(b.build(false)));
        let op = Op::Sample { img, inv: Box::new(inv), shape, nearest: !self.st.smooth };
        if self.st.alpha < 1.0 {
            // Fold the global alpha into the pixels.
            let Op::Sample { img, inv, shape, nearest } = op else { return };
            let al = (self.st.alpha * 255.0 + 0.5) as u32;
            let mut b = (*img).clone();
            b.px.iter_mut().for_each(|p| *p = raster::scale(*p, al));
            return self.run(Op::Sample { img: Arc::new(b), inv, shape, nearest });
        }
        self.run(op);
    }
    pub fn get(&self, x: i32, y: i32, w: u32, h: u32) -> Vec<u8> {
        let mut out = vec![0u8; w as usize * h as usize * 4];
        for j in 0..h as i32 {
            for i in 0..w as i32 {
                let (px, py) = (x + i, y + j);
                if px < 0 || py < 0 || px >= self.bmp.w as i32 || py >= self.bmp.h as i32 {
                    continue;
                }
                let c = self.bmp.px[py as usize * self.bmp.w as usize + px as usize];
                let a = c >> 24;
                if a > 0 {
                    let u = |v: u32| ((v * 255 + a / 2) / a).min(255) as u8;
                    let o = (j as usize * w as usize + i as usize) * 4;
                    out[o..o + 4].copy_from_slice(&[u(c >> 16 & 255), u(c >> 8 & 255), u(c & 255), a as u8]);
                }
            }
        }
        out
    }
    pub fn put(&mut self, d: &[u8], w: u32, x: i32, y: i32) {
        let b = Arc::make_mut(&mut self.bmp);
        for (k, p) in d.chunks_exact(4).enumerate() {
            let (px, py) = (x + (k as u32 % w.max(1)) as i32, y + (k as u32 / w.max(1)) as i32);
            if px >= 0 && py >= 0 && px < b.w as i32 && py < b.h as i32 {
                b.px[py as usize * b.w as usize + px as usize] = premul(Rgba { r: p[0], g: p[1], b: p[2], a: p[3] });
            }
        }
    }
    pub fn png(&self) -> Vec<u8> {
        let d = self.get(0, 0, self.bmp.w, self.bmp.h);
        let mut out = std::io::Cursor::new(vec![]);
        let _ = image::write_buffer_with_format(&mut out, &d, self.bmp.w, self.bmp.h, image::ExtendedColorType::Rgba8, image::ImageFormat::Png);
        out.into_inner()
    }

    /// Run one drawing command.
    pub fn op(&mut self, fonts: &FontCx, name: &str, a: &[f32], s: &str) {
        if a.iter().any(|v| !v.is_finite()) {
            return;
        }
        let g = |i: usize| a.get(i).copied().unwrap_or(0.0);
        let rect = |b: &mut dyn Sink| {
            b.mv(g(0), g(1));
            b.ln(g(0) + g(2), g(1));
            b.ln(g(0) + g(2), g(1) + g(3));
            b.ln(g(0), g(1) + g(3));
            b.cl();
        };
        let eo = s == "evenodd";
        match name {
            "save" => self.stack.push(self.st.clone()),
            "restore" => {
                if let Some(s) = self.stack.pop() {
                    self.st = s;
                }
            }
            "transform" if a.len() >= 6 => self.st.m = self.st.m.mul(&Mat { a: a[0], b: a[1], c: a[2], d: a[3], e: a[4], f: a[5] }),
            "setTransform" if a.len() >= 6 => self.st.m = Mat { a: a[0], b: a[1], c: a[2], d: a[3], e: a[4], f: a[5] },
            "beginPath" => self.path = Poly::default(),
            "moveTo" => self.xf().mv(g(0), g(1)),
            "lineTo" => {
                let e = self.path.is_empty();
                let mut x = self.xf();
                if e { x.mv(g(0), g(1)) } else { x.ln(g(0), g(1)) }
            }
            "bezierCurveTo" => {
                if self.path.is_empty() {
                    self.xf().mv(g(0), g(1));
                }
                self.xf().cu(g(0), g(1), g(2), g(3), g(4), g(5))
            }
            "quadraticCurveTo" => {
                if self.path.is_empty() {
                    self.xf().mv(g(0), g(1));
                }
                let p = self.path.last().unwrap_or_default();
                let (c, e) = (self.st.m.pt(g(0), g(1)), self.st.m.pt(g(2), g(3)));
                let k = 2.0 / 3.0;
                self.path.cu(p.0 + (c.0 - p.0) * k, p.1 + (c.1 - p.1) * k, e.0 + (c.0 - e.0) * k, e.1 + (c.1 - e.1) * k, e.0, e.1);
            }
            "arc" => self.arc(g(0), g(1), g(2).max(0.0), g(2).max(0.0), 0.0, g(3), g(4), g(5) != 0.0),
            "ellipse" => self.arc(g(0), g(1), g(2).max(0.0), g(3).max(0.0), g(4), g(5), g(6), g(7) != 0.0),
            "arcTo" => {
                let Some(inv) = self.st.m.invert() else { return };
                let p0 = self.path.last().map_or((g(0), g(1)), |p| inv.pt(p.0, p.1));
                let (p1, p2, r) = ((g(0), g(1)), (g(2), g(3)), g(4));
                let (u, v) = ((p0.0 - p1.0, p0.1 - p1.1), (p2.0 - p1.0, p2.1 - p1.1));
                let (lu, lv) = (u.0.hypot(u.1), v.0.hypot(v.1));
                let cross = u.0 * v.1 - u.1 * v.0;
                if lu < 1e-6 || lv < 1e-6 || cross.abs() < 1e-6 || r <= 0.0 {
                    return self.op(fonts, "lineTo", &a[..2.min(a.len())], "");
                }
                let half = ((u.0 * v.0 + u.1 * v.1) / (lu * lv)).clamp(-1.0, 1.0).acos() / 2.0;
                let d = r / half.tan();
                let (t0, t1) = ((p1.0 + u.0 / lu * d, p1.1 + u.1 / lu * d), (p1.0 + v.0 / lv * d, p1.1 + v.1 / lv * d));
                let (bx, by) = (u.0 / lu + v.0 / lv, u.1 / lu + v.1 / lv);
                let bl = bx.hypot(by);
                let h = r / half.sin();
                let c = (p1.0 + bx / bl * h, p1.1 + by / bl * h);
                self.op(fonts, "lineTo", &[t0.0, t0.1], "");
                self.arc(c.0, c.1, r, r, 0.0, (t0.1 - c.1).atan2(t0.0 - c.0), (t1.1 - c.1).atan2(t1.0 - c.0), cross > 0.0);
            }
            "rect" => {
                rect(&mut self.xf());
                self.xf().mv(g(0), g(1));
            }
            "roundRect" => {
                let q = RRect { r: Rect::new(g(0), g(1), g(2), g(3)), rad: std::array::from_fn(|i| { let r = g(4 + i).min(g(2).abs() / 2.0).min(g(3).abs() / 2.0); (r, r) }) };
                let m = self.st.m;
                let p = Poly::rrect(&q).map(|x, y| m.pt(x, y));
                self.path.extend(p);
            }
            "path" => path_data(s, &mut self.xf()),
            "closePath" => self.path.cl(),
            "fill" => {
                let p = self.path.fill(Mat::ID, eo);
                self.draw(p, false)
            }
            "stroke" => {
                let p = self.path.clone();
                self.stroke(&p)
            }
            "clip" => {
                let p = self.path.fill(Mat::ID, eo);
                self.st.clips.push(Shape::Path(Arc::new(p)));
            }
            "fillRect" | "strokeRect" | "clearRect" => {
                let mut p = Poly::default();
                rect(&mut Xf { p: &mut p, m: self.st.m });
                match name {
                    "fillRect" => self.draw(p.fill(Mat::ID, false), false),
                    "strokeRect" => self.stroke(&p),
                    _ => {
                        let op = std::mem::replace(&mut self.st.op, LayerOp::DstOut);
                        self.run(Op::Fill(Shape::Path(Arc::new(p.fill(Mat::ID, false))), Brush::Solid(Rgba::BLACK)));
                        self.st.op = op;
                    }
                }
            }
            "fillText" | "strokeText" => self.text(fonts, s, g(0), g(1), a.get(2).copied(), name == "strokeText"),
            "fillStyle" => {
                if let Some(p) = paint(s) {
                    self.st.fill = p;
                }
            }
            "strokeStyle" => {
                if let Some(p) = paint(s) {
                    self.st.stroke = p;
                }
            }
            "globalAlpha" if (0.0..=1.0).contains(&g(0)) => self.st.alpha = g(0),
            "lineWidth" if g(0) > 0.0 => self.st.width = g(0),
            "miterLimit" if g(0) > 0.0 => self.st.miter = g(0),
            "lineDashOffset" => self.st.dash_off = g(0),
            "setLineDash" => {
                self.st.dash = a.to_vec();
                if a.len() % 2 == 1 {
                    self.st.dash.extend_from_slice(a);
                }
                if a.iter().sum::<f32>() <= 0.0 {
                    self.st.dash.clear();
                }
            }
            "lineCap" => self.st.cap = LineCap::from_kw(s).unwrap_or(self.st.cap),
            "lineJoin" => self.st.join = LineJoin::from_kw(s).unwrap_or(self.st.join),
            "font" => {
                if let Some(f) = font(s) {
                    self.st.font = f;
                }
            }
            "textAlign" => self.st.align = match s { "center" => 1, "right" | "end" => 2, _ => 0 },
            "textBaseline" => self.st.baseline = match s { "top" | "hanging" => 1, "middle" => 2, "bottom" | "ideographic" => 3, _ => 0 },
            "shadowColor" => self.st.shadow.0 = color(s).unwrap_or(self.st.shadow.0),
            "shadowOffsetX" => self.st.shadow.1 = g(0),
            "shadowOffsetY" => self.st.shadow.2 = g(0),
            "shadowBlur" => self.st.shadow.3 = g(0).max(0.0),
            "imageSmoothingEnabled" => self.st.smooth = g(0) != 0.0,
            "globalCompositeOperation" => {
                self.st.op = match s {
                    "source-over" => LayerOp::Blend(Blend::Normal),
                    "destination-in" => LayerOp::DstIn,
                    "destination-out" => LayerOp::DstOut,
                    "destination-over" => LayerOp::DstOver,
                    "source-out" => LayerOp::SrcOut,
                    "source-in" => LayerOp::SrcIn,
                    "source-atop" => LayerOp::SrcAtop,
                    "copy" => LayerOp::Copy,
                    "xor" => LayerOp::Xor,
                    "lighter" => LayerOp::Blend(Blend::PlusLighter),
                    s => Blend::from_kw(s).map_or(self.st.op, LayerOp::Blend),
                }
            }
            _ => {}
        }
        let _ = (FillRule::Nonzero, Color::Current);
    }
    pub fn hit(&self, x: f32, y: f32, evenodd: bool) -> bool {
        let q = self.path.fill(Mat::ID, evenodd);
        let mut n = 0;
        for s in &q.segs {
            let (up, a, b) = if s[1] < s[3] { (1, (s[0], s[1]), (s[2], s[3])) } else { (-1, (s[2], s[3]), (s[0], s[1])) };
            if y >= a.1 && y < b.1 && a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1) > x {
                n += up;
            }
        }
        if evenodd { n % 2 != 0 } else { n != 0 }
    }
}
