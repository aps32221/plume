//! Static SVG: shapes, paths, strokes, gradients, clips, text, `use` and images.
use crate::atom::{t, Atom};
use crate::css::color::{parse_legacy, Color, Rgba};
use crate::css::props::*;
use crate::css::token::{tokenize, P};
use crate::dom::*;
use crate::layout::abs::has_transform;
use crate::paint::build::{make_gradient, PaintEnv};
use crate::paint::list::*;
use crate::paint::{ops_matrix, Mat, Rect};
use crate::style::Styler;
use crate::text::{FontCx, OutlineCmd};
use std::rc::Rc;
use std::sync::Arc;

// ---------- numbers and paths ----------

struct Nums<'a> {
    s: &'a [u8],
    i: usize,
}
impl<'a> Nums<'a> {
    fn new(s: &'a str) -> Self {
        Nums { s: s.as_bytes(), i: 0 }
    }
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b',') {
            self.i += 1;
        }
    }
    fn num(&mut self) -> Option<f32> {
        self.ws();
        let st = self.i;
        let s = self.s;
        let mut i = st;
        if i < s.len() && matches!(s[i], b'+' | b'-') {
            i += 1;
        }
        let d0 = i;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
        }
        let mut digits = i - d0;
        if i < s.len() && s[i] == b'.' {
            let f = i + 1;
            i = f;
            while i < s.len() && s[i].is_ascii_digit() {
                i += 1;
            }
            digits += i - f;
        }
        if digits == 0 {
            return None;
        }
        if i + 1 < s.len() && matches!(s[i], b'e' | b'E') {
            let mut j = i + 1;
            if matches!(s[j], b'+' | b'-') {
                j += 1;
            }
            if j < s.len() && s[j].is_ascii_digit() {
                while j < s.len() && s[j].is_ascii_digit() {
                    j += 1;
                }
                i = j;
            }
        }
        self.i = i;
        std::str::from_utf8(&s[st..i]).ok()?.parse().ok()
    }
    fn flag(&mut self) -> Option<bool> {
        self.ws();
        let c = *self.s.get(self.i)?;
        self.i += 1;
        match c {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }
    fn cmd(&mut self) -> Option<u8> {
        self.ws();
        let c = *self.s.get(self.i)?;
        c.is_ascii_alphabetic().then(|| {
            self.i += 1;
            c
        })
    }
}

pub trait Sink {
    fn mv(&mut self, x: f32, y: f32);
    fn ln(&mut self, x: f32, y: f32);
    fn cu(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32);
    fn cl(&mut self);
}
impl Sink for PathBuilder {
    fn mv(&mut self, x: f32, y: f32) {
        self.move_to(x, y)
    }
    fn ln(&mut self, x: f32, y: f32) {
        self.line_to(x, y)
    }
    fn cu(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.cubic_to(a, b, c, d, x, y)
    }
    fn cl(&mut self) {
        self.close()
    }
}

/// Parse SVG path data; stops at the first error, keeping what came before.
pub fn path_data(d: &str, out: &mut dyn Sink) {
    let mut n = Nums::new(d);
    let (mut x, mut y, mut sx, mut sy) = (0f32, 0f32, 0f32, 0f32);
    let mut prev: Option<(u8, f32, f32)> = None;
    let mut cmd = 0u8;
    let mut first = true;
    loop {
        match n.cmd() {
            Some(c) => cmd = c,
            None => {
                n.ws();
                if n.i >= n.s.len() || first {
                    return;
                }
                cmd = match cmd {
                    b'M' => b'L',
                    b'm' => b'l',
                    b'Z' | b'z' => return,
                    c => c,
                };
            }
        }
        if first && !matches!(cmd, b'M' | b'm') {
            return;
        }
        first = false;
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        let mut keep = None;
        let r: Option<()> = (|| {
            match cmd.to_ascii_uppercase() {
                b'M' => {
                    (x, y) = (ox + n.num()?, oy + n.num()?);
                    (sx, sy) = (x, y);
                    out.mv(x, y);
                }
                b'L' => {
                    (x, y) = (ox + n.num()?, oy + n.num()?);
                    out.ln(x, y);
                }
                b'H' => {
                    x = ox + n.num()?;
                    out.ln(x, y);
                }
                b'V' => {
                    y = oy + n.num()?;
                    out.ln(x, y);
                }
                b'Z' => {
                    out.cl();
                    (x, y) = (sx, sy);
                }
                b'C' => {
                    let v = [n.num()?, n.num()?, n.num()?, n.num()?, n.num()?, n.num()?];
                    out.cu(ox + v[0], oy + v[1], ox + v[2], oy + v[3], ox + v[4], oy + v[5]);
                    (x, y) = (ox + v[4], oy + v[5]);
                    keep = Some((b'C', ox + v[2], oy + v[3]));
                }
                b'S' => {
                    let v = [n.num()?, n.num()?, n.num()?, n.num()?];
                    let (a, b) = match prev {
                        Some((b'C', px, py)) => (2.0 * x - px, 2.0 * y - py),
                        _ => (x, y),
                    };
                    out.cu(a, b, ox + v[0], oy + v[1], ox + v[2], oy + v[3]);
                    (x, y) = (ox + v[2], oy + v[3]);
                    keep = Some((b'C', ox + v[0], oy + v[1]));
                }
                c @ (b'Q' | b'T') => {
                    let (qx, qy) = if c == b'Q' {
                        (ox + n.num()?, oy + n.num()?)
                    } else {
                        match prev {
                            Some((b'Q', px, py)) => (2.0 * x - px, 2.0 * y - py),
                            _ => (x, y),
                        }
                    };
                    let (ex, ey) = (ox + n.num()?, oy + n.num()?);
                    let k = 2.0 / 3.0;
                    out.cu(x + (qx - x) * k, y + (qy - y) * k, ex + (qx - ex) * k, ey + (qy - ey) * k, ex, ey);
                    (x, y) = (ex, ey);
                    keep = Some((b'Q', qx, qy));
                }
                b'A' => {
                    let (rx, ry, rot) = (n.num()?, n.num()?, n.num()?);
                    let (large, sweep) = (n.flag()?, n.flag()?);
                    let (ex, ey) = (ox + n.num()?, oy + n.num()?);
                    arc(out, x, y, rx, ry, rot, large, sweep, ex, ey);
                    (x, y) = (ex, ey);
                }
                _ => return None,
            }
            Some(())
        })();
        if r.is_none() {
            return;
        }
        prev = keep;
    }
}

#[allow(clippy::too_many_arguments)]
fn arc(out: &mut dyn Sink, x0: f32, y0: f32, rx: f32, ry: f32, rot: f32, large: bool, sweep: bool, x: f32, y: f32) {
    let (mut rx, mut ry) = (rx.abs() as f64, ry.abs() as f64);
    if rx == 0.0 || ry == 0.0 {
        return out.ln(x, y);
    }
    if x0 == x && y0 == y {
        return;
    }
    let (s, c) = (rot as f64).to_radians().sin_cos();
    let (dx, dy) = ((x0 - x) as f64 / 2.0, (y0 - y) as f64 / 2.0);
    let (x1, y1) = (c * dx + s * dy, -s * dx + c * dy);
    let l = (x1 / rx).powi(2) + (y1 / ry).powi(2);
    if l > 1.0 {
        rx *= l.sqrt();
        ry *= l.sqrt();
    }
    let num = (rx * ry).powi(2) - (rx * y1).powi(2) - (ry * x1).powi(2);
    let den = (rx * y1).powi(2) + (ry * x1).powi(2);
    let k = (num.max(0.0) / den).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let (cx1, cy1) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let (cx, cy) = (c * cx1 - s * cy1 + (x0 + x) as f64 / 2.0, s * cx1 + c * cy1 + (y0 + y) as f64 / 2.0);
    let a0 = ((y1 - cy1) / ry).atan2((x1 - cx1) / rx);
    let a1 = ((-y1 - cy1) / ry).atan2((-x1 - cx1) / rx);
    let mut d = a1 - a0;
    if sweep && d < 0.0 {
        d += std::f64::consts::TAU;
    } else if !sweep && d > 0.0 {
        d -= std::f64::consts::TAU;
    }
    let n = (d.abs() / std::f64::consts::FRAC_PI_2 - 1e-6).ceil().max(1.0) as i32;
    let st = d / n as f64;
    let kk = 4.0 / 3.0 * (st / 4.0).tan();
    let p = |u: f64, v: f64| ((cx + c * rx * u - s * ry * v) as f32, (cy + s * rx * u + c * ry * v) as f32);
    for i in 0..n {
        let (a, b) = (a0 + st * i as f64, a0 + st * (i + 1) as f64);
        let ((sa, ca), (sb, cb)) = (a.sin_cos(), b.sin_cos());
        let (p1, p2, mut p3) = (p(ca - kk * sa, sa + kk * ca), p(cb + kk * sb, sb - kk * cb), p(cb, sb));
        if i == n - 1 {
            p3 = (x, y);
        }
        out.cu(p1.0, p1.1, p2.0, p2.1, p3.0, p3.1);
    }
}

/// Polylines in user space, for stroking.
#[derive(Default, Clone, Debug)]
pub struct Poly {
    subs: Vec<(Vec<(f32, f32)>, bool)>,
    /// Device pixels per unit, for curve flattening (0 = 1).
    tol: f32,
}
impl Sink for Poly {
    fn mv(&mut self, x: f32, y: f32) {
        self.start(x, y)
    }
    fn ln(&mut self, x: f32, y: f32) {
        self.to(x, y)
    }
    fn cu(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.reopen();
        let Some(&a) = self.subs.last().and_then(|s| s.0.last()) else { return };
        let k = if self.tol > 0.0 { self.tol } else { 1.0 };
        let e = (a.0 - 2.0 * x1 + x2).hypot(a.1 - 2.0 * y1 + y2).max((x1 - 2.0 * x2 + x).hypot(y1 - 2.0 * y2 + y)) * k;
        let n = ((e * 6.0).sqrt().ceil() as usize).clamp(1, 128);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let (k0, k1, k2, k3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.to(k0 * a.0 + k1 * x1 + k2 * x2 + k3 * x, k0 * a.1 + k1 * y1 + k2 * y2 + k3 * y);
        }
    }
    fn cl(&mut self) {
        if let Some(s) = self.subs.last_mut() {
            if s.0.len() > 1 && s.0.first() == s.0.last() {
                s.0.pop();
            }
            s.1 = true;
        }
    }
}
impl Poly {
    pub fn is_empty(&self) -> bool {
        self.subs.is_empty()
    }
    pub fn last(&self) -> Option<(f32, f32)> {
        self.subs.last().and_then(|s| if s.1 { s.0.first() } else { s.0.last() }).copied()
    }
    pub fn map(&self, f: impl Fn(f32, f32) -> (f32, f32)) -> Poly {
        Poly { subs: self.subs.iter().map(|(p, c)| (p.iter().map(|p| f(p.0, p.1)).collect(), *c)).collect(), tol: self.tol }
    }
    pub fn extend(&mut self, o: Poly) {
        self.subs.extend(o.subs);
    }
    pub fn set_tol(&mut self, t: f32) {
        self.tol = t;
    }
    pub fn start(&mut self, x: f32, y: f32) {
        self.subs.push((vec![(x, y)], false));
    }
    fn reopen(&mut self) {
        // Drawing after a close continues from the subpath's start.
        if let Some((p, true)) = self.subs.last() {
            let s = p[0];
            self.subs.push((vec![s], false));
        }
    }
    pub fn to(&mut self, x: f32, y: f32) {
        self.reopen();
        if let Some(s) = self.subs.last_mut() {
            if s.0.last() != Some(&(x, y)) || s.0.len() == 1 {
                s.0.push((x, y));
            }
        }
    }
    pub fn rrect(q: &RRect) -> Poly {
        let mut p = Poly::default();
        rrect(&mut p, q);
        p
    }
    pub fn fill(&self, m: Mat, evenodd: bool) -> Path {
        let mut b = PathBuilder::new(m);
        for (s, _) in &self.subs {
            b.poly(s);
        }
        b.build(evenodd)
    }
    pub fn bounds(&self) -> Option<Rect> {
        let mut it = self.subs.iter().flat_map(|s| s.0.iter());
        let f = it.next()?;
        let (mut x0, mut y0, mut x1, mut y1) = (f.0, f.1, f.0, f.1);
        for p in it {
            x0 = x0.min(p.0);
            x1 = x1.max(p.0);
            y0 = y0.min(p.1);
            y1 = y1.max(p.1);
        }
        Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
    }
    pub fn dash(&mut self, pat: &[f32], offset: f32) {
        let mut pat = pat.to_vec();
        if pat.len() % 2 == 1 {
            pat.extend(pat.clone());
        }
        let total: f32 = pat.iter().sum();
        if total <= 0.0 || pat.iter().any(|p| *p < 0.0) {
            return;
        }
        let mut out = vec![];
        for (pts, closed) in std::mem::take(&mut self.subs) {
            let mut pts = pts;
            if closed {
                pts.push(pts[0]);
            }
            let mut o = offset.rem_euclid(total);
            let mut k = 0;
            while o >= pat[k] {
                o -= pat[k];
                k = (k + 1) % pat.len();
                if o == 0.0 && pat[k] == 0.0 {
                    break;
                }
            }
            let mut left = pat[k] - o;
            let mut on = k % 2 == 0;
            let mut cur = if on { vec![pts[0]] } else { vec![] };
            let mut guard = 0;
            for w in pts.windows(2) {
                let (mut a, b) = (w[0], w[1]);
                let mut l = (b.0 - a.0).hypot(b.1 - a.1);
                while l > left && guard < 100_000 {
                    guard += 1;
                    let t = left / l;
                    a = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                    l -= left;
                    if on {
                        cur.push(a);
                        out.push((std::mem::take(&mut cur), false));
                    } else {
                        cur = vec![a];
                    }
                    on = !on;
                    k = (k + 1) % pat.len();
                    left = pat[k];
                }
                left -= l;
                if on {
                    cur.push(b);
                }
            }
            if on && cur.len() > 1 {
                out.push((cur, false));
            }
        }
        self.subs = out;
    }
    /// Outline of the stroked lines as a nonzero path.
    pub fn stroke(&self, w: f32, cap: LineCap, join: LineJoin, miter: f32, m: Mat) -> Path {
        let h = w / 2.0;
        let mut b = PathBuilder::new(m);
        // All pieces wind the same way, so overlaps do not cancel.
        let add = |b: &mut PathBuilder, p: &mut Vec<(f32, f32)>| {
            let a: f32 = (0..p.len()).map(|i| { let (q, r) = (p[i], p[(i + 1) % p.len()]); q.0 * r.1 - r.0 * q.1 }).sum();
            if a < 0.0 {
                p.reverse();
            }
            b.poly(p);
        };
        let circle = |b: &mut PathBuilder, c: (f32, f32)| {
            let mut t = Poly { tol: self.tol, ..Default::default() };
            rrect(&mut t, &RRect { r: Rect::new(c.0 - h, c.1 - h, w, w), rad: [(h, h); 4] });
            for (mut s, _) in t.subs {
                let a: f32 = (0..s.len()).map(|i| { let (q, r) = (s[i], s[(i + 1) % s.len()]); q.0 * r.1 - r.0 * q.1 }).sum();
                if a < 0.0 {
                    s.reverse();
                }
                b.poly(&s);
            }
        };
        for (pts, closed) in &self.subs {
            let mut p: Vec<(f32, f32)> = vec![];
            for q in pts {
                if p.last() != Some(q) {
                    p.push(*q);
                }
            }
            if p.len() == 1 {
                match cap {
                    LineCap::Round => circle(&mut b, p[0]),
                    LineCap::Square => add(&mut b, &mut vec![(p[0].0 - h, p[0].1 - h), (p[0].0 + h, p[0].1 - h), (p[0].0 + h, p[0].1 + h), (p[0].0 - h, p[0].1 + h)]),
                    _ => {}
                }
                continue;
            }
            let n = p.len();
            let segs = if *closed { n } else { n - 1 };
            let dir = |i: usize| {
                let (a, c) = (p[i % n], p[(i + 1) % n]);
                let l = (c.0 - a.0).hypot(c.1 - a.1).max(1e-9);
                ((c.0 - a.0) / l, (c.1 - a.1) / l)
            };
            for i in 0..segs {
                let (mut a, mut c) = (p[i], p[(i + 1) % n]);
                let d = dir(i);
                if cap == LineCap::Square && !closed {
                    if i == 0 {
                        a = (a.0 - d.0 * h, a.1 - d.1 * h);
                    }
                    if i == segs - 1 {
                        c = (c.0 + d.0 * h, c.1 + d.1 * h);
                    }
                }
                let o = (-d.1 * h, d.0 * h);
                add(&mut b, &mut vec![(a.0 + o.0, a.1 + o.1), (c.0 + o.0, c.1 + o.1), (c.0 - o.0, c.1 - o.1), (a.0 - o.0, a.1 - o.1)]);
                if i + 1 < segs || *closed {
                    let e = dir((i + 1) % n.max(1));
                    let v = p[(i + 1) % n];
                    let cross = d.0 * e.1 - d.1 * e.0;
                    let dot = d.0 * e.0 + d.1 * e.1;
                    if cross.abs() < 1e-6 && dot > 0.0 {
                        continue;
                    }
                    if join == LineJoin::Round {
                        circle(&mut b, v);
                        continue;
                    }
                    let s = if cross > 0.0 { -1.0 } else { 1.0 };
                    let (p1, p2) = ((v.0 - d.1 * h * s, v.1 + d.0 * h * s), (v.0 - e.1 * h * s, v.1 + e.0 * h * s));
                    let mut poly = vec![v, p1, p2];
                    // 1/sin(theta/2) <= limit
                    let sin2 = (1.0 + dot) / 2.0;
                    if join == LineJoin::Miter && sin2 > 1e-6 && 1.0 / sin2 <= miter * miter {
                        let k = h / sin2.sqrt();
                        let (mx, my) = (p1.0 + p2.0 - 2.0 * v.0, p1.1 + p2.1 - 2.0 * v.1);
                        let l = mx.hypot(my).max(1e-9);
                        poly = vec![v, p1, (v.0 + mx / l * k, v.1 + my / l * k), p2];
                    }
                    add(&mut b, &mut poly);
                }
            }
            if cap == LineCap::Round && !closed {
                circle(&mut b, p[0]);
                circle(&mut b, p[n - 1]);
            }
        }
        b.build(false)
    }
}

fn rrect(p: &mut dyn Sink, q: &RRect) {
    let r = &q.r;
    let k = 0.552_284_8;
    let (l, t, rr, b) = (r.x, r.y, r.right(), r.bottom());
    let [a, c, d, e] = q.rad;
    p.mv(l + a.0, t);
    p.ln(rr - c.0, t);
    if c.0 > 0.0 {
        p.cu(rr - c.0 + c.0 * k, t, rr, t + c.1 - c.1 * k, rr, t + c.1);
    }
    p.ln(rr, b - d.1);
    if d.0 > 0.0 {
        p.cu(rr, b - d.1 + d.1 * k, rr - d.0 + d.0 * k, b, rr - d.0, b);
    }
    p.ln(l + e.0, b);
    if e.0 > 0.0 {
        p.cu(l + e.0 - e.0 * k, b, l, b - e.1 + e.1 * k, l, b - e.1);
    }
    p.ln(l, t + a.1);
    if a.0 > 0.0 {
        p.cu(l, t + a.1 - a.1 * k, l + a.0 - a.0 * k, t, l + a.0, t);
    }
    p.cl();
}

/// `transform` attribute.
pub fn transform_attr(s: &str) -> Mat {
    let mut m = Mat::ID;
    let mut rest = s;
    while let Some(o) = rest.find('(') {
        let name = rest[..o].trim_matches(|c: char| c.is_whitespace() || c == ',');
        let Some(e) = rest[o..].find(')') else { break };
        let mut n = Nums::new(&rest[o + 1..o + e]);
        let mut v = vec![];
        while let Some(x) = n.num() {
            v.push(x);
            // Skip units such as "deg" and "px".
            while n.i < n.s.len() && n.s[n.i].is_ascii_alphabetic() {
                n.i += 1;
            }
        }
        let g = |i: usize| v.get(i).copied();
        // One bad function voids the whole list.
        if !matches!((name, v.len()), ("translate" | "scale", 1 | 2) | ("rotate", 1 | 3) | ("skewX" | "skewY", 1) | ("matrix", 6)) {
            return Mat::ID;
        }
        let t = match name {
            "translate" => Mat::translate(g(0).unwrap_or(0.0), g(1).unwrap_or(0.0)),
            "scale" => Mat::scale(g(0).unwrap_or(1.0), g(1).or(g(0)).unwrap_or(1.0)),
            "rotate" => {
                let r = Mat::rotate(g(0).unwrap_or(0.0));
                match (g(1), g(2)) {
                    (Some(x), Some(y)) => Mat::translate(x, y).mul(&r).mul(&Mat::translate(-x, -y)),
                    _ => r,
                }
            }
            "skewX" => Mat { c: g(0).unwrap_or(0.0).to_radians().tan(), ..Mat::ID },
            "skewY" => Mat { b: g(0).unwrap_or(0.0).to_radians().tan(), ..Mat::ID },
            "matrix" if v.len() >= 6 => Mat { a: v[0], b: v[1], c: v[2], d: v[3], e: v[4], f: v[5] },
            _ => Mat::ID,
        };
        m = m.mul(&t);
        rest = &rest[o + e + 1..];
    }
    m
}

// ---------- scenes ----------

#[derive(Clone, Debug)]
enum SPaint {
    Solid(Rgba),
    Grad(Rc<SGrad>, f32),
}
#[derive(Debug)]
struct SGrad {
    radial: bool,
    /// x1 y1 x2 y2, or cx cy r fx fy
    v: [f32; 5],
    bbox: bool,
    m: Mat,
    repeat: bool,
    stops: Vec<(f32, Rgba)>,
}
#[derive(Debug)]
struct Stroke {
    paint: SPaint,
    w: f32,
    cap: LineCap,
    join: LineJoin,
    miter: f32,
    dash: Vec<f32>,
    off: f32,
}
#[derive(Debug)]
struct Draw {
    poly: Poly,
    m: Mat,
    fill: Option<SPaint>,
    evenodd: bool,
    stroke: Option<Stroke>,
}
#[derive(Debug)]
enum SNode {
    Draw(Draw),
    Push(f32, Blend),
    Pop,
    Clip(Vec<(Poly, Mat, bool)>),
    Unclip,
    Image { url: Rc<str>, r: Rect, m: Mat, stretch: bool },
}
/// A flattened SVG fragment.
#[derive(Debug, Default)]
pub struct Scene {
    pub view: Option<[f32; 4]>,
    pub stretch: bool,
    pub slice: bool,
    align: (f32, f32),
    /// Natural size.
    pub size: (Option<f32>, Option<f32>),
    nodes: Vec<SNode>,
}
impl PartialEq for Scene {
    fn eq(&self, o: &Scene) -> bool {
        std::ptr::eq(self, o)
    }
}

fn view_box(e: &Element) -> Option<[f32; 4]> {
    let mut n = Nums::new(e.attr(t::viewBox)?);
    let v = [n.num()?, n.num()?, n.num()?, n.num()?];
    (v[2] > 0.0 && v[3] > 0.0).then_some(v)
}
fn abs_len(s: Option<&str>) -> Option<f32> {
    let s = s?.trim();
    if s.ends_with('%') || s.eq_ignore_ascii_case("auto") {
        return None;
    }
    let mut n = Nums::new(s);
    let v = n.num()?;
    let k = match s[n.i..].trim().to_ascii_lowercase().as_str() {
        "" | "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "em" => 16.0,
        "ex" => 8.0,
        _ => return None,
    };
    Some(v * k)
}
pub fn natural_size(e: &Element) -> (Option<f32>, Option<f32>, Option<f32>) {
    let (w, h) = (abs_len(e.attr(t::width)), abs_len(e.attr(t::height)));
    let r = view_box(e).map(|v| v[2] / v[3]);
    let r = match (w, h) {
        (Some(w), Some(h)) if h > 0.0 => Some(w / h),
        _ => r,
    };
    let pair = |a: Option<f32>, b: Option<f32>, f: &dyn Fn(f32, f32) -> f32| a.or(match (b, r) {
        (Some(b), Some(r)) => Some(f(b, r)),
        _ => None,
    });
    (pair(w, h, &|h, r| h * r), pair(h, w, &|w, r| w / r), r)
}

struct SCx<'a, 'b, 's> {
    st: &'b mut Styler<'s>,
    fonts: &'a FontCx,
    nodes: Vec<SNode>,
    vp: (f32, f32),
    depth: u32,
    in_clip: Option<Vec<(Poly, Mat, bool)>>,
    pen: (f32, f32),
}

/// Flatten the content of an `<svg>` element.
pub fn build(st: &mut Styler, n: NodeId, s: &Rc<Style>, port: Option<(f32, f32)>) -> Scene {
    let doc = st.m.doc;
    let e = doc.elem(n).unwrap();
    let view = view_box(e);
    let (w, h, _) = natural_size(e);
    let vp = view.map_or((w.unwrap_or(300.0), h.unwrap_or(150.0)), |v| (v[2], v[3]));
    let vp = if view.is_none() { port.unwrap_or(vp) } else { vp };
    let fonts = st.fonts;
    let mut cx = SCx { st, fonts, nodes: vec![], vp, depth: 0, in_clip: None, pen: (0.0, 0.0) };
    for c in doc.children(n) {
        cx.node(c, s, Mat::ID);
    }
    let nodes = cx.nodes;
    let (stretch, slice, align) = aspect(e.attr(t::preserveAspectRatio));
    Scene { view, stretch, slice, align, size: (w, h), nodes }
}

fn aspect(a: Option<&str>) -> (bool, bool, (f32, f32)) {
    let a = a.unwrap_or("");
    let f = |k: &str| if a.contains(&format!("{k}Min")) { 0.0 } else if a.contains(&format!("{k}Max")) { 1.0 } else { 0.5 };
    (a.trim().starts_with("none"), a.contains("slice"), (f("x"), f("Y")))
}

fn view_mat(v: &[f32; 4], w: f32, h: f32, stretch: bool, slice: bool, al: (f32, f32)) -> Mat {
    let (mut sx, mut sy) = (w / v[2], h / v[3]);
    if !stretch {
        let k = if slice { sx.max(sy) } else { sx.min(sy) };
        (sx, sy) = (k, k);
    }
    let (tx, ty) = ((w - v[2] * sx) * al.0, (h - v[3] * sy) * al.1);
    Mat { a: sx, d: sy, e: tx - v[0] * sx, f: ty - v[1] * sy, b: 0.0, c: 0.0 }
}

impl SCx<'_, '_, '_> {
    /// A geometry length; percentages refer to the viewport.
    fn len(&self, e: &Element, a: &str, base: f32, s: &Style) -> Option<f32> {
        let v = e.attr(Atom::new(a))?.trim();
        if let Some(p) = v.strip_suffix('%') {
            return Some(p.trim().parse::<f32>().ok()? / 100.0 * base);
        }
        if let Some(p) = v.strip_suffix("em") {
            return Some(p.trim().parse::<f32>().ok()? * s.font.size);
        }
        abs_len(Some(v))
    }

    fn href(&self, e: &Element) -> Option<NodeId> {
        let h = e.attr(t::href).or(e.attr(t::xlink_href))?;
        self.st.m.doc.element_by_id(h.strip_prefix('#')?)
    }
    fn by_url(&self, u: &str) -> Option<NodeId> {
        let i = u.rfind('#')?;
        self.st.m.doc.element_by_id(&u[i + 1..])
    }

    fn paint(&mut self, p: &Paint, s: &Style, op: f32) -> Option<SPaint> {
        let fade = |c: Rgba| Rgba { a: (c.a as f32 * op).round() as u8, ..c };
        match p {
            Paint::None => None,
            Paint::Color(c) => Some(SPaint::Solid(fade(c.get(s.text.color)))),
            Paint::Url(u) => {
                let n = self.by_url(u)?;
                let g = self.gradient(n)?;
                match g.stops.len() {
                    0 => None,
                    1 => Some(SPaint::Solid(fade(g.stops[0].1))),
                    _ => Some(SPaint::Grad(Rc::new(g), op)),
                }
            }
        }
    }

    fn gradient(&mut self, n: NodeId) -> Option<SGrad> {
        let doc = self.st.m.doc;
        let e = doc.elem(n)?;
        let radial = match e.name {
            t::linearGradient => false,
            t::radialGradient => true,
            _ => return None,
        };
        // Attributes and stops may come from referenced gradients.
        let mut chain = vec![n];
        while let Some(h) = doc.elem(*chain.last().unwrap()).and_then(|e| self.href(e)) {
            if chain.contains(&h) || chain.len() > 8 {
                break;
            }
            chain.push(h);
        }
        let attr = |a: Atom| chain.iter().find_map(|&c| doc.attr(c, a));
        let bbox = attr(t::gradientUnits) != Some("userSpaceOnUse");
        let num = |a: Atom, d: f32, base: f32| -> f32 {
            match attr(a) {
                None => {
                    if bbox {
                        d
                    } else {
                        d * base
                    }
                }
                Some(v) => match v.trim().strip_suffix('%') {
                    Some(p) => p.trim().parse::<f32>().unwrap_or(0.0) / 100.0 * if bbox { 1.0 } else { base },
                    None => abs_len(Some(v)).unwrap_or(0.0),
                },
            }
        };
        let (w, h) = self.vp;
        let v = if radial {
            let (cx, cy) = (num(t::cx, 0.5, w), num(t::cy, 0.5, h));
            let r = num(t::r, 0.5, w.hypot(h) / std::f32::consts::SQRT_2);
            [cx, cy, r, if attr(t::fx).is_some() { num(t::fx, 0.5, w) } else { cx }, if attr(t::fy).is_some() { num(t::fy, 0.5, h) } else { cy }]
        } else {
            [num(t::x1, 0.0, w), num(t::y1, 0.0, h), num(t::x2, 1.0, w), num(t::y2, 0.0, h), 0.0]
        };
        let src = chain.iter().copied().find(|&c| doc.children(c).any(|k| doc.elem(k).is_some_and(|e| e.name == t::stop)));
        let mut stops: Vec<(f32, Rgba)> = vec![];
        for k in src.into_iter().flat_map(|c| doc.children(c)) {
            let Some(e) = doc.elem(k).filter(|e| e.name == t::stop) else { continue };
            let style = e.attr(t::style).unwrap_or("");
            let prop = |name: &str| -> Option<String> {
                style
                    .split(';')
                    .find_map(|d| d.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_owned()))
                    .or_else(|| e.attr(Atom::new(name)).map(str::to_owned))
            };
            let c = prop("stop-color")
                .and_then(|c| {
                    let toks = tokenize(&c);
                    crate::css::color::parse_color(&mut P::new(&toks, &c)).map(|c| c.get(Rgba::BLACK)).or_else(|| parse_legacy(&c))
                })
                .unwrap_or(Rgba::BLACK);
            let pct = |s: &str| -> Option<f32> {
                match s.trim().strip_suffix('%') {
                    Some(p) => p.trim().parse::<f32>().ok().map(|v| v / 100.0),
                    None => s.trim().parse().ok(),
                }
            };
            let op = prop("stop-opacity").and_then(|o| pct(&o)).unwrap_or(1.0).clamp(0.0, 1.0);
            let at = e.attr(t::offset).and_then(pct).unwrap_or(0.0).clamp(0.0, 1.0);
            let at = stops.last().map_or(at, |l| at.max(l.0));
            stops.push((at, Rgba { a: (c.a as f32 * op).round() as u8, ..c }));
        }
        let m = attr(t::gradientTransform).map_or(Mat::ID, transform_attr);
        Some(SGrad { radial, v, bbox, m, repeat: attr(t::spreadMethod) == Some("repeat"), stops })
    }

    fn node(&mut self, n: NodeId, parent: &Rc<Style>, m: Mat) {
        let doc = self.st.m.doc;
        let Some(e) = doc.elem(n) else { return };
        if e.ns != Ns::Svg || self.depth > 40 {
            return;
        }
        if matches!(
            e.name,
            t::defs | t::symbol | t::clipPath | t::mask | t::linearGradient | t::radialGradient | t::title | t::desc | t::style | t::script | t::foreignObject | t::marker_ | t::pattern | t::filter_
        ) {
            return;
        }
        let s = self.st.style_element(n, parent);
        if s.bx.display == Display::None {
            return;
        }
        let mut m = m;
        if let Some(t) = e.attr(t::transform) {
            let o = &s.fx.origin;
            let set = |l: &crate::css::values::Lp, b: f32| if *l == crate::css::values::Lp::pct(50.0) { 0.0 } else { l.resolve(b) };
            let (ox, oy) = (set(&o.0, self.vp.0), set(&o.1, self.vp.1));
            m = m.mul(&Mat::translate(ox, oy)).mul(&transform_attr(t)).mul(&Mat::translate(-ox, -oy));
        } else if has_transform(&s) {
            let (w, h) = self.vp;
            let f = &s.fx;
            let d = |l: &crate::css::values::Lp, b: f32| if *l == crate::css::values::Lp::pct(50.0) { 0.0 } else { l.resolve(b) };
            let (ox, oy) = (d(&f.origin.0, w), d(&f.origin.1, h));
            m = m.mul(&Mat::translate(ox, oy)).mul(&ops_matrix(&f.transform, w, h)).mul(&Mat::translate(-ox, -oy));
        }
        self.depth += 1;
        let clip_mode = self.in_clip.is_some();
        let mut clipped = false;
        if let (ClipPath::Url(u), false) = (&s.fx.clip_path, clip_mode) {
            if let Some(c) = self.by_url(u) {
                self.in_clip = Some(vec![]);
                let bbox_units = doc.attr(c, Atom::new("clipPathUnits")) == Some("objectBoundingBox");
                let cm = doc.attr(c, t::transform).map_or(m, |t| m.mul(&transform_attr(t)));
                if !bbox_units {
                    let cs = self.st.style_element(c, parent);
                    for k in doc.children(c) {
                        self.node(k, &cs, cm);
                    }
                }
                let v = self.in_clip.take().unwrap();
                if !bbox_units {
                    self.nodes.push(SNode::Clip(v));
                    clipped = true;
                }
            }
        }
        let group = !clip_mode && (s.fx.opacity < 1.0 || s.fx.blend != Blend::Normal);
        if group {
            self.nodes.push(SNode::Push(s.fx.opacity, s.fx.blend));
        }
        let (vw, vh) = self.vp;
        let diag = vw.hypot(vh) / std::f32::consts::SQRT_2;
        let tol = m.det().abs().sqrt().max(1.0) * 2.0;
        let mut poly = Poly { tol, ..Default::default() };
        let g = |me: &Self, a: &str, b: f32| me.len(e, a, b, &s);
        match e.name {
            t::path => {
                path_data(e.attr(t::d).unwrap_or(""), &mut poly);
                self.shape(poly, m, &s);
            }
            t::rect => {
                let (x, y) = (g(self, "x", vw).unwrap_or(0.0), g(self, "y", vh).unwrap_or(0.0));
                let (w, h) = (g(self, "width", vw).unwrap_or(0.0), g(self, "height", vh).unwrap_or(0.0));
                let (rx, ry) = (g(self, "rx", vw), g(self, "ry", vh));
                let (rx, ry) = (rx.or(ry).unwrap_or(0.0).clamp(0.0, w.max(0.0) / 2.0), ry.or(rx).unwrap_or(0.0).clamp(0.0, h.max(0.0) / 2.0));
                if w > 0.0 && h > 0.0 {
                    let rad = if rx > 0.0 && ry > 0.0 { (rx, ry) } else { (0.0, 0.0) };
                    rrect(&mut poly, &RRect { r: Rect::new(x, y, w, h), rad: [rad; 4] });
                    self.shape(poly, m, &s);
                }
            }
            t::circle | t::ellipse => {
                let (cx, cy) = (g(self, "cx", vw).unwrap_or(0.0), g(self, "cy", vh).unwrap_or(0.0));
                let (rx, ry) = if e.name == t::circle {
                    let r = g(self, "r", diag).unwrap_or(0.0);
                    (r, r)
                } else {
                    let (a, b) = (g(self, "rx", vw), g(self, "ry", vh));
                    (a.or(b).unwrap_or(0.0), b.or(a).unwrap_or(0.0))
                };
                if rx > 0.0 && ry > 0.0 {
                    rrect(&mut poly, &RRect { r: Rect::new(cx - rx, cy - ry, rx * 2.0, ry * 2.0), rad: [(rx, ry); 4] });
                    self.shape(poly, m, &s);
                }
            }
            t::line => {
                poly.start(g(self, "x1", vw).unwrap_or(0.0), g(self, "y1", vh).unwrap_or(0.0));
                poly.to(g(self, "x2", vw).unwrap_or(0.0), g(self, "y2", vh).unwrap_or(0.0));
                self.shape(poly, m, &s);
            }
            t::polyline | t::polygon => {
                let mut n = Nums::new(e.attr(t::points).unwrap_or(""));
                let mut first = true;
                while let (Some(x), Some(y)) = (n.num(), n.num()) {
                    if first {
                        poly.start(x, y);
                    } else {
                        poly.to(x, y);
                    }
                    first = false;
                }
                if e.name == t::polygon {
                    poly.cl();
                }
                self.shape(poly, m, &s);
            }
            t::use_ => {
                if let Some(r) = self.href(e).filter(|&r| r != n && !doc.ancestors(n).any(|a| a == r)) {
                    let (x, y) = (g(self, "x", vw).unwrap_or(0.0), g(self, "y", vh).unwrap_or(0.0));
                    let mm = m.mul(&Mat::translate(x, y));
                    let re = doc.elem(r).unwrap();
                    if re.name == t::symbol || re.name == t::svg {
                        let rs = self.st.style_element(r, &s);
                        let (w, h) = (g(self, "width", vw), g(self, "height", vh));
                        self.viewport(r, re, &rs, mm, w, h);
                    } else {
                        self.node(r, &s, mm);
                    }
                }
            }
            t::svg => {
                let (x, y) = (g(self, "x", vw).unwrap_or(0.0), g(self, "y", vh).unwrap_or(0.0));
                let (w, h) = (g(self, "width", vw), g(self, "height", vh));
                self.viewport(n, e, &s, m.mul(&Mat::translate(x, y)), w, h);
            }
            t::image => {
                if let (Some(u), false) = (e.attr(t::href).or(e.attr(t::xlink_href)), clip_mode) {
                    let url = with_base(self.st.base_url(), || resolve_url(u));
                    let r = Rect::new(g(self, "x", vw).unwrap_or(0.0), g(self, "y", vh).unwrap_or(0.0), g(self, "width", vw).unwrap_or(0.0), g(self, "height", vh).unwrap_or(0.0));
                    let stretch = aspect(e.attr(t::preserveAspectRatio)).0;
                    self.nodes.push(SNode::Image { url, r, m, stretch });
                }
            }
            t::text => {
                self.pen = (0.0, 0.0);
                self.text(n, e, &s, m, true);
            }
            t::switch => {
                if let Some(c) = doc.children(n).find(|&c| doc.elem(c).is_some_and(|e| e.name != t::foreignObject)) {
                    self.node(c, &s, m);
                }
            }
            _ => {
                for c in doc.children(n) {
                    self.node(c, &s, m);
                }
            }
        }
        if group {
            self.nodes.push(SNode::Pop);
        }
        if clipped {
            self.nodes.push(SNode::Unclip);
        }
        self.depth -= 1;
    }

    /// Nested `<svg>` or `<symbol>`.
    fn viewport(&mut self, n: NodeId, e: &Element, s: &Rc<Style>, m: Mat, w: Option<f32>, h: Option<f32>) {
        let old = self.vp;
        let (w, h) = (w.unwrap_or(old.0), h.unwrap_or(old.1));
        let mut m = m;
        self.vp = (w, h);
        if let Some(v) = view_box(e) {
            let (st, sl, al) = aspect(e.attr(t::preserveAspectRatio));
            m = m.mul(&view_mat(&v, w, h, st, sl, al));
            self.vp = (v[2], v[3]);
        }
        for c in self.st.m.doc.children(n) {
            self.node(c, s, m);
        }
        self.vp = old;
    }

    /// Fill a shape with a `<pattern>`: its content is repeated under a clip.
    fn pattern(&mut self, n: NodeId, poly: &Poly, m: Mat, evenodd: bool, s: &Rc<Style>) {
        let doc = self.st.m.doc;
        let mut chain = vec![n];
        while let Some(h) = doc.elem(*chain.last().unwrap()).and_then(|e| self.href(e)) {
            if chain.contains(&h) || chain.len() > 8 {
                break;
            }
            chain.push(h);
        }
        if self.depth > 12 {
            return;
        }
        let attr = |a: &str| chain.iter().find_map(|&c| doc.attr(c, Atom::new(a)));
        let Some(b) = poly.bounds() else { return };
        let user = attr("patternUnits") == Some("userSpaceOnUse");
        let num = |a: &str, base: f32, off: f32| -> f32 {
            let Some(v) = attr(a) else { return if user { 0.0 } else { off } };
            let v = v.trim();
            match v.strip_suffix('%') {
                Some(p) => p.trim().parse::<f32>().unwrap_or(0.0) / 100.0 * base + if user { 0.0 } else { off },
                None => {
                    let x = abs_len(Some(v)).unwrap_or(0.0);
                    if user { x } else { x * base + off }
                }
            }
        };
        let (bw, bh) = if user { self.vp } else { (b.w, b.h) };
        let (x, y) = (num("x", bw, b.x), num("y", bh, b.y));
        let (w, h) = (num("width", bw, 0.0), num("height", bh, 0.0));
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let pm = attr("patternTransform").map_or(Mat::ID, transform_attr);
        let Some(inv) = pm.invert() else { return };
        let r = inv.bounds(&b);
        let (i0, i1) = (((r.x - x) / w).floor() as i32, ((r.right() - x) / w).ceil() as i32);
        let (j0, j1) = (((r.y - y) / h).floor() as i32, ((r.bottom() - y) / h).ceil() as i32);
        if (i1 - i0) as i64 * (j1 - j0) as i64 > 4000 {
            return;
        }
        let Some(src) = chain.iter().copied().find(|&c| doc.children(c).any(|k| doc.elem(k).is_some())) else { return };
        let view = chain.iter().find_map(|&c| doc.elem(c).and_then(view_box));
        let inner = match view {
            Some(v) => {
                let (st, sl, al) = aspect(attr("preserveAspectRatio"));
                view_mat(&v, w, h, st, sl, al)
            }
            None if attr("patternContentUnits") == Some("objectBoundingBox") => Mat::scale(b.w, b.h),
            None => Mat::ID,
        };
        let ps = self.st.style_element(src, s);
        self.nodes.push(SNode::Clip(vec![(poly.clone(), m, evenodd)]));
        self.depth += 1;
        for j in j0..j1 {
            for i in i0..i1 {
                let tm = m.mul(&pm).mul(&Mat::translate(i as f32 * w, j as f32 * h));
                let mut cell = Poly { tol: poly.tol, ..Default::default() };
                rrect(&mut cell, &RRect { r: Rect::new(x, y, w, h), rad: [(0.0, 0.0); 4] });
                self.nodes.push(SNode::Clip(vec![(cell, tm, false)]));
                let cm = tm.mul(&Mat::translate(x, y)).mul(&inner);
                for c in doc.children(src) {
                    self.node(c, &ps, cm);
                }
                self.nodes.push(SNode::Unclip);
            }
        }
        self.depth -= 1;
        self.nodes.push(SNode::Unclip);
    }

    fn shape(&mut self, poly: Poly, m: Mat, s: &Rc<Style>) {
        if poly.subs.is_empty() {
            return;
        }
        if let Some(c) = &mut self.in_clip {
            c.push((poly, m, s.svg.clip_rule == FillRule::Evenodd));
            return;
        }
        if s.text.visibility != Visibility::Visible {
            return;
        }
        let v = s.svg.clone();
        if let Paint::Url(u) = &v.fill {
            if let Some(p) = self.by_url(u).filter(|&p| self.st.m.doc.elem(p).is_some_and(|e| e.name == t::pattern)) {
                self.pattern(p, &poly, m, v.fill_rule == FillRule::Evenodd, s);
            }
        }
        let fill = self.paint(&v.fill, s, v.fill_opacity);
        let (vw, vh) = self.vp;
        let diag = vw.hypot(vh) / std::f32::consts::SQRT_2;
        let w = v.stroke_width.resolve(diag);
        let stroke = if w > 0.0 {
            self.paint(&v.stroke, s, v.stroke_opacity).map(|paint| Stroke {
                paint,
                w,
                cap: v.linecap,
                join: v.linejoin,
                miter: v.miterlimit,
                dash: v.dasharray.iter().map(|d| d.resolve(diag)).collect(),
                off: v.dashoffset.resolve(diag),
            })
        } else {
            None
        };
        if fill.is_some() || stroke.is_some() {
            self.nodes.push(SNode::Draw(Draw { poly, m, fill, evenodd: v.fill_rule == FillRule::Evenodd, stroke }));
        }
    }

    fn text(&mut self, n: NodeId, e: &Element, s: &Rc<Style>, m: Mat, root: bool) {
        let doc = self.st.m.doc;
        let (vw, vh) = self.vp;
        let anchored = root || e.attr(t::x).is_some();
        if let Some(x) = self.len(e, "x", vw, s) {
            self.pen.0 = x;
        }
        if let Some(y) = self.len(e, "y", vh, s) {
            self.pen.1 = y;
        }
        self.pen.0 += self.len(e, "dx", vw, s).unwrap_or(0.0);
        self.pen.1 += self.len(e, "dy", vh, s).unwrap_or(0.0);
        let f = self.fonts.id(&s.font);
        let mt = self.fonts.metrics(&s.font);
        let norm = |t: &str| {
            let mut o = String::new();
            for w in t.split_ascii_whitespace() {
                if !o.is_empty() {
                    o.push(' ');
                }
                o.push_str(w);
            }
            if t.starts_with(|c: char| c.is_ascii_whitespace()) && !o.is_empty() {
                o.insert(0, ' ');
            }
            if t.ends_with(|c: char| c.is_ascii_whitespace()) && !o.is_empty() {
                o.push(' ');
            }
            o
        };
        if anchored && s.svg.text_anchor != TextAnchor::Start {
            let all = norm(&doc.text_content(n));
            let w = self.fonts.shape(f, all.trim(), false).width;
            self.pen.0 -= if s.svg.text_anchor == TextAnchor::Middle { w / 2.0 } else { w };
        }
        let shift = match e.attr(t::dominant_baseline) {
            Some("middle" | "central") => mt.x_height / 2.0,
            Some("hanging" | "text-before-edge") => mt.ascent * 0.8,
            _ => 0.0,
        };
        let mut lead = root;
        for c in doc.children(n) {
            match &doc.node(c).data {
                NodeData::Text(tx) => {
                    let mut tx = norm(tx);
                    if lead {
                        tx = tx.trim_start().to_owned();
                    }
                    if tx.is_empty() {
                        continue;
                    }
                    lead = false;
                    let sh = self.fonts.shape(f, &tx, false);
                    let mut poly = Poly { tol: m.det().abs().sqrt().max(1.0) * 2.0, ..Default::default() };
                    let size = self.fonts.size(f);
                    for g in sh.glyphs.iter() {
                        let (gx, gy) = (self.pen.0 + g.x, self.pen.1 - g.y + shift);
                        for o in self.fonts.outline(g.face, g.id, if g.small { size * 0.7 } else { size }) {
                            match o {
                                OutlineCmd::Move(a, b) => poly.mv(gx + a, gy - b),
                                OutlineCmd::Line(a, b) => poly.ln(gx + a, gy - b),
                                OutlineCmd::Quad(a, b, c, d) => {
                                    let p = poly.subs.last().and_then(|s| s.0.last()).copied().unwrap_or((gx, gy));
                                    let (qx, qy, ex, ey) = (gx + a, gy - b, gx + c, gy - d);
                                    let k = 2.0 / 3.0;
                                    poly.cu(p.0 + (qx - p.0) * k, p.1 + (qy - p.1) * k, ex + (qx - ex) * k, ey + (qy - ey) * k, ex, ey);
                                }
                                OutlineCmd::Cubic(a, b, c, d, e, f) => poly.cu(gx + a, gy - b, gx + c, gy - d, gx + e, gy - f),
                                OutlineCmd::Close => poly.cl(),
                            }
                        }
                        self.pen.0 += g.advance + if g.first { s.font.letter_spacing } else { 0.0 };
                    }
                    self.shape(poly, m, s);
                }
                NodeData::Element(ce) if ce.ns == Ns::Svg && matches!(ce.name, t::tspan | t::a) => {
                    let cs = self.st.style_element(c, s);
                    if cs.bx.display != Display::None {
                        self.text(c, ce, &cs, m, false);
                        lead = false;
                    }
                }
                _ => {}
            }
        }
    }
}

impl Scene {
    /// Maps user space to a `w` x `h` box.
    pub fn fit(&self, w: f32, h: f32) -> Mat {
        match &self.view {
            Some(v) => view_mat(v, w, h, self.stretch, self.slice, self.align),
            None => Mat::ID,
        }
    }

    pub fn paint(&self, list: &mut List, out: &mut Vec<Item>, clip: u32, m: &Mat, env: &dyn PaintEnv) {
        let mut clips = vec![clip];
        let mut push = |clip: u32, op: Op| out.push(Item { clip, op });
        for n in &self.nodes {
            let clip = *clips.last().unwrap();
            let cr = list.clips[clip as usize].r;
            match n {
                SNode::Push(o, b) => push(clip, Op::Push { bounds: cr, opacity: *o, op: LayerOp::Blend(*b) }),
                SNode::Pop => push(clip, Op::Pop),
                SNode::Clip(v) => {
                    // The union of the clip's shapes; a single even-odd shape is exact.
                    let shape = if let [(p, pm, eo)] = &v[..] {
                        p.fill(m.mul(pm), *eo)
                    } else {
                        let mut segs = vec![];
                        let mut bounds = IRect::default();
                        for (p, pm, _) in v {
                            let q = p.fill(m.mul(pm), false);
                            bounds = bounds.union(&q.bounds);
                            segs.extend(q.segs);
                        }
                        Path { segs, evenodd: false, bounds }
                    };
                    clips.push(list.clip_shape(clip, Shape::Path(Arc::new(shape))));
                }
                SNode::Unclip => {
                    clips.pop();
                }
                SNode::Image { url, r, m: im, stretch } => {
                    let mm = m.mul(im);
                    let mut r = *r;
                    let crate::layout::ImageState::Ready(w, h, ratio) = env.image_size(url) else { continue };
                    let ratio = ratio.or(match (w, h) {
                        (Some(w), Some(h)) if h > 0.0 => Some(w / h),
                        _ => None,
                    });
                    if r.w <= 0.0 {
                        r.w = w.unwrap_or(300.0);
                    }
                    if r.h <= 0.0 {
                        r.h = h.unwrap_or(150.0);
                    }
                    if let (Some(q), false) = (ratio, *stretch) {
                        let (nw, nh) = if r.w / q <= r.h { (r.w, r.w / q) } else { (r.h * q, r.h) };
                        r = Rect::new(r.x + (r.w - nw) / 2.0, r.y + (r.h - nh) / 2.0, nw, nh);
                    }
                    let k = mm.det().abs().sqrt();
                    let (iw, ih) = ((r.w * k).ceil().clamp(1.0, 4000.0), (r.h * k).ceil().clamp(1.0, 4000.0));
                    let Some(img) = env.bitmap(url, iw as u32, ih as u32, false) else { continue };
                    let b = mm.bounds(&r);
                    env.shown(url, IRect::new(b.x.floor() as i32, b.y.floor() as i32, b.right().ceil() as i32, b.bottom().ceil() as i32));
                    let Some(inv) = mm.mul(&Mat::translate(r.x, r.y)).mul(&Mat::scale(r.w / iw, r.h / ih)).invert() else { continue };
                    let mut pb = PathBuilder::new(mm);
                    pb.poly(&[(r.x, r.y), (r.right(), r.y), (r.right(), r.bottom()), (r.x, r.bottom())]);
                    push(clip, Op::Sample { img, inv: Box::new(inv), shape: Shape::Path(Arc::new(pb.build(false))), nearest: false });
                }
                SNode::Draw(d) => {
                    let mm = m.mul(&d.m);
                    let brush = |p: &SPaint| -> Option<Brush> {
                        match p {
                            SPaint::Solid(c) => Some(Brush::Solid(*c)),
                            SPaint::Grad(g, op) => {
                                let mut gm = Mat::ID;
                                if g.bbox {
                                    let b = d.poly.bounds()?;
                                    if b.w <= 0.0 || b.h <= 0.0 {
                                        return None;
                                    }
                                    gm = Mat { a: b.w, d: b.h, e: b.x, f: b.y, b: 0.0, c: 0.0 };
                                }
                                let inv = mm.mul(&gm).mul(&g.m).invert()?;
                                let (kind, to) = if g.radial {
                                    let r = g.v[2].max(1e-6);
                                    (GKind::Radial, Mat { a: 1.0 / r, d: 1.0 / r, e: -g.v[0] / r, f: -g.v[1] / r, b: 0.0, c: 0.0 })
                                } else {
                                    let (dx, dy) = (g.v[2] - g.v[0], g.v[3] - g.v[1]);
                                    let l = (dx * dx + dy * dy).max(1e-12);
                                    (GKind::Linear, Mat { a: dx / l, c: dy / l, e: -(g.v[0] * dx + g.v[1] * dy) / l, b: 0.0, d: 0.0, f: 0.0 })
                                };
                                let stops: Vec<(f32, Option<[f32; 4]>)> = g
                                    .stops
                                    .iter()
                                    .map(|(p, c)| {
                                        let a = c.a as f32 / 255.0 * op;
                                        (*p, Some([c.r as f32 * a, c.g as f32 * a, c.b as f32 * a, c.a as f32 * op]))
                                    })
                                    .collect();
                                Some(make_gradient(kind, to.mul(&inv), &stops, g.repeat, None))
                            }
                        }
                    };
                    if let Some(b) = d.fill.as_ref().and_then(brush) {
                        let p = d.poly.fill(mm, d.evenodd);
                        if !p.bounds.intersect(&cr).is_empty() {
                            push(clip, Op::Fill(Shape::Path(Arc::new(p)), b));
                        }
                    }
                    if let Some(s) = &d.stroke {
                        if let Some(b) = brush(&s.paint) {
                            let p = if s.dash.is_empty() {
                                d.poly.stroke(s.w, s.cap, s.join, s.miter, mm)
                            } else {
                                let mut q = d.poly.clone();
                                q.dash(&s.dash, s.off);
                                q.stroke(s.w, s.cap, s.join, s.miter, mm)
                            };
                            if !p.bounds.intersect(&cr).is_empty() {
                                push(clip, Op::Fill(Shape::Path(Arc::new(p)), b));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// An SVG document used as an image.
/// `port`: size of the area drawn into, when it is known.
pub fn load(data: &str, fonts: &FontCx, port: Option<(f32, f32)>) -> Option<(Scene, (Option<f32>, Option<f32>, Option<f32>))> {
    let doc = crate::html::xml::parse(data, Ns::Svg);
    let root = doc.descendants(NodeId::DOC).find(|&n| doc.elem(n).is_some_and(|e| e.ns == Ns::Svg && e.name == t::svg))?;
    let sheets: Vec<_> = doc
        .descendants(root)
        .filter(|&n| doc.elem(n).is_some_and(|e| e.name == t::style))
        .map(|n| Rc::new(crate::css::sheet::parse_sheet(&doc.text_content(n), None)))
        .collect();
    let env = crate::css::media::MediaEnv { width: 300.0, height: 150.0, dppx: 1.0, dark: false };
    let st = crate::style::Stylist::new(&sheets, env, false, false, &|_| None);
    let mut styler = Styler::new(&st, &doc, Default::default(), fonts, None);
    let init = Rc::new(initial());
    let s = styler.style_element(root, &init);
    let size = natural_size(doc.elem(root).unwrap());
    let _ = Color::Current;
    Some((build(&mut styler, root, &s, port), size))
}
