//! Display list construction: one walk over the visible boxes, following the painting order of
//! CSS 2.1 Appendix E.
use super::list::*;
use super::raster::{blur_bitmap, map_colors, premul, shadow_mask, to_bitmap};
use super::{box_transform, Mat, Rect};
use crate::atom::FxMap;
use crate::css::color::{Color, Rgba};
use crate::css::props::*;
use crate::css::values::Lp;
use crate::dom::NodeId;
use crate::layout::abs::{contains_abs, contains_fixed, has_transform};
use crate::layout::inline::{Ifc, FK};
use crate::layout::*;
use crate::text::{FontCx, FontId, OutlineCmd, Shaped};
use std::rc::Rc;
use std::sync::Arc;

/// Supplies decoded images.
pub trait PaintEnv: LayoutEnv {
    /// The image scaled to `w` x `h` device pixels.
    fn bitmap(&self, url: &str, w: u32, h: u32, nearest: bool) -> Option<Arc<Bitmap>>;
    /// The image has been drawn here (device pixels).
    fn shown(&self, _url: &str, _r: IRect) {}
    /// What was drawn inside `r` reaches further by this much.
    fn spread(&self, _r: &IRect, _by: i32) {}
    fn canvas(&self, _: NodeId) -> Option<Arc<Bitmap>> {
        None
    }
    /// The document in an `<iframe>`, already painted.
    fn frame(&self, _: NodeId) -> Option<Arc<Bitmap>> {
        None
    }
    /// The picture of a video, and its controls.
    fn video(&self, _: NodeId) -> (Option<Arc<Bitmap>>, Option<Arc<Bitmap>>) {
        (None, None)
    }
}

#[derive(Default)]
struct Buckets {
    bg: Vec<Item>,
    fl: Vec<Item>,
    inl: Vec<Item>,
    out: Vec<Item>,
}
impl Buckets {
    fn join(mut self) -> Vec<Item> {
        self.bg.append(&mut self.fl);
        self.bg.append(&mut self.inl);
        self.bg.append(&mut self.out);
        self.bg
    }
}
struct Entry {
    z: i32,
    items: Vec<Item>,
}

/// A text decoration propagated from an ancestor block container.
#[derive(Clone)]
struct Deco {
    line: u8,
    style: DecoStyle,
    color: Rgba,
    thick: f32,
    /// Offset of the underline from the baseline.
    under: f32,
    ascent: f32,
    strike: f32,
}

#[derive(Clone, Copy)]
struct Port {
    /// Scrollport in unscrolled document coordinates and its scroll offset.
    r: Rect,
    s: (f32, f32),
}

#[derive(Clone)]
struct Ctx {
    /// Unscrolled document position of the parent's border box.
    x: f32,
    y: f32,
    s: (f32, f32),
    s_abs: (f32, f32),
    s_fix: (f32, f32),
    clip: u32,
    clip_abs: u32,
    clip_fix: u32,
    port: Port,
    deco: Rc<Vec<Deco>>,
    /// Parent is a flex or grid container.
    item: bool,
}

pub struct Options<'a> {
    pub scroll: (f32, f32),
    pub scrolls: &'a FxMap<NodeId, (f32, f32)>,
    pub scale: f32,
    /// Focused text control and caret byte offset, when the caret is shown.
    pub caret: Option<(NodeId, usize)>,
    /// Background of the canvas where the page paints none.
    pub base: Rgba,
    pub hits: bool,
}

pub struct Painter<'a> {
    l: &'a Layout,
    fonts: &'a FontCx,
    env: &'a dyn PaintEnv,
    opt: &'a Options<'a>,
    pub list: List,
    m: Mat,
    bg_from: BoxId,
}

/// Build the display list for `view` (device pixels) of the page.
pub fn paint(l: &Layout, fonts: &FontCx, env: &dyn PaintEnv, opt: &Options, view: IRect) -> List {
    let mut p = Painter { l, fonts, env, opt, list: List::new(view), m: Mat::scale(opt.scale, opt.scale), bg_from: NO_BOX };
    let mut items = vec![Item { clip: 0, op: Op::Fill(Shape::Rect(view), Brush::Solid(opt.base)) }];
    if !l.boxes.is_empty() {
        p.canvas_background(&mut items);
        let port = Port { r: Rect::new(0.0, 0.0, l.vw, l.vh), s: opt.scroll };
        let cx = Ctx { x: 0.0, y: 0.0, s: opt.scroll, s_abs: opt.scroll, s_fix: (0.0, 0.0), clip: 0, clip_abs: 0, clip_fix: 0, port, deco: Rc::new(vec![]), item: false };
        let mut v = p.stacking(l.root, &cx);
        items.append(&mut v);
    }
    p.list.items = items;
    p.list
}

fn visible_bg(s: &Style) -> bool {
    s.bg.color.get(s.text.color).a > 0 || s.bg.image.iter().any(|i| *i != Image::None)
}
fn is_stacking(s: &Style, item: bool) -> bool {
    let f = &s.fx;
    let pos = s.bx.position;
    (pos != Position::Static || item) && s.bx.z.is_some()
        || matches!(pos, Position::Fixed | Position::Sticky)
        || f.opacity < 1.0
        || has_transform(s)
        || !f.filter.is_empty()
        || !f.backdrop.is_empty()
        || f.clip_path != ClipPath::None
        || f.mask.image.iter().any(|m| *m != Image::None)
        || f.blend != Blend::Normal
        || f.isolation == Isolation::Isolate
        || f.will_change_sc
        || f.perspective
        || s.bx.contain.paint
        || s.bx.contain.layout
}

impl Painter<'_> {
    fn push(&self, out: &mut Vec<Item>, clip: u32, op: Op) {
        out.push(Item { clip, op });
    }

    // ---- shapes in page coordinates ----

    fn uniform(&self) -> Option<f32> {
        (self.m.b == 0.0 && self.m.c == 0.0 && self.m.a == self.m.d && self.m.a > 0.0).then_some(self.m.a)
    }
    fn rect_shape(&self, r: &Rect) -> Shape {
        if self.m.is_rectilinear() {
            Shape::Rect(snap(&self.m.bounds(r)))
        } else {
            self.poly(&[(r.x, r.y), (r.right(), r.y), (r.right(), r.bottom()), (r.x, r.bottom())])
        }
    }
    fn poly(&self, p: &[(f32, f32)]) -> Shape {
        let mut b = PathBuilder::new(self.m);
        b.poly(p);
        Shape::Path(Arc::new(b.build(false)))
    }
    /// Rounded rectangle, with its edges on device pixels when possible.
    fn rrect_shape(&self, q: &RRect) -> Shape {
        if q.is_rect() {
            return self.rect_shape(&q.r);
        }
        match self.uniform() {
            Some(s) => {
                let r = snap(&self.m.bounds(&q.r)).rect();
                Shape::RRect(RRect { r, rad: q.rad.map(|r| (r.0 * s, r.1 * s)) })
            }
            None => {
                let mut b = PathBuilder::new(self.m);
                b.rrect(q);
                Shape::Path(Arc::new(b.build(false)))
            }
        }
    }
    fn fill(&self, out: &mut Vec<Item>, clip: u32, s: Shape, c: Rgba) {
        if c.a > 0 {
            self.push(out, clip, Op::Fill(s, Brush::Solid(c)));
        }
    }
    /// Snap a page-space rectangle to device pixels but keep page coordinates.
    fn snapped(&self, r: &Rect) -> Rect {
        match self.uniform() {
            Some(s) => {
                let d = snap(&self.m.bounds(r));
                let inv = |v: i32, e: f32| (v as f32 - e) / s;
                Rect::new(inv(d.x0, self.m.e), inv(d.y0, self.m.f), d.w() as f32 / s, d.h() as f32 / s)
            }
            None => *r,
        }
    }

    // ---- tree walk ----

    fn culled(&self, r: &Rect, clip: u32) -> bool {
        let d = cover(&self.m.bounds(r));
        let c = self.list.clips[clip as usize].r;
        c.is_empty() || d.x0 > c.x1 || d.x1 < c.x0 || d.y0 > c.y1 || d.y1 < c.y0
    }

    fn child(&mut self, b: BoxId, cx: &Ctx, bk: &mut Buckets, pos: &mut Vec<Entry>) {
        let l = self.l;
        let bx = l.b(b);
        if matches!(bx.kind, Kind::Column | Kind::ColumnGroup) {
            return;
        }
        let s = &bx.style;
        let abs = bx.is_abs();
        let tmp;
        let cx = if abs {
            let fixed = s.bx.position == Position::Fixed;
            tmp = Ctx {
                clip: if fixed { cx.clip_fix } else { cx.clip_abs },
                s: if fixed { cx.s_fix } else { cx.s_abs },
                deco: Rc::new(vec![]),
                ..cx.clone()
            };
            &tmp
        } else {
            cx
        };
        let sc = is_stacking(s, cx.item) || bx.flags.over;
        if !sc || s.fx.filter.is_empty() && !has_transform(s) && s.bx.position != Position::Sticky {
            let o = bx.ov.offset(cx.x + bx.x - cx.s.0, cx.y + bx.y - cx.s.1);
            if self.culled(&o, cx.clip) {
                return;
            }
        }
        if sc {
            let i = pos.len();
            pos.push(Entry { z: if bx.flags.over { i32::MAX } else { s.bx.z.unwrap_or(0) }, items: vec![] });
            pos[i].items = self.stacking(b, cx);
        } else if s.bx.position != Position::Static {
            let i = pos.len();
            pos.push(Entry { z: 0, items: vec![] });
            pos[i].items = self.pseudo(b, cx, pos);
        } else if bx.is_float() {
            let c2 = Ctx { deco: Rc::new(vec![]), ..cx.clone() };
            let mut v = self.pseudo(b, &c2, pos);
            bk.fl.append(&mut v);
        } else if bx.flags.atomic {
            let c2 = Ctx { deco: Rc::new(vec![]), ..cx.clone() };
            let mut v = self.pseudo(b, &c2, pos);
            bk.inl.append(&mut v);
        } else {
            self.own(b, cx, bk);
            self.contents(b, cx, bk, pos);
        }
    }

    fn pseudo(&mut self, b: BoxId, cx: &Ctx, pos: &mut Vec<Entry>) -> Vec<Item> {
        let mut bk = Buckets::default();
        self.own(b, cx, &mut bk);
        self.contents(b, cx, &mut bk, pos);
        bk.join()
    }

    /// Paint `b` as a stacking context, with its group effects.
    fn stacking(&mut self, b: BoxId, cx: &Ctx) -> Vec<Item> {
        let l = self.l;
        let bx = l.b(b);
        let s = bx.style.clone();
        let save = self.m;
        let mut cx = cx.clone();
        if s.bx.position == Position::Sticky {
            let (dx, dy) = self.sticky(b, &cx);
            cx.x += dx;
            cx.y += dy;
        }
        let r = Rect::new(cx.x + bx.x - cx.s.0, cx.y + bx.y - cx.s.1, bx.w, bx.h);
        if has_transform(&s) {
            let t = box_transform(&s, &r);
            self.m = self.m.mul(&t);
            if self.m.det().abs() < 1e-9 {
                self.m = save;
                return vec![];
            }
        }
        let outer_clip = cx.clip;
        if let Some(c) = self.clip_path(&s, bx, &r) {
            cx.clip = self.list.clip_shape(cx.clip, c);
        }
        let filters = !s.fx.filter.is_empty();
        if filters {
            // Rendered off-screen: content outside the clip can blur into view.
            self.list.clips.push(Clip { parent: 0, r: IRect::new(-20000, -20000, 40000, 40000), shape: None });
            let i = (self.list.clips.len() - 1) as u32;
            self.list.clips[i as usize].parent = i;
            let v = self.list.clips[outer_clip as usize].r;
            let g = 200;
            self.list.clips[i as usize].r = IRect::new(v.x0 - g, v.y0 - g, v.x1 + g, v.y1 + g);
            cx.clip = i;
        }
        if has_transform(&s) || contains_fixed(&s) {
            cx.clip_abs = cx.clip;
            cx.clip_fix = cx.clip;
        }
        let mut pos: Vec<Entry> = vec![];
        let mut own = Buckets::default();
        let mut bk = Buckets::default();
        self.own(b, &cx, &mut own);
        self.contents(b, &cx, &mut bk, &mut pos);
        pos.sort_by_key(|e| e.z);
        let split = pos.iter().position(|e| e.z >= 0).unwrap_or(pos.len());
        let rest = pos.split_off(split);
        let mut out = own.bg;
        for mut e in pos {
            out.append(&mut e.items);
        }
        bk.inl.splice(0..0, own.inl);
        bk.out.append(&mut own.out);
        let outl = std::mem::take(&mut bk.out);
        out.append(&mut bk.join());
        for mut e in rest {
            out.append(&mut e.items);
        }
        out.extend(outl);
        // Masks.
        if s.fx.mask.image.iter().any(|m| *m != Image::None) {
            let mut mask = vec![];
            let all = self.list.clips[cx.clip as usize].r;
            let g = &s.fx.mask;
            let n = g.image.len();
            for i in (0..n).rev() {
                let op = match s.fx.mask_op[i % s.fx.mask_op.len()] {
                    _ if i == n - 1 => LayerOp::Blend(Blend::Normal),
                    MaskOp::Add => LayerOp::Blend(Blend::Normal),
                    MaskOp::Subtract => LayerOp::SrcOut,
                    MaskOp::Intersect => LayerOp::DstIn,
                    MaskOp::Exclude => LayerOp::Xor,
                };
                let group = op != LayerOp::Blend(Blend::Normal);
                if group {
                    self.push(&mut mask, cx.clip, Op::Push { bounds: all, opacity: 1.0, op });
                }
                self.bg_layer(&mut mask, cx.clip, g, i, &s, &r, &bx.border, &bx.pad, None);
                if group {
                    self.push(&mut mask, cx.clip, Op::Pop);
                }
            }
            let mut v = vec![Item { clip: cx.clip, op: Op::Push { bounds: all, opacity: 1.0, op: LayerOp::Blend(Blend::Normal) } }];
            v.append(&mut out);
            v.push(Item { clip: cx.clip, op: Op::Push { bounds: all, opacity: 1.0, op: LayerOp::DstIn } });
            v.append(&mut mask);
            v.push(Item { clip: cx.clip, op: Op::Pop });
            v.push(Item { clip: cx.clip, op: Op::Pop });
            out = v;
        }
        let mut opacity = s.fx.opacity;
        let ov = cover(&self.m.bounds(&bx.ov.offset(r.x, r.y))).intersect(&IRect::new(-30000, -30000, 60000, 60000));
        if filters {
            for f in s.fx.filter.iter() {
                if let Filter::Opacity(o) = f {
                    opacity *= o;
                }
            }
            out = self.filtered(out, ov, &s, outer_clip, cx.clip);
        }
        if opacity <= 0.0 {
            out.retain(|i| matches!(i.op, Op::Hit { .. }));
        } else if opacity < 1.0 || s.fx.blend != Blend::Normal || s.fx.isolation == Isolation::Isolate {
            let bounds = ov.union(&IRect::default());
            let mut v = Vec::with_capacity(out.len() + 2);
            v.push(Item { clip: outer_clip, op: Op::Push { bounds, opacity, op: LayerOp::Blend(s.fx.blend) } });
            v.append(&mut out);
            v.push(Item { clip: outer_clip, op: Op::Pop });
            out = v;
        }
        self.m = save;
        out
    }

    /// Rasterize a group and run it through the filter chain.
    fn filtered(&mut self, items: Vec<Item>, ov: IRect, s: &Style, clip: u32, inner: u32) -> Vec<Item> {
        let k = self.m.det().abs().sqrt();
        let mut grow = 0.0f32;
        for f in s.fx.filter.iter() {
            match f {
                Filter::Blur(r) => grow += r * 3.0 * k + 1.0,
                Filter::DropShadow(x, y, r, _) => grow += (x.abs().max(y.abs()) + r * 3.0) * k + 1.0,
                _ => {}
            }
        }
        let g = grow.ceil() as i32;
        let r = IRect::new(ov.x0 - g, ov.y0 - g, ov.x1 + g, ov.y1 + g).intersect(&self.list.clips[inner as usize].r);
        if r.is_empty() {
            return vec![];
        }
        if g > 0 {
            self.env.spread(&ov, g);
        }
        let hits: Vec<Item> = items.iter().filter_map(|i| if let Op::Hit { r, node } = i.op { Some(Item { clip, op: Op::Hit { r, node } }) } else { None }).collect();
        if hits.len() == items.len() {
            return hits;
        }
        let list = std::mem::replace(&mut self.list.items, items);
        let mut b = to_bitmap(&self.list, r);
        self.list.items = list;
        for f in s.fx.filter.iter() {
            let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            match *f {
                Filter::Blur(v) => blur_bitmap(&mut b, v * k),
                Filter::Brightness(v) => map_colors(&mut b, |c, a| (c.map(|x| (x * v).min(1.0)), a)),
                Filter::Contrast(v) => map_colors(&mut b, |c, a| (c.map(|x| (x - 0.5) * v + 0.5), a)),
                Filter::Invert(v) => map_colors(&mut b, |c, a| (c.map(|x| x * (1.0 - v) + (1.0 - x) * v), a)),
                Filter::Opacity(_) => {}
                Filter::Grayscale(v) => map_colors(&mut b, |c, a| {
                    let l = lum(c);
                    (c.map(|x| x + (l - x) * v), a)
                }),
                Filter::Saturate(v) => map_colors(&mut b, |c, a| {
                    let l = 0.213 * c[0] + 0.715 * c[1] + 0.072 * c[2];
                    (c.map(|x| l + (x - l) * v), a)
                }),
                Filter::Sepia(v) => map_colors(&mut b, |c, a| {
                    let q = [0.393 * c[0] + 0.769 * c[1] + 0.189 * c[2], 0.349 * c[0] + 0.686 * c[1] + 0.168 * c[2], 0.272 * c[0] + 0.534 * c[1] + 0.131 * c[2]];
                    (std::array::from_fn(|i| c[i] + (q[i].min(1.0) - c[i]) * v), a)
                }),
                Filter::HueRotate(d) => {
                    let (sn, cs) = d.to_radians().sin_cos();
                    map_colors(&mut b, |c, a| {
                        let [r, g, bl] = c;
                        (
                            [
                                (0.213 + cs * 0.787 - sn * 0.213) * r + (0.715 - cs * 0.715 - sn * 0.715) * g + (0.072 - cs * 0.072 + sn * 0.928) * bl,
                                (0.213 - cs * 0.213 + sn * 0.143) * r + (0.715 + cs * 0.285 + sn * 0.140) * g + (0.072 - cs * 0.072 - sn * 0.283) * bl,
                                (0.213 - cs * 0.213 - sn * 0.787) * r + (0.715 - cs * 0.715 + sn * 0.715) * g + (0.072 + cs * 0.928 + sn * 0.072) * bl,
                            ],
                            a,
                        )
                    });
                }
                Filter::DropShadow(x, y, v, c) => {
                    let c = premul(c.get(s.text.color));
                    let mut sh = b.clone();
                    let (dx, dy) = ((x * k).round() as i32, (y * k).round() as i32);
                    for yy in 0..b.h as i32 {
                        for xx in 0..b.w as i32 {
                            let (sx, sy) = (xx - dx, yy - dy);
                            let a = if sx >= 0 && sy >= 0 && sx < b.w as i32 && sy < b.h as i32 { b.px[(sy * b.w as i32 + sx) as usize] >> 24 } else { 0 };
                            sh.px[(yy * b.w as i32 + xx) as usize] = super::raster::scale(c, a);
                        }
                    }
                    blur_bitmap(&mut sh, v * k);
                    for (d, s) in sh.px.iter_mut().zip(b.px.iter()) {
                        *d = super::raster::over(*d, *s);
                    }
                    b = sh;
                }
            }
        }
        let mut out = hits;
        out.push(Item { clip, op: Op::Tile { img: Arc::new(b), area: r, ox: r.x0, oy: r.y0, sx: r.w(), sy: r.h() } });
        out
    }

    fn sticky(&self, b: BoxId, cx: &Ctx) -> (f32, f32) {
        let bx = self.l.b(b);
        stick(bx, self.l.b(bx.parent), cx.port.r, (cx.x - cx.port.s.0, cx.y - cx.port.s.1))
    }

    fn clip_path(&self, s: &Style, bx: &LBox, r: &Rect) -> Option<Shape> {
        let c = &s.fx.clip_path;
        let m = bx.margin;
        let b = s.fx.clip_box;
        let r = &match b {
            ShapeBox::BorderBox => *r,
            ShapeBox::PaddingBox => r.inset(&bx.border),
            ShapeBox::ContentBox => r.inset(&bx.border).inset(&bx.pad),
            ShapeBox::MarginBox => r.inflate(m[0], m[1], m[2], m[3]),
        };
        let at = |p: &(Lp, Lp)| (r.x + lp(&p.0, r.w), r.y + lp(&p.1, r.h));
        Some(match c {
            ClipPath::None => return None,
            ClipPath::Url(_) => return None,
            // A bare box: its own, possibly rounded, edge.
            ClipPath::Inset(_, rad) if rad[0].0 == Lp::pct(-1.0) => {
                let o = r.inset(&match b {
                    ShapeBox::PaddingBox => bx.border.map(|v| -v),
                    ShapeBox::ContentBox => std::array::from_fn(|i| -bx.border[i] - bx.pad[i]),
                    ShapeBox::MarginBox => m,
                    _ => [0.0; 4],
                });
                let q = self.radii(s, &o);
                self.rrect_shape(&match b {
                    ShapeBox::PaddingBox => q.inset(&bx.border),
                    ShapeBox::ContentBox => q.inset(&bx.border).inset(&bx.pad),
                    ShapeBox::MarginBox => q.outset(m[0].max(0.0)),
                    _ => q,
                })
            }
            ClipPath::Inset(i, rad) => {
                let e = [lp(&i[0], r.h), lp(&i[1], r.w), lp(&i[2], r.h), lp(&i[3], r.w)];
                let q = r.inset(&e);
                self.rrect_shape(&fit_radii(q, std::array::from_fn(|k| (lp(&rad[k].0, r.w), lp(&rad[k].1, r.h)))))
            }
            ClipPath::Circle(rad, p) => {
                let (cx, cy) = at(p);
                let (l, t, rr, b) = (cx - r.x, cy - r.y, r.right() - cx, r.bottom() - cy);
                let v = match rad {
                    Some(RadSize::Len(a, _)) => lp(a, r.w.hypot(r.h) / std::f32::consts::SQRT_2),
                    Some(RadSize::FarthestSide) => l.abs().max(t.abs()).max(rr.abs()).max(b.abs()),
                    _ => l.abs().min(t.abs()).min(rr.abs()).min(b.abs()),
                };
                let mut pb = PathBuilder::new(self.m);
                pb.ellipse(cx, cy, v, v);
                Shape::Path(Arc::new(pb.build(false)))
            }
            ClipPath::Ellipse(rad, p) => {
                let (cx, cy) = at(p);
                let (l, t, rr, b) = ((cx - r.x).abs(), (cy - r.y).abs(), (r.right() - cx).abs(), (r.bottom() - cy).abs());
                let (a, z) = match rad {
                    Some(RadSize::Len(a, z)) => (lp(a, r.w), lp(z, r.h)),
                    Some(RadSize::FarthestSide) => (l.max(rr), t.max(b)),
                    _ => (l.min(rr), t.min(b)),
                };
                let mut pb = PathBuilder::new(self.m);
                pb.ellipse(cx, cy, a, z);
                Shape::Path(Arc::new(pb.build(false)))
            }
            ClipPath::Polygon(eo, pts) => {
                let v: Vec<(f32, f32)> = pts.iter().map(at).collect();
                let mut pb = PathBuilder::new(self.m);
                pb.poly(&v);
                Shape::Path(Arc::new(pb.build(*eo)))
            }
            ClipPath::Path(d) => {
                let mut pb = PathBuilder::new(self.m.mul(&Mat::translate(r.x, r.y)));
                crate::svg::path_data(d, &mut pb);
                Shape::Path(Arc::new(pb.build(false)))
            }
        })
    }

    /// Everything inside `b`.
    fn contents(&mut self, b: BoxId, cx: &Ctx, bk: &mut Buckets, pos: &mut Vec<Entry>) {
        let l = self.l;
        let bx = l.b(b);
        let s = &bx.style;
        let (x, y) = (cx.x + bx.x, cx.y + bx.y);
        let mut c = cx.clone();
        (c.x, c.y) = (x, y);
        c.item = matches!(bx.kind, Kind::Flex | Kind::Grid);
        let visible = s.text.visibility == Visibility::Visible;
        if let Kind::Replaced(rep) = &bx.kind {
            if visible {
                self.replaced(b, rep, cx, bk);
            }
            return;
        }
        if bx.kids.is_empty() && bx.ifc.is_none() && bx.marker == NO_BOX {
            if visible && matches!(bx.flags, Flags { text_control: true, .. }) {
                self.select_arrow(b, cx, bk);
            }
            return;
        }
        if s.fx.deco_line != 0 && s.fx.deco_line != 0xff {
            let mut v = (*c.deco).clone();
            v.push(self.deco_of(s));
            c.deco = Rc::new(v);
        }
        if bx.clips() && !bx.flags.root {
            let mut p = bx.padding_rect().offset(x - cx.s.0, y - cx.s.1);
            let o = s.bx.overflow;
            if bx.flags.text_control {
                p = bx.content_rect().offset(x - cx.s.0, y - cx.s.1);
            }
            let round = s.bo.radius.iter().any(|r| !r.0.is_zero());
            if o[0] == Overflow::Visible {
                (p.x, p.w) = (-1e6, 2e6);
            }
            if o[1] == Overflow::Visible {
                (p.y, p.h) = (-1e6, 2e6);
            }
            let shape = if round && !o.contains(&Overflow::Visible) {
                let q = self.radii(s, &bx.paint_rect().offset(x - cx.s.0, y - cx.s.1)).inset(&bx.border);
                self.rrect_shape(&q)
            } else {
                self.rect_shape(&p)
            };
            c.clip = self.list.clip_shape(cx.clip, shape);
            if bx.scrolls() {
                let off = if bx.node.is_some() { self.opt.scrolls.get(&bx.node).copied().unwrap_or((0.0, 0.0)) } else { (0.0, 0.0) };
                let pr = bx.padding_rect();
                let off = (off.0.min(bx.scroll.0 - pr.w).max(0.0), off.1.min(bx.scroll.1 - pr.h).max(0.0));
                c.s = (cx.s.0 + off.0, cx.s.1 + off.1);
                c.port = Port { r: pr.offset(x - cx.s.0, y - cx.s.1), s: c.s };
            }
        }
        if contains_abs(s) {
            c.clip_abs = c.clip;
            c.s_abs = c.s;
        }
        if contains_fixed(s) {
            c.clip_fix = c.clip;
            c.s_fix = c.s;
        }
        if bx.marker != NO_BOX {
            let mc = Ctx { clip: cx.clip, ..c.clone() };
            self.child(bx.marker, &mc, bk, pos);
        }
        if let Some(ifc) = &bx.ifc {
            self.ifc(b, ifc, &c, bk, pos);
        }
        // Large flat child lists: skip quickly to the visible part.
        for &k in &bx.kids {
            self.child(k, &c, bk, pos);
        }
        if let Some(t) = &bx.tbl {
            for e in &t.borders {
                let r = e.r.offset(x - cx.s.0, y - cx.s.1);
                self.edge_line(&mut bk.bg, cx.clip, &r, e.horizontal, e.style, e.color, false);
            }
        }
        if visible && bx.flags.text_control {
            self.select_arrow(b, cx, bk);
        }
        if visible && bx.scrolls() && !bx.flags.root && !bx.flags.text_control && matches!(s.bx.overflow[1], Overflow::Auto | Overflow::Scroll) {
            let pr = bx.padding_rect().offset(x - cx.s.0, y - cx.s.1);
            if bx.scroll.1 > pr.h + 1.0 && pr.h > 24.0 {
                let h = (pr.h * pr.h / bx.scroll.1).max(16.0);
                let t = (c.s.1 - cx.s.1) / (bx.scroll.1 - pr.h) * (pr.h - h);
                let q = RRect { r: Rect::new(pr.right() - 8.0, pr.y + t + 1.0, 6.0, h - 2.0), rad: [(3.0, 3.0); 4] };
                self.fill(&mut bk.out, cx.clip, self.rrect_shape(&q), Rgba { r: 0, g: 0, b: 0, a: 90 });
            }
        }
    }

    /// Background, borders, shadows and outline of a box.
    fn own(&mut self, b: BoxId, cx: &Ctx, bk: &mut Buckets) {
        let l = self.l;
        let bx = l.b(b);
        let s = bx.style.clone();
        let r = bx.paint_rect().offset(cx.x + bx.x - cx.s.0, cx.y + bx.y - cx.s.1);
        if s.text.visibility != Visibility::Visible {
            return;
        }
        let mut clip = cx.clip;
        if let (Some(c), true) = (&s.bx.clip, bx.is_abs()) {
            let q = Rect::new(r.x + c[3].unwrap_or(-1e6), r.y + c[0].unwrap_or(-1e6), 0.0, 0.0);
            let (x1, y1) = (c[1].map_or(1e6, |v| r.x + v), c[2].map_or(1e6, |v| r.y + v));
            let sh = self.rect_shape(&Rect::new(q.x, q.y, (x1 - q.x).max(0.0), (y1 - q.y).max(0.0)));
            clip = self.list.clip_shape(clip, sh);
        }
        if self.opt.hits && bx.node.is_some() && s.text.pointer_events != PointerEvents::None {
            self.push(&mut bk.bg, clip, Op::Hit { r: cover(&self.m.bounds(&bx.rect().offset(cx.x + bx.x - cx.s.0, cx.y + bx.y - cx.s.1))), node: bx.node });
        }
        if bx.kind == Kind::Cell && s.text.empty_cells == EmptyCells::Hide && s.text.collapse == BorderCollapse::Separate && bx.kids.is_empty() && bx.ifc.as_ref().is_none_or(|i| i.no_lines()) {
            return;
        }
        let border = if bx.flags.collapsed && bx.kind == Kind::Cell { [0.0; 4] } else { bx.border };
        if bx.flags.root || b == self.bg_from {
            // The canvas already has the background.
            self.shadows(&mut bk.bg, clip, &s, &r, &border, false);
        } else if visible_bg(&s) || !s.fx.shadow.is_empty() {
            self.shadows(&mut bk.bg, clip, &s, &r, &border, false);
            self.background(&mut bk.bg, clip, &s, &r, &border, &bx.pad, b);
        }
        self.shadows(&mut bk.bg, clip, &s, &r, &border, true);
        if let Some(t) = &bx.tbl {
            for (c, x, w) in &t.cols {
                let cs = l.b(*c).style.clone();
                if visible_bg(&cs) {
                    let q = Rect::new(r.x + x, r.y - t.cap_top + t.grid_y.0, *w, t.grid_y.1);
                    self.background(&mut bk.bg, clip, &cs, &q, &[0.0; 4], &[0.0; 4], *c);
                }
            }
        }
        if !bx.flags.collapsed {
            self.borders(&mut bk.bg, clip, &s, &r, &border, 3);
        }
        self.outline(&mut bk.out, clip, &s, &r);
    }

    fn outline(&mut self, out: &mut Vec<Item>, clip: u32, s: &Style, r: &Rect) {
        let o = &s.bo;
        let (style, w) = if o.outline_style.1 { (BorderStyle::Solid, o.outline_width.max(1.0)) } else { (o.outline_style.0, o.outline_width) };
        if style == BorderStyle::None || w <= 0.0 {
            return;
        }
        let c = o.outline_color.get(s.text.color);
        let base = self.radii(s, &self.snapped(r));
        let q = base.outset(o.outline_offset + w);
        self.ring(out, clip, &q, &[w; 4], &[style; 4], &[c; 4], 3);
    }

    fn radii(&self, s: &Style, r: &Rect) -> RRect {
        let q = &s.bo.radius;
        fit_radii(*r, std::array::from_fn(|i| (lp(&q[i].0, r.w).max(0.0), lp(&q[i].1, r.h).max(0.0))))
    }

    fn shadows(&mut self, out: &mut Vec<Item>, clip: u32, s: &Style, r: &Rect, border: &[f32; 4], inset: bool) {
        if s.fx.shadow.is_empty() {
            return;
        }
        let k = self.uniform().unwrap_or(1.0);
        let base = self.radii(s, &self.snapped(r));
        for sh in s.fx.shadow.iter().rev().filter(|s| s.inset == inset) {
            let c = sh.color.get(s.text.color);
            if c.a == 0 {
                continue;
            }
            let dev = |q: &RRect| RRect { r: self.m.bounds(&q.r), rad: q.rad.map(|r| (r.0 * k, r.1 * k)) };
            let off = |mut q: RRect| {
                q.r = q.r.offset(sh.x, sh.y);
                q
            };
            if !inset {
                let mut q = base;
                if sh.spread != 0.0 {
                    q = if sh.spread > 0.0 { q.outset(sh.spread) } else { q.inset(&[-sh.spread; 4]) };
                }
                if q.r.w <= 0.0 || q.r.h <= 0.0 {
                    continue;
                }
                let q = fit_radii(q.r, q.rad);
                let (dst, w, h, mx, my, mask) = shadow_mask(&dev(&off(q)), sh.blur / 2.0 * k);
                let op = ShadowOp { w, h, mask, dst, mx, my, color: c, invert: false, hole: Some(dev(&base)) };
                self.push(out, clip, Op::Shadow(Box::new(op)));
            } else {
                let pad = base.inset(border);
                let e = sh.spread;
                let q = if e >= 0.0 { pad.inset(&[e; 4]) } else { pad.outset(-e) };
                let (dst, w, h, mx, my, mask) = shadow_mask(&dev(&off(q)), sh.blur / 2.0 * k);
                let sh2 = self.rrect_shape(&pad);
                let c2 = self.list.clip_shape(clip, sh2);
                let op = ShadowOp { w, h, mask, dst, mx, my, color: c, invert: true, hole: None };
                self.push(out, c2, Op::Shadow(Box::new(op)));
            }
        }
    }

    // ---- backgrounds ----

    fn canvas_background(&mut self, out: &mut Vec<Item>) {
        let l = self.l;
        let root = l.root;
        let mut src = root;
        if !visible_bg(&l.b(root).style) {
            if let Some(b) = l.boxes.iter().take(64).position(|b| b.flags.body) {
                src = b as BoxId;
            }
        }
        if !visible_bg(&l.b(src).style) {
            return;
        }
        self.bg_from = src;
        let s = l.b(src).style.clone();
        let view = self.list.clips[0].r;
        self.fill(out, 0, Shape::Rect(view), s.bg.color.get(s.text.color));
        // Images are positioned against the root element's box and cover the whole canvas.
        let rb = l.b(root);
        let r = rb.rect().offset(rb.x - self.opt.scroll.0, rb.y - self.opt.scroll.1);
        let v = view.rect();
        let k = self.opt.scale;
        let all = Rect::new(v.x / k, v.y / k, v.w / k, v.h / k);
        self.bg_images(out, 0, &s, &r, &rb.border, &rb.pad, Some(all));
    }

    #[allow(clippy::too_many_arguments)]
    fn background(&mut self, out: &mut Vec<Item>, clip: u32, s: &Style, r: &Rect, border: &[f32; 4], pad: &[f32; 4], b: BoxId) {
        let last = s.bg.image.len() - 1;
        let boxk = |v: &Rc<[BgBox]>, i: usize| v[i % v.len()];
        let c = s.bg.color.get(s.text.color);
        if s.bg.clip.contains(&BgBox::Text) {
            // Paint the background, then keep it only where the text is.
            let all = self.list.clips[clip as usize].r.intersect(&cover(&self.m.bounds(&r.inflate(2.0, 2.0, 2.0, 2.0))));
            self.push(out, clip, Op::Push { bounds: all, opacity: 1.0, op: LayerOp::Blend(Blend::Normal) });
            self.fill(out, clip, self.rect_shape(r), c);
            self.bg_images(out, clip, s, r, border, pad, None);
            self.push(out, clip, Op::Push { bounds: all, opacity: 1.0, op: LayerOp::DstIn });
            self.text_mask(out, clip, b, r);
            self.push(out, clip, Op::Pop);
            self.push(out, clip, Op::Pop);
            return;
        }
        if c.a > 0 {
            let q = self.clip_box(s, r, border, pad, boxk(&s.bg.clip, last));
            let sh = self.rrect_shape(&q);
            self.fill(out, clip, sh, c);
        }
        self.bg_images(out, clip, s, r, border, pad, None);
    }
    fn text_mask(&mut self, out: &mut Vec<Item>, clip: u32, b: BoxId, r: &Rect) {
        let l = self.l;
        let mut st = vec![(b, r.x, r.y)];
        while let Some((b, x, y)) = st.pop() {
            let bx = l.b(b);
            if let Some(ifc) = &bx.ifc {
                for f in &ifc.frags {
                    let (sh, span, g0, g1) = match f.k {
                        FK::Text { piece, g0, g1 } => {
                            let p = &ifc.items[piece as usize];
                            let Some(sh) = &p.shaped else { continue };
                            (sh.clone(), p.span, g0, g1)
                        }
                        _ => continue,
                    };
                    let sp = &ifc.spans[span as usize];
                    self.glyphs(out, clip, &sh, g0, g1, x + f.x, y + f.y, sp.font, &sp.style, Rgba::BLACK);
                }
                for k in ifc.box_ids() {
                    st.push((k, x + l.b(k).x, y + l.b(k).y));
                }
            }
            for &k in &bx.kids {
                st.push((k, x + l.b(k).x, y + l.b(k).y));
            }
        }
    }

    fn clip_box(&self, s: &Style, r: &Rect, border: &[f32; 4], pad: &[f32; 4], k: BgBox) -> RRect {
        let q = self.radii(s, &self.snapped(r));
        match k {
            BgBox::PaddingBox => q.inset(border),
            BgBox::ContentBox => q.inset(border).inset(pad),
            _ => q,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn bg_images(&mut self, out: &mut Vec<Item>, clip: u32, s: &Style, r: &Rect, border: &[f32; 4], pad: &[f32; 4], canvas: Option<Rect>) {
        let g = s.bg.clone();
        for i in (0..g.image.len()).rev() {
            self.bg_layer(out, clip, &g, i, s, r, border, pad, canvas);
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn bg_layer(&mut self, out: &mut Vec<Item>, clip: u32, g: &BgS, i: usize, s: &Style, r: &Rect, border: &[f32; 4], pad: &[f32; 4], canvas: Option<Rect>) {
        let im = &g.image[i];
        if *im == Image::None {
            return;
        }
        let fixed = g.attachment[i % g.attachment.len()] == Attachment::Fixed;
        let sr = self.snapped(r);
        let origin = match g.origin[i % g.origin.len()] {
            _ if fixed => Rect::new(0.0, 0.0, self.l.vw, self.l.vh),
            BgBox::BorderBox => sr,
            BgBox::ContentBox => sr.inset(border).inset(pad),
            _ => sr.inset(border),
        };
        let (area, c2) = match canvas {
            Some(a) => (a, clip),
            None => {
                let k = g.clip[i % g.clip.len()];
                let q = self.clip_box(s, r, border, pad, k);
                let c2 = if q.is_rect() {
                    clip
                } else {
                    let sh = self.rrect_shape(&q);
                    self.list.clip_shape(clip, sh)
                };
                if k == BgBox::Text && std::ptr::eq(g, &s.fx.mask) {
                    (Rect::new(-1e5, -1e5, 2e5, 2e5), clip)
                } else {
                    (q.r, c2)
                }
            }
        };
        let lay = BgLayer { image: im, pos: (&g.pos_x[i % g.pos_x.len()], &g.pos_y[i % g.pos_y.len()]), size: &g.size[i % g.size.len()], repeat: g.repeat[i % g.repeat.len()], fixed };
        self.bg_image(out, c2, &lay, &origin, &area, s);
    }

    fn bg_image(&mut self, out: &mut Vec<Item>, clip: u32, l: &BgLayer, o: &Rect, area: &Rect, s: &Style) {
        if o.w <= 0.0 && o.h <= 0.0 || area.is_empty() {
            return;
        }
        let nat = match l.image {
            Image::Url(u) => match self.env.image_size(u) {
                ImageState::Ready(w, h, r) => (w, h, r),
                _ => return,
            },
            _ => (None, None, None),
        };
        let ratio = nat.2.or(match (nat.0, nat.1) {
            (Some(w), Some(h)) if h > 0.0 => Some(w / h),
            _ => None,
        });
        let (mut w, mut h) = match l.size {
            BgSize::Size(a, b) => {
                let (a, b) = (a.as_ref().map(|a| lp(a, o.w)), b.as_ref().map(|b| lp(b, o.h)));
                match (a, b) {
                    (Some(a), Some(b)) => (a, b),
                    (Some(a), None) => (a, ratio.map_or(nat.1.unwrap_or(o.h), |r| a / r)),
                    (None, Some(b)) => (ratio.map_or(nat.0.unwrap_or(o.w), |r| b * r), b),
                    _ => match (nat.0, nat.1, ratio) {
                        (Some(w), Some(h), _) => (w, h),
                        (Some(w), None, Some(r)) => (w, w / r),
                        (None, Some(h), Some(r)) => (h * r, h),
                        (None, None, Some(r)) => fit(o.w, o.h, r, false),
                        (w, h, _) => (w.unwrap_or(o.w), h.unwrap_or(o.h)),
                    },
                }
            }
            BgSize::Contain => ratio.map_or((o.w, o.h), |r| fit(o.w, o.h, r, false)),
            BgSize::Cover => ratio.map_or((o.w, o.h), |r| fit(o.w, o.h, r, true)),
        };
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        // Whole device pixels keep repeated tiles seamless.
        let k = self.uniform().unwrap_or(1.0);
        let round = |v: f32| ((v * k).round().max(1.0)) / k;
        let auto = |i: usize| matches!(l.size, BgSize::Size(a, b) if if i == 0 { a.is_none() } else { b.is_none() });
        if l.repeat.0 == Repeat::Round {
            let n = (o.w / w).round().max(1.0);
            let nw = o.w / n;
            if auto(1) && l.repeat.1 != Repeat::Round {
                h *= nw / w;
            }
            w = nw;
        }
        if l.repeat.1 == Repeat::Round {
            let n = (o.h / h).round().max(1.0);
            let nh = o.h / n;
            if auto(0) && l.repeat.0 != Repeat::Round {
                w *= nh / h;
            }
            h = nh;
        }
        let grad = matches!(l.image, Image::Gradient(_));
        if !grad || l.repeat.0 != Repeat::NoRepeat || l.repeat.1 != Repeat::NoRepeat {
            (w, h) = (round(w), round(h));
        }
        let mut x = o.x + lp(l.pos.0, o.w - w);
        let mut y = o.y + lp(l.pos.1, o.h - h);
        let (mut sx, mut sy) = (w, h);
        let mut rx = l.repeat.0 != Repeat::NoRepeat;
        let mut ry = l.repeat.1 != Repeat::NoRepeat;
        if l.repeat.0 == Repeat::Space {
            let n = (o.w / w + 1e-3).floor();
            if n >= 2.0 {
                x = o.x;
                sx = w + (o.w - n * w) / (n - 1.0);
            } else {
                rx = false;
            }
        }
        if l.repeat.1 == Repeat::Space {
            let n = (o.h / h + 1e-3).floor();
            if n >= 2.0 {
                y = o.y;
                sy = h + (o.h - n * h) / (n - 1.0);
            } else {
                ry = false;
            }
        }
        // The part of the area that can receive tiles.
        let mut a = *area;
        if !rx {
            let x1 = a.right().min(x + w);
            a.x = a.x.max(x);
            a.w = x1 - a.x;
        }
        if !ry {
            let y1 = a.bottom().min(y + h);
            a.y = a.y.max(y);
            a.h = y1 - a.y;
        }
        if a.is_empty() {
            return;
        }
        match l.image {
            Image::Gradient(g) => {
                let single = (!rx || (x <= a.x && x + w >= a.right())) && (!ry || (y <= a.y && y + h >= a.bottom()));
                let tile = (!single).then_some([x, y, sx, sy, w, h]);
                if let Some(b) = self.gradient(g, x, y, w, h, tile, s) {
                    let sh = self.rect_shape(&a);
                    self.push(out, clip, Op::Fill(sh, b));
                }
            }
            Image::Url(u) => self.image(out, clip, u, x, y, w, h, sx, sy, &a, s),
            Image::None => {}
        }
    }

    /// Draw an image tiled from (x, y), limited to `area`.
    #[allow(clippy::too_many_arguments)]
    fn image(&mut self, out: &mut Vec<Item>, clip: u32, u: &str, x: f32, y: f32, w: f32, h: f32, sx: f32, sy: f32, area: &Rect, s: &Style) {
        let nearest = s.fx.image_rendering != ImageRendering::Auto;
        if let Some(k) = self.uniform() {
            let d = snap(&self.m.bounds(&Rect::new(x, y, w, h)));
            if d.is_empty() {
                return;
            }
            let ar = snap(&self.m.bounds(area));
            let vis = ar.intersect(&self.list.clips[clip as usize].r);
            if vis.is_empty() {
                return;
            }
            // Very large targets are sampled instead of materialised.
            if d.w() as i64 * d.h() as i64 <= 16_000_000 {
                let Some(img) = self.env.bitmap(u, d.w() as u32, d.h() as u32, nearest) else { return };
                self.env.shown(u, vis);
                let (stx, sty) = (if sx == w { d.w() } else { (sx * k).round() as i32 }, if sy == h { d.h() } else { (sy * k).round() as i32 });
                self.push(out, clip, Op::Tile { img, area: ar, ox: d.x0, oy: d.y0, sx: stx, sy: sty });
                return;
            }
        }
        let k = self.m.det().abs().sqrt().max(0.01);
        let (iw, ih) = ((w * k).ceil().clamp(1.0, 4000.0), (h * k).ceil().clamp(1.0, 4000.0));
        let Some(img) = self.env.bitmap(u, iw as u32, ih as u32, nearest) else { return };
        let b = snap(&self.m.bounds(area));
        self.env.shown(u, IRect::new(b.x0 - 1, b.y0 - 1, b.x1 + 1, b.y1 + 1).intersect(&self.list.clips[clip as usize].r));
        let (nx, ny) = (((area.right() - x) / sx).ceil().min(200.0) as i32, ((area.bottom() - y) / sy).ceil().min(200.0) as i32);
        let (fx, fy) = (((area.x - x) / sx).floor().max(-200.0) as i32, ((area.y - y) / sy).floor().max(-200.0) as i32);
        for j in fy..ny {
            for i in fx..nx {
                let t = Rect::new(x + i as f32 * sx, y + j as f32 * sy, w, h);
                let vis = t.intersect(area);
                if vis.is_empty() {
                    continue;
                }
                let m = self.m.mul(&Mat::translate(t.x, t.y)).mul(&Mat::scale(w / iw, h / ih));
                let Some(inv) = m.invert() else { return };
                let shape = self.rect_shape(&vis);
                self.push(out, clip, Op::Sample { img: img.clone(), inv: Box::new(inv), shape, nearest });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn gradient(&self, g: &Gradient<Lp>, x: f32, y: f32, w: f32, h: f32, tile: Option<[f32; 6]>, s: &Style) -> Option<Brush> {
        // Maps tile coordinates to gradient space, and the length percentages refer to.
        let (kind, to, len) = match &g.kind {
            GradKind::Linear(_) | GradKind::Corner(..) => {
                let (dx, dy) = match g.kind {
                    GradKind::Linear(a) => {
                        let (sn, cs) = match a.rem_euclid(360.0) {
                            0.0 => (0.0, 1.0),
                            90.0 => (1.0, 0.0),
                            180.0 => (0.0, -1.0),
                            270.0 => (-1.0, 0.0),
                            a => a.to_radians().sin_cos(),
                        };
                        (sn, -cs)
                    }
                    GradKind::Corner(cx, cy) => {
                        // The 50% line passes through the two other corners.
                        let l = h.hypot(w).max(1e-6);
                        (cx * h / l, cy * w / l)
                    }
                    _ => unreachable!(),
                };
                let len = (w * dx).abs() + (h * dy).abs();
                let l = len.max(1e-6);
                let (sx, sy) = (w / 2.0 - dx * len / 2.0, h / 2.0 - dy * len / 2.0);
                (GKind::Linear, Mat { a: dx / l, c: dy / l, e: -(sx * dx + sy * dy) / l, b: 0.0, d: 0.0, f: 0.0 }, len)
            }
            GradKind::Radial { circle, size, at } => {
                let (cx, cy) = (lp(&at.0, w), lp(&at.1, h));
                let (l, r, t, b) = (cx.abs(), (w - cx).abs(), cy.abs(), (h - cy).abs());
                let corner = |far: bool| -> (f32, f32) {
                    let (x, y) = if far { (l.max(r), t.max(b)) } else { (l.min(r), t.min(b)) };
                    if *circle {
                        let d = if far { l.max(r).hypot(t.max(b)) } else { l.min(r).hypot(t.min(b)) };
                        (d, d)
                    } else {
                        let k = std::f32::consts::SQRT_2;
                        (x * k, y * k)
                    }
                };
                let (rx, ry) = match size {
                    RadSize::ClosestSide => {
                        let (x, y) = (l.min(r), t.min(b));
                        if *circle { (x.min(y), x.min(y)) } else { (x, y) }
                    }
                    RadSize::FarthestSide => {
                        let (x, y) = (l.max(r), t.max(b));
                        if *circle { (x.max(y), x.max(y)) } else { (x, y) }
                    }
                    RadSize::ClosestCorner => corner(false),
                    RadSize::FarthestCorner => corner(true),
                    RadSize::Len(a, b) => (lp(a, w), lp(b, h)),
                };
                let (rx, ry) = (rx.max(1e-3), ry.max(1e-3));
                (GKind::Radial, Mat { a: 1.0 / rx, d: 1.0 / ry, e: -cx / rx, f: -cy / ry, b: 0.0, c: 0.0 }, rx)
            }
            GradKind::Conic { from, at } => {
                let (cx, cy) = (lp(&at.0, w), lp(&at.1, h));
                (GKind::Conic, Mat::rotate(-from).mul(&Mat::translate(-cx, -cy)), 1.0)
            }
        };
        let stops = resolve_stops(&g.stops, len, s.text.color);
        let dev = self.m.mul(&Mat::translate(x, y)).invert()?;
        let inv = to.mul(&dev);
        let tile = tile.and_then(|t| {
            let k = self.uniform()?;
            let o = self.m.pt(t[0], t[1]);
            Some([o.0, o.1, t[2] * k, t[3] * k, t[4] * k, t[5] * k])
        });
        let brush = make_gradient(kind, inv, &stops, g.repeating, tile);
        Some(brush)
    }

    // ---- borders ----

    /// `edges`: bit 1 = left edge present, bit 2 = right edge present (inline fragments).
    #[allow(clippy::too_many_arguments)]
    fn borders(&mut self, out: &mut Vec<Item>, clip: u32, s: &Style, r: &Rect, w: &[f32; 4], edges: u8) {
        if *w == [0.0; 4] {
            return;
        }
        let q = self.radii(s, &self.snapped(r));
        let c: [Rgba; 4] = std::array::from_fn(|i| s.bo.color[i].get(s.text.color));
        self.ring(out, clip, &q, w, &s.bo.style, &c, edges);
    }

    #[allow(clippy::too_many_arguments)]
    fn ring(&mut self, out: &mut Vec<Item>, clip: u32, q: &RRect, w: &[f32; 4], st: &[BorderStyle; 4], c: &[Rgba; 4], _edges: u8) {
        let r = &q.r;
        let on: Vec<usize> = (0..4).filter(|&i| w[i] > 0.0 && c[i].a > 0 && !matches!(st[i], BorderStyle::None | BorderStyle::Hidden)).collect();
        if on.is_empty() {
            return;
        }
        let same = on.len() == (0..4).filter(|&i| w[i] > 0.0).count() && on.iter().all(|&i| c[i] == c[on[0]] && st[i] == st[on[0]]);
        let st0 = st[on[0]];
        let flat = q.is_rect();
        let sides = |r: &Rect, w: &[f32; 4]| -> [Rect; 4] {
            [
                Rect::new(r.x, r.y, r.w, w[0].min(r.h)),
                Rect::new(r.right() - w[1], r.y, w[1], r.h),
                Rect::new(r.x, r.bottom() - w[2], r.w, w[2].min(r.h)),
                Rect::new(r.x, r.y, w[3], r.h),
            ]
        };
        if same && st0 == BorderStyle::Solid {
            let col = c[on[0]];
            if flat && self.m.is_rectilinear() {
                let e = sides(r, w);
                // Avoid double blending at corners.
                for &i in &on {
                    let mut k = e[i];
                    if i == 1 || i == 3 {
                        k.y += w[0];
                        k.h = (k.h - w[0] - w[2]).max(0.0);
                    }
                    let sh = self.rect_shape(&k);
                    self.fill(out, clip, sh, col);
                }
            } else {
                self.fill_ring(out, clip, q, &q.inset(w), col);
            }
            return;
        }
        if same && st0 == BorderStyle::Double && w.iter().all(|v| *v >= 3.0) {
            let col = c[on[0]];
            let t = w.map(|w| (w / 3.0).ceil().max(1.0));
            self.fill_ring(out, clip, q, &q.inset(&t), col);
            let inner = std::array::from_fn(|i| w[i] - t[i]);
            self.fill_ring(out, clip, &q.inset(&inner), &q.inset(w), col);
            return;
        }
        // Side by side, mitred at the corners.
        let inner = r.inset(w);
        let e = sides(r, w);
        let quad = |i: usize| -> [(f32, f32); 4] {
            let (l, t, rr, b) = (r.x, r.y, r.right(), r.bottom());
            let (il, it, ir, ib) = (inner.x, inner.y, inner.right().max(inner.x), inner.bottom().max(inner.y));
            match i {
                0 => [(l, t), (rr, t), (ir, it), (il, it)],
                1 => [(rr, t), (rr, b), (ir, ib), (ir, it)],
                2 => [(rr, b), (l, b), (il, ib), (ir, ib)],
                _ => [(l, b), (l, t), (il, it), (il, ib)],
            }
        };
        for &i in &on {
            let (prev, next) = ((i + 3) % 4, (i + 1) % 4);
            let mitre = w[prev] > 0.0 || w[next] > 0.0;
            let horizontal = i == 0 || i == 2;
            let light = i == 0 || i == 3;
            if flat {
                let c2 = if mitre && !(self.same_side(st, c, i, prev, w) && self.same_side(st, c, i, next, w) && matches!(st[i], BorderStyle::Dotted | BorderStyle::Dashed)) {
                    let sh = self.poly(&quad(i));
                    self.list.clip_shape(clip, sh)
                } else {
                    clip
                };
                self.edge_line(out, c2, &e[i], horizontal, st[i], c[i], light);
            } else {
                // Extend the clip wedge to cover rounded corners.
                let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                let mut p = quad(i).to_vec();
                if w[prev] > 0.0 || w[next] > 0.0 || q.rad.iter().any(|r| r.0 > 0.0) {
                    let far = r.w.min(r.h) / 2.0;
                    let (a, b) = (p[3], p[2]);
                    let ext = |o: (f32, f32), i: (f32, f32)| {
                        let (dx, dy) = (i.0 - o.0, i.1 - o.1);
                        let l = dx.abs().max(dy.abs());
                        if l == 0.0 {
                            (cx, cy)
                        } else {
                            (o.0 + dx / l * far, o.1 + dy / l * far)
                        }
                    };
                    p[3] = ext(p[0], a);
                    p[2] = ext(p[1], b);
                }
                let sh = self.poly(&p);
                let c2 = self.list.clip_shape(clip, sh);
                let (light_c, dark_c) = shades(c[i]);
                let half = w.map(|w| w / 2.0);
                match st[i] {
                    BorderStyle::Double => {
                        let t = w.map(|w| (w / 3.0).ceil());
                        self.fill_ring(out, c2, q, &q.inset(&t), c[i]);
                        let n = std::array::from_fn(|i| w[i] - t[i]);
                        self.fill_ring(out, c2, &q.inset(&n), &q.inset(w), c[i]);
                    }
                    BorderStyle::Groove | BorderStyle::Ridge => {
                        let o = (st[i] == BorderStyle::Groove) == light;
                        self.fill_ring(out, c2, q, &q.inset(&half), if o { dark_c } else { light_c });
                        self.fill_ring(out, c2, &q.inset(&half), &q.inset(w), if o { light_c } else { dark_c });
                    }
                    BorderStyle::Inset => self.fill_ring(out, c2, q, &q.inset(w), if light { dark_c } else { light_c }),
                    BorderStyle::Outset => self.fill_ring(out, c2, q, &q.inset(w), if light { light_c } else { dark_c }),
                    BorderStyle::Dotted | BorderStyle::Dashed => {
                        // Follow the curve with short strokes of the centre line.
                        let mid = q.inset(&half);
                        let mut pb = PathBuilder::default();
                        pb.rrect(&mid);
                        let segs = pb.build(false);
                        let _ = segs;
                        let mut pb = crate::svg::Poly::rrect(&mid);
                        let (on_, off_) = if st[i] == BorderStyle::Dotted { (0.01, w[i] * 2.0) } else { (w[i] * 2.0, w[i] * 1.5) };
                        pb.dash(&[on_, off_], 0.0);
                        let ring = self.ring_path(q, &q.inset(w));
                        let c3 = self.list.clip_shape(c2, ring);
                        let cap = if st[i] == BorderStyle::Dotted { LineCap::Round } else { LineCap::Butt };
                        let sh = pb.stroke(w[i], cap, LineJoin::Round, 4.0, self.m);
                        self.fill(out, c3, Shape::Path(Arc::new(sh)), c[i]);
                    }
                    _ => self.fill_ring(out, c2, q, &q.inset(w), c[i]),
                }
            }
        }
    }
    fn same_side(&self, st: &[BorderStyle; 4], c: &[Rgba; 4], a: usize, b: usize, w: &[f32; 4]) -> bool {
        w[b] == 0.0 || (st[a] == st[b] && c[a] == c[b])
    }
    fn ring_path(&self, a: &RRect, b: &RRect) -> Shape {
        let mut p = PathBuilder::new(self.m);
        p.rrect(a);
        if b.r.w > 0.0 && b.r.h > 0.0 {
            p.rrect(b);
        }
        Shape::Path(Arc::new(p.build(true)))
    }
    fn fill_ring(&mut self, out: &mut Vec<Item>, clip: u32, a: &RRect, b: &RRect, c: Rgba) {
        let sh = self.ring_path(a, b);
        self.fill(out, clip, sh, c);
    }

    /// A straight border side (also used for collapsed borders and column rules).
    #[allow(clippy::too_many_arguments)]
    fn edge_line(&mut self, out: &mut Vec<Item>, clip: u32, r: &Rect, horizontal: bool, st: BorderStyle, c: Rgba, light: bool) {
        let w = if horizontal { r.h } else { r.w };
        if w <= 0.0 {
            return;
        }
        let part = |a: f32, b: f32| if horizontal { Rect::new(r.x, r.y + a, r.w, b - a) } else { Rect::new(r.x + a, r.y, b - a, r.h) };
        let (lc, dc) = shades(c);
        match st {
            BorderStyle::None | BorderStyle::Hidden => {}
            BorderStyle::Double if w >= 3.0 => {
                let t = (w / 3.0).ceil();
                for q in [part(0.0, t), part(w - t, w)] {
                    let sh = self.rect_shape(&q);
                    self.fill(out, clip, sh, c);
                }
            }
            BorderStyle::Groove | BorderStyle::Ridge if w >= 2.0 => {
                let m = (w / 2.0).floor();
                let first_dark = (st == BorderStyle::Groove) == light;
                // The outer half is on the left/top for light sides.
                let (a, b) = if first_dark { (dc, lc) } else { (lc, dc) };
                let (a, b) = if light { (a, b) } else { (b, a) };
                let s1 = self.rect_shape(&part(0.0, m));
                let s2 = self.rect_shape(&part(m, w));
                self.fill(out, clip, s1, a);
                self.fill(out, clip, s2, b);
            }
            BorderStyle::Inset => {
                let sh = self.rect_shape(r);
                self.fill(out, clip, sh, if light { dc } else { lc });
            }
            BorderStyle::Outset => {
                let sh = self.rect_shape(r);
                self.fill(out, clip, sh, if light { lc } else { dc });
            }
            BorderStyle::Dotted | BorderStyle::Dashed => {
                let len = if horizontal { r.w } else { r.h };
                let round = st == BorderStyle::Dotted && w >= 2.0;
                let (on, gap) = if st == BorderStyle::Dotted { (w, w) } else { (if w >= 3.0 { w * 2.0 } else { w * 3.0 }, if w >= 3.0 { w } else { w * 2.0 }) };
                // Fit a whole number of dashes with one at each end.
                let n = (((len + gap) / (on + gap)).round()).max(1.0);
                let step = if n > 1.0 { (len - on) / (n - 1.0) } else { len };
                let mut pb = PathBuilder::new(self.m);
                let vis = self.list.clips[clip as usize].r;
                for i in 0..n as i32 {
                    let a = i as f32 * step;
                    let q = if horizontal { Rect::new(r.x + a, r.y, on.min(len), w) } else { Rect::new(r.x, r.y + a, w, on.min(len)) };
                    if cover(&self.m.bounds(&q)).intersect(&vis).is_empty() {
                        continue;
                    }
                    if round {
                        pb.ellipse(q.x + q.w / 2.0, q.y + q.h / 2.0, w / 2.0, w / 2.0);
                    } else if self.m.is_rectilinear() {
                        let sh = self.rect_shape(&q);
                        self.fill(out, clip, sh, c);
                    } else {
                        pb.poly(&[(q.x, q.y), (q.right(), q.y), (q.right(), q.bottom()), (q.x, q.bottom())]);
                    }
                }
                let p = pb.build(false);
                if !p.segs.is_empty() {
                    self.fill(out, clip, Shape::Path(Arc::new(p)), c);
                }
            }
            _ => {
                let sh = self.rect_shape(r);
                self.fill(out, clip, sh, c);
            }
        }
    }

    // ---- inline content ----

    fn deco_of(&self, s: &Style) -> Deco {
        let m = self.fonts.metrics(&s.font);
        let thick = match &s.fx.deco_thickness {
            Some(t) => lp(t, s.font.size).max(1.0),
            None => m.underline_size.max(1.0),
        }
        .round()
        .max(1.0);
        let under = match &s.text.underline_offset {
            Some(o) => lp(o, s.font.size),
            None => m.underline_pos.max(1.0).round(),
        };
        Deco { line: s.fx.deco_line, style: s.fx.deco_style, color: s.fx.deco_color.get(s.text.color), thick, under, ascent: m.ascent, strike: m.strike_pos }
    }

    #[allow(clippy::too_many_arguments)]
    fn deco_line(&mut self, out: &mut Vec<Item>, clip: u32, x: f32, w: f32, y: f32, d: &Deco) {
        let c = d.color;
        let y = y.round();
        match d.style {
            DecoStyle::Solid => {
                let sh = self.rect_shape(&Rect::new(x, y, w, d.thick));
                self.fill(out, clip, sh, c);
            }
            DecoStyle::Double => {
                for o in [0.0, d.thick * 2.0] {
                    let sh = self.rect_shape(&Rect::new(x, y + o, w, d.thick));
                    self.fill(out, clip, sh, c);
                }
            }
            DecoStyle::Dotted | DecoStyle::Dashed => {
                // Phase-lock to the page so adjacent fragments join up.
                let (on, step) = if d.style == DecoStyle::Dotted { (d.thick, d.thick * 2.0) } else { (d.thick * 3.0, d.thick * 5.0) };
                let mut a = (x / step).floor() * step;
                while a < x + w {
                    let (l, r) = (a.max(x), (a + on).min(x + w));
                    if r > l {
                        let sh = self.rect_shape(&Rect::new(l, y, r - l, d.thick));
                        self.fill(out, clip, sh, c);
                    }
                    a += step;
                }
            }
            DecoStyle::Wavy => {
                let amp = d.thick * 1.5;
                let per = d.thick * 6.0;
                let mut p = crate::svg::Poly::default();
                let mut t = x;
                let f = |t: f32| y + d.thick + amp * (t / per * std::f32::consts::TAU).sin();
                p.start(t, f(t));
                while t < x + w {
                    t = (t + 1.0).min(x + w);
                    p.to(t, f(t));
                }
                let sh = p.stroke(d.thick, LineCap::Butt, LineJoin::Round, 4.0, self.m);
                self.fill(out, clip, Shape::Path(Arc::new(sh)), c);
            }
        }
    }

    fn ifc(&mut self, b: BoxId, ifc: &Ifc, cx: &Ctx, bk: &mut Buckets, pos: &mut Vec<Entry>) {
        let l = self.l;
        let bx = l.b(b);
        let (ox, oy) = (cx.x - cx.s.0, cx.y - cx.s.1);
        // Boxes that are not part of lines.
        let mut atom_only = vec![];
        for p in &ifc.items {
            if matches!(p.k, crate::layout::inline::PK::Float | crate::layout::inline::PK::Abs) {
                atom_only.push(p.start);
            }
        }
        for k in atom_only {
            self.child(k, cx, bk, pos);
        }
        let clip_r = self.list.clips[cx.clip as usize].r;
        let inv_y = self.uniform().map(|k| ((clip_r.y0 as f32 - self.m.f) / k - oy, (clip_r.y1 as f32 - self.m.f) / k - oy));
        for line in &ifc.lines {
            if let Some((a, z)) = inv_y {
                // Ink rarely leaves the line by more than its own height.
                let slack = line.h.max(40.0) + 60.0;
                if line.y + line.h + slack < a || line.y - slack > z {
                    continue;
                }
            }
            // Runs of decorations merge across fragments: (deco, x0, x1, y).
            let mut over: Vec<Item> = vec![];
            for f in &ifc.frags[line.f0 as usize..line.f1 as usize] {
                let (x, y) = (ox + f.x, oy + f.y);
                match f.k {
                    FK::Atomic(k) => {
                        self.child(k, cx, bk, pos);
                    }
                    FK::Box { span, h, edges } => {
                        let sp = &ifc.spans[span as usize];
                        let s = sp.style.clone();
                        if s.text.visibility != Visibility::Visible || !sp.decorated() {
                            continue;
                        }
                        let r = Rect::new(x, y, f.w, h);
                        let mut bw = s.bo.widths();
                        let mut pad: [f32; 4] = std::array::from_fn(|i| lp(&s.bx.padding[i], bx.w));
                        let mut st = (*s).clone();
                        {
                            let bo = Rc::make_mut(&mut st.bo);
                            if edges & 1 == 0 {
                                bw[3] = 0.0;
                                pad[3] = 0.0;
                                bo.radius[0] = (Lp::ZERO, Lp::ZERO);
                                bo.radius[3] = (Lp::ZERO, Lp::ZERO);
                            }
                            if edges & 2 == 0 {
                                bw[1] = 0.0;
                                pad[1] = 0.0;
                                bo.radius[1] = (Lp::ZERO, Lp::ZERO);
                                bo.radius[2] = (Lp::ZERO, Lp::ZERO);
                            }
                        }
                        let out = &mut bk.inl;
                        self.shadows(out, cx.clip, &st, &r, &bw, false);
                        if s.bg.clip.contains(&BgBox::Text) {
                            self.inline_text_bg(out, cx.clip, ifc, line, span, &st, &r, &bw, &pad, ox, oy);
                        } else {
                            self.background(out, cx.clip, &st, &r, &bw, &pad, b);
                        }
                        self.shadows(out, cx.clip, &st, &r, &bw, true);
                        self.borders(out, cx.clip, &st, &r, &bw, edges);
                        self.outline(&mut bk.out, cx.clip, &s, &r);
                        if self.opt.hits && sp.node.is_some() {
                            self.push(&mut bk.inl, cx.clip, Op::Hit { r: cover(&self.m.bounds(&r)), node: sp.node });
                        }
                    }
                    FK::Text { .. } | FK::Extra(_) => {
                        let (sh, span, g0, g1) = match f.k {
                            FK::Text { piece, g0, g1 } => {
                                let p = &ifc.items[piece as usize];
                                (p.shaped.clone(), p.span, g0, g1)
                            }
                            FK::Extra(i) => {
                                let (sh, sp) = &ifc.extra[i as usize];
                                (Some(sh.clone()), *sp, 0, sh.glyphs.len() as u16)
                            }
                            _ => unreachable!(),
                        };
                        let sp = &ifc.spans[span as usize];
                        let s = &sp.style;
                        if s.text.visibility != Visibility::Visible {
                            continue;
                        }
                        // Node and opacity come from the enclosing inline elements.
                        let mut alpha = 1.0;
                        let mut node = NodeId::NONE;
                        let mut decos: Vec<(Deco, f32)> = vec![];
                        let mut k = span;
                        let mut base_aligned = true;
                        while k != 0 {
                            let q = &ifc.spans[k as usize];
                            if node.is_none() {
                                node = q.node;
                            }
                            alpha *= q.style.fx.opacity;
                            if q.style.fx.deco_line != 0 && (q.node.is_some() || q.style.ct.content != Content::Normal) {
                                decos.push((self.deco_of(&q.style), y));
                            }
                            base_aligned &= matches!(q.style.bx.valign, VAlign::Baseline);
                            k = q.parent;
                        }
                        let _ = base_aligned;
                        for d in cx.deco.iter() {
                            decos.push((d.clone(), oy + line.base));
                        }
                        if self.opt.hits && node.is_some() && s.text.pointer_events != PointerEvents::None {
                            let r = Rect::new(x, y - sp.m.ascent, f.w, sp.m.ascent + sp.m.descent);
                            self.push(&mut bk.inl, cx.clip, Op::Hit { r: cover(&self.m.bounds(&r)), node });
                        }
                        let fade = |c: Rgba| if alpha < 1.0 { Rgba { a: (c.a as f32 * alpha) as u8, ..c } } else { c };
                        if let Some(sh) = &sh {
                            for t in s.text.shadow.iter().rev() {
                                let c = fade(t.color.get(s.text.color));
                                if c.a == 0 {
                                    continue;
                                }
                                if t.blur <= 0.0 {
                                    self.glyphs(&mut bk.inl, cx.clip, sh, g0, g1, x + t.x, y + t.y, sp.font, s, c);
                                } else {
                                    self.blurred_text(&mut bk.inl, cx.clip, sh, g0, g1, x + t.x, y + t.y, sp.font, s, c, t.blur, f.w);
                                }
                            }
                        }
                        for (d, by) in decos.iter().rev() {
                            let mut d = d.clone();
                            d.color = fade(d.color);
                            if d.line & 1 != 0 {
                                self.deco_line(&mut bk.inl, cx.clip, x, f.w, by + d.under, &d);
                            }
                            if d.line & 2 != 0 {
                                self.deco_line(&mut bk.inl, cx.clip, x, f.w, by - d.ascent, &d);
                            }
                            if d.line & 4 != 0 {
                                self.deco_line(&mut over, cx.clip, x, f.w, by - d.strike - d.thick / 2.0, &d);
                            }
                        }
                        if let Some(sh) = &sh {
                            self.glyphs(&mut bk.inl, cx.clip, sh, g0, g1, x, y, sp.font, s, fade(s.text.color));
                        }
                    }
                }
            }
            bk.inl.append(&mut over);
        }
        if let Some((n, at)) = self.opt.caret {
            if n == bx.node && bx.flags.text_control {
                let (x, y, h) = caret_pos(ifc, at);
                let sh = self.rect_shape(&Rect::new(ox + x, oy + y, 1.0, h));
                self.fill(&mut bk.inl, cx.clip, sh, bx.style.text.color);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn inline_text_bg(&mut self, out: &mut Vec<Item>, clip: u32, ifc: &Ifc, line: &crate::layout::inline::Line, span: u32, s: &Style, r: &Rect, bw: &[f32; 4], pad: &[f32; 4], ox: f32, oy: f32) {
        let all = self.list.clips[clip as usize].r.intersect(&cover(&self.m.bounds(&r.inflate(4.0, 4.0, 4.0, 4.0))));
        self.push(out, clip, Op::Push { bounds: all, opacity: 1.0, op: LayerOp::Blend(Blend::Normal) });
        let sh = self.rect_shape(r);
        self.fill(out, clip, sh, s.bg.color.get(s.text.color));
        self.bg_images(out, clip, s, r, bw, pad, None);
        self.push(out, clip, Op::Push { bounds: all, opacity: 1.0, op: LayerOp::DstIn });
        for f in &ifc.frags[line.f0 as usize..line.f1 as usize] {
            let FK::Text { piece, g0, g1 } = f.k else { continue };
            let p = &ifc.items[piece as usize];
            let mut k = p.span;
            while k != 0 && k != span {
                k = ifc.spans[k as usize].parent;
            }
            if let (Some(sh), true) = (&p.shaped, k == span) {
                let sp = &ifc.spans[p.span as usize];
                self.glyphs(out, clip, sh, g0, g1, ox + f.x, oy + f.y, sp.font, &sp.style, Rgba::BLACK);
            }
        }
        self.push(out, clip, Op::Pop);
        self.push(out, clip, Op::Pop);
    }

    /// Glyphs with their origin at the baseline (x, y), page coordinates.
    #[allow(clippy::too_many_arguments)]
    fn glyphs(&mut self, out: &mut Vec<Item>, clip: u32, sh: &Shaped, g0: u16, g1: u16, x: f32, y: f32, font: FontId, s: &Style, c: Rgba) {
        if c.a == 0 {
            return;
        }
        let ls = s.font.letter_spacing;
        let size = self.fonts.size(font);
        let mut pen = x;
        let gs = &sh.glyphs[g0 as usize..g1 as usize];
        if let Some(k) = self.uniform().filter(|k| size * k < 400.0) {
            let start = self.list.glyphs.len() as u32;
            let by = self.m.f + y * k;
            for g in gs {
                let gx = self.m.e + (pen + g.x) * k;
                let gy = (by - g.y * k).round();
                let q = (gx * 4.0 + 0.5).floor();
                let ix = (q / 4.0).floor();
                let sub = (q - ix * 4.0) as u8;
                let sz = if g.small { size * 0.7 } else { size } * k;
                if let Some(img) = self.fonts.glyph(g.face, g.id, sz, sub) {
                    if img.w > 0 {
                        self.list.glyphs.push(GlyphDraw { img, x: ix as i32, y: gy as i32 });
                    }
                }
                pen += g.advance + if g.first { ls } else { 0.0 };
            }
            let end = self.list.glyphs.len() as u32;
            if end > start {
                if let Some(Item { clip: c2, op: Op::Glyphs { b, c: cc, .. } }) = out.last_mut() {
                    if *c2 == clip && *cc == c && *b == start {
                        *b = end;
                        return;
                    }
                }
                self.push(out, clip, Op::Glyphs { a: start, b: end, c });
            }
            return;
        }
        // Rotated, skewed or huge text: fill outlines.
        let mut pb = PathBuilder::new(self.m);
        for g in gs {
            let sz = if g.small { size * 0.7 } else { size };
            let (gx, gy) = (pen + g.x, y - g.y);
            for o in self.fonts.outline(g.face, g.id, sz) {
                match o {
                    OutlineCmd::Move(a, b) => pb.move_to(gx + a, gy - b),
                    OutlineCmd::Line(a, b) => pb.line_to(gx + a, gy - b),
                    OutlineCmd::Quad(a, b, c, d) => pb.quad_to(gx + a, gy - b, gx + c, gy - d),
                    OutlineCmd::Cubic(a, b, c, d, e, f) => pb.cubic_to(gx + a, gy - b, gx + c, gy - d, gx + e, gy - f),
                    OutlineCmd::Close => pb.close(),
                }
            }
            pen += g.advance + if g.first { ls } else { 0.0 };
        }
        let p = pb.build(false);
        if !p.segs.is_empty() {
            self.fill(out, clip, Shape::Path(Arc::new(p)), c);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn blurred_text(&mut self, out: &mut Vec<Item>, clip: u32, sh: &Shaped, g0: u16, g1: u16, x: f32, y: f32, font: FontId, s: &Style, c: Rgba, blur: f32, w: f32) {
        let k = self.uniform().unwrap_or(1.0);
        let sz = s.font.size;
        let e = blur * 1.5 + 2.0;
        let r = cover(&self.m.bounds(&Rect::new(x - e - sz * 0.2, y - sz * 1.2 - e, w + 2.0 * e + sz * 0.4, sz * 1.7 + 2.0 * e)));
        if r.intersect(&self.list.clips[clip as usize].r).is_empty() || r.w() > 8000 {
            return;
        }
        let mut sub = List::new(r);
        std::mem::swap(&mut self.list, &mut sub);
        let mut v = vec![];
        self.glyphs(&mut v, 0, sh, g0, g1, x, y, font, s, c);
        self.list.items = v;
        let mut b = to_bitmap(&self.list, r);
        std::mem::swap(&mut self.list, &mut sub);
        blur_bitmap(&mut b, blur / 2.0 * k);
        self.push(out, clip, Op::Tile { img: Arc::new(b), area: r, ox: r.x0, oy: r.y0, sx: r.w(), sy: r.h() });
    }

    // ---- replaced content ----

    fn replaced(&mut self, b: BoxId, rep: &Rep, cx: &Ctx, bk: &mut Buckets) {
        let l = self.l;
        let bx = l.b(b);
        let s = bx.style.clone();
        let c = bx.content_rect().offset(cx.x + bx.x - cx.s.0, cx.y + bx.y - cx.s.1);
        if c.is_empty() {
            return;
        }
        let q = self.radii(&s, &bx.rect().offset(cx.x + bx.x - cx.s.0, cx.y + bx.y - cx.s.1));
        let mut clip = cx.clip;
        if !q.is_rect() && s.bx.overflow != [Overflow::Visible; 2] || (!q.is_rect() && matches!(rep, Rep::Image(_) | Rep::Video(..))) {
            let sh = self.rrect_shape(&q.inset(&bx.border).inset(&bx.pad));
            clip = self.list.clip_shape(clip, sh);
        }
        let accent = Rgba::hex(0x0075ff);
        let grey = Rgba::hex(0x767676);
        match rep {
            Rep::Image(u) => {
                let Rect { x, y, w, h } = object_rect(&s, bx.natural, &c);
                let vis = Rect::new(x, y, w, h).intersect(&c);
                if w > 0.0 && h > 0.0 && !vis.is_empty() {
                    self.image(&mut bk.inl, clip, u, x, y, w, h, w, h, &vis, &s);
                }
            }
            Rep::Svg(scene) => {
                let m = scene.fit(c.w, c.h);
                let sh = self.rect_shape(&c);
                let c2 = if s.bx.overflow == [Overflow::Visible; 2] { clip } else { self.list.clip_shape(clip, sh) };
                let m = self.m.mul(&Mat::translate(c.x, c.y)).mul(&m);
                scene.paint(&mut self.list, &mut bk.inl, c2, &m, self.env);
            }
            Rep::Bullet(k) => {
                let col = s.text.color;
                match k {
                    ListKw::Disc => {
                        let sh = self.rrect_shape(&RRect { r: c, rad: [(c.w / 2.0, c.h / 2.0); 4] });
                        self.fill(&mut bk.inl, clip, sh, col);
                    }
                    ListKw::Circle => {
                        let q = RRect { r: c, rad: [(c.w / 2.0, c.h / 2.0); 4] };
                        self.fill_ring(&mut bk.inl, clip, &q, &q.inset(&[1.0; 4]), col);
                    }
                    ListKw::Square => {
                        let sh = self.rect_shape(&c);
                        self.fill(&mut bk.inl, clip, sh, col);
                    }
                    _ => {
                        let p = if *k == ListKw::DisclosureOpen {
                            [(c.x, c.y + c.h * 0.2), (c.right(), c.y + c.h * 0.2), (c.x + c.w / 2.0, c.bottom() - c.h * 0.1)]
                        } else {
                            [(c.x + c.w * 0.2, c.y), (c.right() - c.w * 0.1, c.y + c.h / 2.0), (c.x + c.w * 0.2, c.bottom())]
                        };
                        let sh = self.poly(&p);
                        self.fill(&mut bk.inl, clip, sh, col);
                    }
                }
            }
            Rep::Checkbox(on, dis) | Rep::Radio(on, dis) => {
                if s.bx.appearance == Appearance::None {
                    return;
                }
                let radio = matches!(rep, Rep::Radio(..));
                let rad = if radio { c.w / 2.0 } else { 2.5 };
                let q = RRect { r: c, rad: [(rad, rad); 4] };
                let edge = if *dis { Rgba::hex(0xc0c0c0) } else { grey };
                let sh = self.rrect_shape(&q);
                let main = if *dis { Rgba::hex(0xb0b0b0) } else { accent };
                if *on && !radio {
                    self.fill(&mut bk.inl, clip, sh, main);
                    let mut p = crate::svg::Poly::default();
                    p.start(c.x + c.w * 0.22, c.y + c.h * 0.52);
                    p.to(c.x + c.w * 0.42, c.y + c.h * 0.72);
                    p.to(c.x + c.w * 0.78, c.y + c.h * 0.28);
                    let sh = p.stroke(c.w * 0.14, LineCap::Butt, LineJoin::Miter, 4.0, self.m);
                    self.fill(&mut bk.inl, clip, Shape::Path(Arc::new(sh)), Rgba::WHITE);
                } else {
                    self.fill(&mut bk.inl, clip, sh, Rgba::WHITE);
                    self.fill_ring(&mut bk.inl, clip, &q, &q.inset(&[1.0; 4]), if *on { main } else { edge });
                    if *on {
                        let d = c.w * 0.23;
                        let i = c.inset(&[d; 4]);
                        let sh = self.rrect_shape(&RRect { r: i, rad: [(i.w / 2.0, i.h / 2.0); 4] });
                        self.fill(&mut bk.inl, clip, sh, main);
                    }
                }
            }
            Rep::Range(v) | Rep::Progress(v) | Rep::Meter(v) => {
                let range = matches!(rep, Rep::Range(_));
                let h = if range { 6.0f32 } else { c.h * 0.5 };
                let t = Rect::new(c.x, c.y + (c.h - h) / 2.0, c.w, h);
                let rad = [(h / 2.0, h / 2.0); 4];
                let sh = self.rrect_shape(&RRect { r: t, rad });
                self.fill(&mut bk.inl, clip, sh, Rgba::hex(0xe0e0e0));
                let f = Rect { w: (t.w * v).max(0.0), ..t };
                if f.w > 0.0 {
                    let col = if matches!(rep, Rep::Meter(_)) { Rgba::hex(0x107c10) } else { accent };
                    let sh = self.rrect_shape(&fit_radii(f, rad));
                    self.fill(&mut bk.inl, clip, sh, col);
                }
                if range {
                    let d = 14.0f32.min(c.h);
                    let k = Rect::new(c.x + (c.w - d) * v, c.y + (c.h - d) / 2.0, d, d);
                    let sh = self.rrect_shape(&RRect { r: k, rad: [(d / 2.0, d / 2.0); 4] });
                    self.fill(&mut bk.inl, clip, sh, accent);
                }
            }
            Rep::Color(col) => {
                let sh = self.rect_shape(&c);
                self.fill(&mut bk.inl, clip, sh, *col);
            }
            Rep::Canvas(n) => {
                if let Some(b) = self.env.canvas(*n) {
                    let shape = self.rect_shape(&c);
                    let m = self.m.mul(&Mat::translate(c.x, c.y)).mul(&Mat::scale(c.w / b.w as f32, c.h / b.h as f32));
                    if let Some(inv) = m.invert() {
                        self.push(&mut bk.inl, clip, Op::Sample { img: b.clone(), inv: Box::new(inv), shape, nearest: false });
                    }
                }
            }
            Rep::Frame(n) => {
                if let Some(b) = self.env.frame(*n).filter(|b| b.w > 0 && b.h > 0) {
                    self.picture(bk, clip, &b, &c, &c);
                }
            }
            Rep::Video(n, poster) => {
                let (pic, bar) = self.env.video(*n);
                let r = object_rect(&s, bx.natural, &c);
                match pic {
                    Some(b) => self.picture(bk, clip, &b, &r, &c),
                    None => {
                        if let Some(u) = poster {
                            // A poster has a shape of its own.
                            let nat = match self.env.image_size(u) {
                                ImageState::Ready(w, h, r) => (w, h, r),
                                _ => bx.natural,
                            };
                            let r = object_rect(&s, nat, &c);
                            let vis = r.intersect(&c);
                            if !vis.is_empty() {
                                self.image(&mut bk.inl, clip, u, r.x, r.y, r.w, r.h, r.w, r.h, &vis, &s);
                            }
                        }
                    }
                }
                if let Some(b) = bar.filter(|b| b.w > 0 && b.h > 0) {
                    let h = c.w * b.h as f32 / b.w as f32;
                    self.picture(bk, clip, &b, &Rect::new(c.x, c.bottom() - h, c.w, h), &c);
                }
            }
            Rep::Plain => {}
        }
    }

    /// Draw a bitmap made for `r`, as far as it lies in `area`.
    fn picture(&mut self, bk: &mut Buckets, clip: u32, b: &Arc<Bitmap>, r: &Rect, area: &Rect) {
        let vis = r.intersect(area);
        if vis.is_empty() {
            return;
        }
        let shape = self.rect_shape(&vis);
        let q = snap(&self.m.bounds(r));
        // Whole pixels where the page is not turned or scaled: text stays sharp.
        let fits = self.uniform().is_some() && (q.w() - b.w as i32).abs() <= 1 && (q.h() - b.h as i32).abs() <= 1;
        let m = if fits { Mat::translate(q.x0 as f32, q.y0 as f32) } else { self.m.mul(&Mat::translate(r.x, r.y)).mul(&Mat::scale(r.w / b.w as f32, r.h / b.h as f32)) };
        if let Some(inv) = m.invert() {
            self.push(&mut bk.inl, clip, Op::Sample { img: b.clone(), inv: Box::new(inv), shape, nearest: fits });
        }
    }

    fn select_arrow(&mut self, b: BoxId, cx: &Ctx, bk: &mut Buckets) {
        let bx = self.l.b(b);
        if !bx.flags.center || !bx.flags.dropdown {
            return;
        }
        let r = bx.padding_rect().offset(cx.x + bx.x - cx.s.0, cx.y + bx.y - cx.s.1);
        let (x, y) = (r.right() - 10.0, r.y + r.h / 2.0);
        let mut p = crate::svg::Poly::default();
        p.start(x - 3.5, y - 2.0);
        p.to(x, y + 1.5);
        p.to(x + 3.5, y - 2.0);
        let sh = p.stroke(1.5, LineCap::Butt, LineJoin::Miter, 4.0, self.m);
        self.fill(&mut bk.inl, cx.clip, Shape::Path(Arc::new(sh)), bx.style.text.color);
    }
}

struct BgLayer<'a> {
    image: &'a Image<Lp>,
    pos: (&'a Lp, &'a Lp),
    size: &'a BgSize<Lp>,
    repeat: (Repeat, Repeat),
    #[allow(dead_code)]
    fixed: bool,
}

/// How far a sticky box moves to stay in `port`. `at` is where its parent `p` is shown.
pub fn stick(bx: &LBox, p: &LBox, port: Rect, at: (f32, f32)) -> (f32, f32) {
    let i = &bx.style.bx.inset;
    let (x, y) = (at.0 + bx.x, at.1 + bx.y);
    let c = p.content_rect().offset(at.0, at.1);
    let (mut dx, mut dy) = (0f32, 0f32);
    if let Some(b) = &i[2] {
        let lim = port.bottom() - lp(b, port.h);
        dy = dy.min((lim - (y + bx.h)).max(c.y - y).min(0.0));
    }
    if let Some(t) = &i[0] {
        let lim = port.y + lp(t, port.h);
        dy = dy.max((lim - y).min(c.bottom() - bx.margin[2] - (y + bx.h)).max(0.0));
    }
    if let Some(r) = &i[1] {
        let lim = port.right() - lp(r, port.w);
        dx = dx.min((lim - (x + bx.w)).max(c.x - x).min(0.0));
    }
    if let Some(t) = &i[3] {
        let lim = port.x + lp(t, port.w);
        dx = dx.max((lim - x).min(c.right() - bx.margin[1] - (x + bx.w)).max(0.0));
    }
    (dx, dy)
}

/// Position of the caret before byte `at` of the text: x, top, height.
pub fn caret_pos(ifc: &Ifc, at: usize) -> (f32, f32, f32) {
    let sp = &ifc.spans[0];
    let h = sp.m.ascent + sp.m.descent;
    let mut best = ifc.lines.first().map_or((0.0, 0.0, h), |l| (l.x, l.base - sp.m.ascent, h));
    if ifc.text == "\u{200b}" {
        return best;
    }
    for l in &ifc.lines {
        for f in &ifc.frags[l.f0 as usize..l.f1 as usize] {
            let FK::Text { piece, g0, g1 } = f.k else { continue };
            let Some((a, z)) = ifc.frag_bytes(f) else { continue };
            if at >= a {
                let mut x = f.x;
                if at >= z {
                    x += f.w;
                } else if let Some(sh) = &ifc.items[piece as usize].shaped {
                    let ls = ifc.spans[ifc.items[piece as usize].span as usize].style.font.letter_spacing;
                    for g in &sh.glyphs[g0 as usize..g1 as usize] {
                        if ifc.items[piece as usize].start as usize + (g.cluster as usize) < at {
                            x += g.advance + if g.first { ls } else { 0.0 };
                        }
                    }
                } else {
                    x += f.w * (at - a) as f32 / (z - a).max(1) as f32;
                }
                best = (x, l.base - sp.m.ascent, h);
            }
        }
        // A line break before the caret moves it to the next line.
        let li = ifc.lines.iter().position(|k| std::ptr::eq(k, l)).unwrap();
        let upto = &ifc.text.as_bytes()[..at.min(ifc.text.len())];
        if upto.last() == Some(&b'\n') && upto.iter().filter(|c| **c == b'\n').count() == li + 1 {
            if let Some(n) = ifc.lines.get(li + 1) {
                best = (n.x, n.base - sp.m.ascent, h);
            }
        }
    }
    best
}

/// Where `object-fit` and `object-position` put something of a natural size in a content box.
pub fn object_rect(s: &Style, (nw, nh, nr): (Option<f32>, Option<f32>, Option<f32>), c: &Rect) -> Rect {
    let ratio = nr.or(match (nw, nh) {
        (Some(w), Some(h)) if h > 0.0 => Some(w / h),
        _ => None,
    });
    let nat = (nw.unwrap_or(c.w), nh.unwrap_or(c.h));
    let (w, h) = match (s.fx.object_fit, ratio) {
        (ObjectFit::Fill, _) | (_, None) => (c.w, c.h),
        (ObjectFit::Contain, Some(r)) => fit(c.w, c.h, r, false),
        (ObjectFit::Cover, Some(r)) => fit(c.w, c.h, r, true),
        (ObjectFit::None, _) => nat,
        (ObjectFit::ScaleDown, Some(r)) => {
            let a = fit(c.w, c.h, r, false);
            if a.0 < nat.0 { a } else { nat }
        }
    };
    Rect::new(c.x + lp(&s.fx.object_pos.0, c.w - w), c.y + lp(&s.fx.object_pos.1, c.h - h), w, h)
}
fn fit(w: f32, h: f32, ratio: f32, cover: bool) -> (f32, f32) {
    let by_w = (w, w / ratio);
    let by_h = (h * ratio, h);
    if (by_w.1 >= h) == cover {
        by_w
    } else {
        by_h
    }
}

/// Scale radii down so that adjacent corners do not overlap.
pub fn fit_radii(r: Rect, rad: [(f32, f32); 4]) -> RRect {
    let mut f = 1f32;
    for (a, b, l) in [
        (rad[0].0, rad[1].0, r.w),
        (rad[1].1, rad[2].1, r.h),
        (rad[2].0, rad[3].0, r.w),
        (rad[3].1, rad[0].1, r.h),
    ] {
        if a + b > l && a + b > 0.0 {
            f = f.min((l / (a + b)).max(0.0));
        }
    }
    RRect { r, rad: rad.map(|c| (c.0 * f, c.1 * f)) }
}

/// Light and dark variants for 3D border styles.
fn shades(c: Rgba) -> (Rgba, Rgba) {
    let m = c.r.max(c.g).max(c.b);
    if m < 64 {
        // Very dark colours get lightened instead.
        let l = |v: u8, k: u16| (v as u16 + k).min(255) as u8;
        return (Rgba { r: l(c.r, 0x5f), g: l(c.g, 0x5f), b: l(c.b, 0x5f), a: c.a }, Rgba { r: l(c.r, 0x2f), g: l(c.g, 0x2f), b: l(c.b, 0x2f), a: c.a });
    }
    let d = |v: u8| (v as f32 * 2.0 / 3.0) as u8;
    (c, Rgba { r: d(c.r), g: d(c.g), b: d(c.b), a: c.a })
}

/// Fix up colour stops: positions as fractions of `len`, monotonic, all present.
fn resolve_stops(stops: &[(Option<Color>, Option<Lp>)], len: f32, cur: Rgba) -> Vec<(f32, Option<[f32; 4]>)> {
    let col = |c: Rgba| {
        let a = c.a as f32 / 255.0;
        [c.r as f32 * a, c.g as f32 * a, c.b as f32 * a, c.a as f32]
    };
    let n = stops.len();
    let mut p: Vec<Option<f32>> = stops.iter().map(|s| s.1.as_ref().map(|l| if len > 0.0 { lp(l, len) / len } else { 0.0 })).collect();
    if p[0].is_none() {
        p[0] = Some(0.0);
    }
    if p[n - 1].is_none() {
        p[n - 1] = Some(1.0);
    }
    let mut max = f32::MIN;
    for v in p.iter_mut().flatten() {
        max = max.max(*v);
        *v = max;
    }
    let mut i = 0;
    while i < n {
        if p[i].is_none() {
            let j = (i..n).find(|&j| p[j].is_some()).unwrap();
            let (a, b) = (p[i - 1].unwrap(), p[j].unwrap());
            for k in i..j {
                p[k] = Some(a + (b - a) * (k - i + 1) as f32 / (j - i + 1) as f32);
            }
            i = j;
        }
        i += 1;
    }
    stops.iter().zip(p).map(|(s, p)| (p.unwrap(), s.0.map(|c| col(c.get(cur))))).collect()
}

pub fn make_gradient(kind: GKind, inv: Mat, stops: &[(f32, Option<[f32; 4]>)], repeat: bool, tile: Option<[f32; 6]>) -> Brush {
    let (t0, t1) = (stops[0].0, stops[stops.len() - 1].0);
    let q = |c: [f32; 4]| -> u32 {
        let f = |v: f32| (v + 0.5).clamp(0.0, 255.0) as u32;
        f(c[3]) << 24 | f(c[0]) << 16 | f(c[1]) << 8 | f(c[2])
    };
    if t1 - t0 < 1e-6 && repeat {
        // Degenerate repeating gradients show the last colour.
        let c = q(stops.iter().rev().find_map(|s| s.1).unwrap());
        return Brush::Grad(Arc::new(Grad { kind, inv, lut: Box::new([c]), repeat: false, t0: 0.0, t1: 1.0, tile }));
    }
    // Without repetition, leave room for the solid colours at both ends.
    let (lo, hi) = if repeat { (t0, t1) } else { let e = ((t1 - t0) * 0.01).max(1e-4); (t0 - e, t1 + e) };
    let n = 2048;
    let mut lut = Vec::with_capacity(n);
    let mut k = 0;
    for i in 0..n {
        let t = lo + (hi - lo) * (i as f32 + 0.5) / n as f32;
        while k + 1 < stops.len() && stops[k + 1].0 <= t {
            k += 1;
        }
        // Skip hints when looking for the surrounding colours.
        let a = (0..=k).rev().find(|&j| stops[j].1.is_some() && stops[j].0 <= t);
        let b = (k + 1..stops.len()).find(|&j| stops[j].1.is_some());
        let c = match (a, b) {
            (Some(a), Some(b)) => {
                let (pa, pb) = (stops[a].0, stops[b].0);
                let mut f = if pb > pa { (t - pa) / (pb - pa) } else { 1.0 };
                if b == a + 2 {
                    let h = ((stops[a + 1].0 - pa) / (pb - pa)).clamp(0.0, 1.0);
                    f = if h <= 0.0 { 1.0 } else if h >= 1.0 { 0.0 } else { f.powf(0.5f32.ln() / h.ln()) };
                }
                let (ca, cb) = (stops[a].1.unwrap(), stops[b].1.unwrap());
                std::array::from_fn(|i| ca[i] + (cb[i] - ca[i]) * f)
            }
            (Some(a), None) => stops[a].1.unwrap(),
            _ => stops.iter().find_map(|s| s.1).unwrap_or([0.0; 4]),
        };
        lut.push(q(c));
    }
    Brush::Grad(Arc::new(Grad { kind, inv, lut: lut.into(), repeat, t0: lo, t1: hi, tile }))
}
