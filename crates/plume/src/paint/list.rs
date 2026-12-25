//! Display list data: plain, `Send`, in device pixels.
use super::{Mat, Rect};
use crate::css::color::Rgba;
use crate::css::props::Blend;
use crate::dom::NodeId;
use crate::text::GlyphImage;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct IRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}
impl IRect {
    pub fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> IRect {
        IRect { x0, y0, x1, y1 }
    }
    pub fn is_empty(&self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }
    pub fn intersect(&self, o: &IRect) -> IRect {
        IRect { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) }
    }
    pub fn union(&self, o: &IRect) -> IRect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        IRect { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
    pub fn w(&self) -> i32 {
        self.x1 - self.x0
    }
    pub fn h(&self) -> i32 {
        self.y1 - self.y0
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
    pub fn rect(&self) -> Rect {
        Rect::new(self.x0 as f32, self.y0 as f32, self.w() as f32, self.h() as f32)
    }
}
fn r(v: f32) -> i32 {
    (v + 0.5).floor() as i32
}
/// Round a rectangle's edges to device pixels.
pub fn snap(q: &Rect) -> IRect {
    IRect { x0: r(q.x), y0: r(q.y), x1: r(q.right()), y1: r(q.bottom()) }
}
/// The smallest pixel rectangle covering `q`.
pub fn cover(q: &Rect) -> IRect {
    IRect { x0: q.x.floor() as i32, y0: q.y.floor() as i32, x1: q.right().ceil() as i32, y1: q.bottom().ceil() as i32 }
}

/// Rounded rectangle; radii are (x, y) for top-left, top-right, bottom-right, bottom-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RRect {
    pub r: Rect,
    pub rad: [(f32, f32); 4],
}
impl RRect {
    pub fn is_rect(&self) -> bool {
        self.rad.iter().all(|r| r.0 <= 0.0 || r.1 <= 0.0)
    }
    /// Shrink by edge widths (top, right, bottom, left), reducing the radii accordingly.
    pub fn inset(&self, e: &[f32; 4]) -> RRect {
        let q = |r: (f32, f32), x: f32, y: f32| if r.0 <= x || r.1 <= y { (0.0, 0.0) } else { (r.0 - x, r.1 - y) };
        RRect {
            r: self.r.inset(e),
            rad: [q(self.rad[0], e[3], e[0]), q(self.rad[1], e[1], e[0]), q(self.rad[2], e[1], e[2]), q(self.rad[3], e[3], e[2])],
        }
    }
    pub fn outset(&self, d: f32) -> RRect {
        let q = |r: (f32, f32)| {
            if r.0 <= 0.0 || r.1 <= 0.0 {
                return (0.0, 0.0);
            }
            // css-backgrounds: small radii grow less than the spread.
            let f = |r: f32| if r < d { r + d * (1.0 + (r / d - 1.0).powi(3)) } else { r + d };
            ((f(r.0)).max(0.0), (f(r.1)).max(0.0))
        };
        let r = self.r.inflate(d, d, d, d);
        RRect { r: Rect::new(r.x, r.y, r.w.max(0.0), r.h.max(0.0)), rad: self.rad.map(q) }
    }
}

/// Flattened path: line segments, any direction.
#[derive(Clone, Debug, Default)]
pub struct Path {
    pub segs: Vec<[f32; 4]>,
    pub evenodd: bool,
    pub bounds: IRect,
}

#[derive(Default)]
pub struct PathBuilder {
    segs: Vec<[f32; 4]>,
    start: (f32, f32),
    cur: (f32, f32),
    m: Option<Mat>,
}
impl PathBuilder {
    pub fn new(m: Mat) -> Self {
        PathBuilder { m: Some(m), ..Default::default() }
    }
    fn t(&self, x: f32, y: f32) -> (f32, f32) {
        self.m.map_or((x, y), |m| m.pt(x, y))
    }
    fn seg(&mut self, p: (f32, f32)) {
        if p != self.cur && p.0.is_finite() && p.1.is_finite() {
            self.segs.push([self.cur.0, self.cur.1, p.0, p.1]);
        }
        self.cur = p;
    }
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.start = self.t(x, y);
        self.cur = self.start;
    }
    pub fn line_to(&mut self, x: f32, y: f32) {
        let p = self.t(x, y);
        self.seg(p);
    }
    pub fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.cur, self.t(x1, y1), self.t(x, y));
        let d = (a.0 - 2.0 * b.0 + c.0).hypot(a.1 - 2.0 * b.1 + c.1);
        let n = ((d * 2.0).sqrt().ceil() as usize).clamp(1, 64);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.seg((u * u * a.0 + 2.0 * u * t * b.0 + t * t * c.0, u * u * a.1 + 2.0 * u * t * b.1 + t * t * c.1));
        }
    }
    pub fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c, d) = (self.cur, self.t(x1, y1), self.t(x2, y2), self.t(x, y));
        let e = (a.0 - 2.0 * b.0 + c.0).hypot(a.1 - 2.0 * b.1 + c.1).max((b.0 - 2.0 * c.0 + d.0).hypot(b.1 - 2.0 * c.1 + d.1));
        let n = ((e * 4.0).sqrt().ceil() as usize).clamp(1, 96);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let (k0, k1, k2, k3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.seg((k0 * a.0 + k1 * b.0 + k2 * c.0 + k3 * d.0, k0 * a.1 + k1 * b.1 + k2 * c.1 + k3 * d.1));
        }
    }
    /// Close the current subpath (also done implicitly for fills).
    pub fn close(&mut self) {
        let s = self.start;
        self.seg(s);
    }
    pub fn rrect(&mut self, q: &RRect) {
        let r = &q.r;
        let k = 0.552_284_8;
        let (l, t, rr, b) = (r.x, r.y, r.right(), r.bottom());
        let [a, c, d, e] = q.rad;
        self.move_to(l + a.0, t);
        self.line_to(rr - c.0, t);
        if c.0 > 0.0 {
            self.cubic_to(rr - c.0 + c.0 * k, t, rr, t + c.1 - c.1 * k, rr, t + c.1);
        }
        self.line_to(rr, b - d.1);
        if d.0 > 0.0 {
            self.cubic_to(rr, b - d.1 + d.1 * k, rr - d.0 + d.0 * k, b, rr - d.0, b);
        }
        self.line_to(l + e.0, b);
        if e.0 > 0.0 {
            self.cubic_to(l + e.0 - e.0 * k, b, l, b - e.1 + e.1 * k, l, b - e.1);
        }
        self.line_to(l, t + a.1);
        if a.0 > 0.0 {
            self.cubic_to(l, t + a.1 - a.1 * k, l + a.0 - a.0 * k, t, l + a.0, t);
        }
        self.close();
    }
    pub fn poly(&mut self, p: &[(f32, f32)]) {
        for (i, q) in p.iter().enumerate() {
            if i == 0 {
                self.move_to(q.0, q.1);
            } else {
                self.line_to(q.0, q.1);
            }
        }
        self.close();
    }
    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32) {
        self.rrect(&RRect { r: Rect::new(cx - rx, cy - ry, rx * 2.0, ry * 2.0), rad: [(rx, ry); 4] });
    }
    pub fn build(mut self, evenodd: bool) -> Path {
        self.close();
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for s in &self.segs {
            x0 = x0.min(s[0]).min(s[2]);
            x1 = x1.max(s[0]).max(s[2]);
            y0 = y0.min(s[1]).min(s[3]);
            y1 = y1.max(s[1]).max(s[3]);
        }
        let bounds = if self.segs.is_empty() {
            IRect::default()
        } else {
            let c = |v: f32| v.clamp(-1e8, 1e8);
            IRect { x0: c(x0).floor() as i32, y0: c(y0).floor() as i32, x1: c(x1).ceil() as i32, y1: c(y1).ceil() as i32 }
        };
        self.segs.retain(|s| s[1] != s[3]);
        Path { segs: self.segs, evenodd, bounds }
    }
}

/// Premultiplied ARGB pixels.
#[derive(Clone, Debug)]
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    pub px: Box<[u32]>,
    pub opaque: bool,
}

#[derive(Clone, Debug)]
pub enum Shape {
    Rect(IRect),
    RRect(RRect),
    Path(Arc<Path>),
}
impl Shape {
    pub fn bounds(&self) -> IRect {
        match self {
            Shape::Rect(r) => *r,
            Shape::RRect(r) => cover(&r.r),
            Shape::Path(p) => p.bounds,
        }
    }
}

#[derive(Clone, Debug)]
pub enum GKind {
    /// Parameter is x of gradient space.
    Linear,
    Radial,
    /// Parameter from the angle; clockwise from up.
    Conic,
}
#[derive(Clone, Debug)]
pub struct Grad {
    pub kind: GKind,
    /// Device pixel -> gradient space.
    pub inv: Mat,
    /// Colours over 0..1, premultiplied.
    pub lut: Box<[u32]>,
    pub repeat: bool,
    /// LUT covers `t0..t1` of the gradient parameter.
    pub t0: f32,
    pub t1: f32,
    /// Repeating tile in device space: origin, step and tile size.
    pub tile: Option<[f32; 6]>,
}
#[derive(Clone, Debug)]
pub enum Brush {
    Solid(Rgba),
    Grad(Arc<Grad>),
}

#[derive(Clone)]
pub struct GlyphDraw {
    pub img: Arc<GlyphImage>,
    pub x: i32,
    pub y: i32,
}

/// Blurred rounded-rectangle coverage, stretched like a nine-patch.
#[derive(Debug)]
pub struct ShadowOp {
    pub w: u32,
    pub h: u32,
    pub mask: Arc<[u8]>,
    pub dst: IRect,
    /// Position of the stretched column and row in the mask.
    pub mx: u32,
    pub my: u32,
    pub color: Rgba,
    /// Inner shadow: use the complement.
    pub invert: bool,
    /// Not painted inside this shape.
    pub hole: Option<RRect>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayerOp {
    Blend(Blend),
    /// Keep the destination where the layer is opaque.
    DstIn,
    /// Keep the layer where the destination is empty.
    SrcOut,
    Xor,
    SrcIn,
    SrcAtop,
    DstOut,
    DstOver,
    Copy,
}

pub enum Op {
    Fill(Shape, Brush),
    Glyphs { a: u32, b: u32, c: Rgba },
    /// Unscaled copies of a bitmap, repeated with the given step inside `area`.
    Tile { img: Arc<Bitmap>, area: IRect, ox: i32, oy: i32, sx: i32, sy: i32 },
    /// A bitmap through an inverse transform, filling `shape`.
    Sample { img: Arc<Bitmap>, inv: Box<Mat>, shape: Shape, nearest: bool },
    Shadow(Box<ShadowOp>),
    Push { bounds: IRect, opacity: f32, op: LayerOp },
    Pop,
    /// Only for hit testing.
    Hit { r: IRect, node: NodeId },
}
pub struct Item {
    pub clip: u32,
    pub op: Op,
}

pub struct Clip {
    pub parent: u32,
    pub r: IRect,
    pub shape: Option<Shape>,
}

/// Clip 0 is the whole target.
pub struct List {
    pub items: Vec<Item>,
    pub clips: Vec<Clip>,
    pub glyphs: Vec<GlyphDraw>,
}
impl List {
    pub fn new(r: IRect) -> List {
        List { items: vec![], clips: vec![Clip { parent: 0, r, shape: None }], glyphs: vec![] }
    }
    pub fn clip_rect(&mut self, parent: u32, r: IRect) -> u32 {
        let p = self.clips[parent as usize].r;
        let q = p.intersect(&r);
        if q == p {
            return parent;
        }
        self.clips.push(Clip { parent, r: q, shape: None });
        (self.clips.len() - 1) as u32
    }
    pub fn clip_shape(&mut self, parent: u32, s: Shape) -> u32 {
        match s {
            Shape::Rect(r) => self.clip_rect(parent, r),
            Shape::RRect(r) if r.is_rect() => self.clip_rect(parent, snap(&r.r)),
            s => {
                let r = self.clips[parent as usize].r.intersect(&s.bounds());
                self.clips.push(Clip { parent, r, shape: Some(s) });
                (self.clips.len() - 1) as u32
            }
        }
    }
    /// The topmost node at a device pixel.
    pub fn hit(&self, x: i32, y: i32) -> Option<NodeId> {
        self.items.iter().rev().find_map(|i| match i.op {
            Op::Hit { r, node } if r.contains(x, y) && self.clips[i.clip as usize].r.contains(x, y) => Some(node),
            _ => None,
        })
    }
}
