//! Used sizes, floats, block formatting contexts and the layout dispatcher.
use super::*;

#[derive(Clone, Copy, Debug)]
struct Fl {
    r: Rect,
    left: bool,
}
/// Floats of one block formatting context, in its coordinates (margin boxes).
#[derive(Default, Debug)]
pub struct Floats {
    list: Vec<Fl>,
    bottom: f32,
    top: f32,
}
#[derive(Clone, Copy)]
pub struct Mark(usize, f32, f32);

const EPS: f32 = 1.0 / 64.0;

impl Floats {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    pub fn mark(&self) -> Mark {
        Mark(self.list.len(), self.bottom, self.top)
    }
    pub fn reset(&mut self, m: Mark) {
        self.list.truncate(m.0);
        self.bottom = m.1;
        self.top = m.2;
    }
    /// Horizontal room between floats over `y0..y1`, within `l..r`.
    pub fn band(&self, y0: f32, y1: f32, mut l: f32, mut r: f32) -> (f32, f32) {
        if y0 >= self.bottom {
            return (l, r);
        }
        let y1 = y1.max(y0 + EPS);
        for f in &self.list {
            if f.r.y < y1 - EPS && f.r.bottom() > y0 + EPS && f.r.h > 0.0 && f.r.w > 0.0 {
                if f.left {
                    l = l.max(f.r.right());
                } else {
                    r = r.min(f.r.x);
                }
            }
        }
        (l, r)
    }
    /// The next float bottom edge below `y`.
    pub fn next_bottom(&self, y: f32) -> Option<f32> {
        self.list.iter().map(|f| f.r.bottom()).filter(|b| *b > y + EPS).min_by(|a, b| a.total_cmp(b))
    }
    pub fn clear(&self, c: Clear) -> f32 {
        self.list
            .iter()
            .filter(|f| match c {
                Clear::None => false,
                Clear::Both => true,
                Clear::Left | Clear::Start => f.left,
                Clear::Right | Clear::End => !f.left,
            })
            .map(|f| f.r.bottom())
            .fold(f32::MIN, f32::max)
    }
    pub fn bottom(&self) -> f32 {
        if self.list.is_empty() {
            f32::MIN
        } else {
            self.bottom
        }
    }
    /// Place a float of the given margin-box size no higher than `y`.
    pub fn place(&mut self, left: bool, w: f32, h: f32, y: f32, l: f32, r: f32) -> (f32, f32) {
        let mut y = if self.list.is_empty() { y } else { y.max(self.top) };
        loop {
            let (bl, br) = self.band(y, y + h.max(EPS * 2.0), l, r);
            // Floats extending past the edge still count from the edge for the other side.
            let fits = w <= br - bl + EPS || (bl <= l && br >= r);
            if fits {
                let x = if left { bl } else { br - w };
                self.list.push(Fl { r: Rect::new(x, y, w, h), left });
                self.bottom = if self.list.len() == 1 { y + h } else { self.bottom.max(y + h) };
                self.top = y;
                return (x, y);
            }
            match self.next_bottom(y) {
                Some(b) => y = b,
                None => {
                    let x = if left { l } else { r - w };
                    self.list.push(Fl { r: Rect::new(x, y, w, h), left });
                    self.bottom = self.bottom.max(y + h);
                    self.top = y;
                    return (x, y);
                }
            }
        }
    }
}

/// A size measured without committing to final descendant positions.
#[derive(Clone, Copy, Debug)]
pub struct Sz {
    pub w: f32,
    pub h: f32,
    pub base: f32,
    pub base_last: f32,
}

fn is_auto(s: &Size<Lp>) -> bool {
    matches!(s, Size::Auto | Size::None | Size::Content)
}

impl Cx<'_> {
    /// Resolve padding, borders and margins against the containing block width.
    pub fn edges(&mut self, b: BoxId, cb_w: f32) {
        let s = self.b(b).style.clone();
        let bx = self.bm(b);
        for i in 0..4 {
            bx.pad[i] = lp(&s.bx.padding[i], cb_w).max(0.0);
            bx.margin[i] = s.bx.margin[i].as_ref().map_or(0.0, |m| lp(m, cb_w));
            if !bx.flags.collapsed {
                bx.border[i] = s.bo.w(i);
            }
        }
        match bx.kind {
            Kind::RowGroup | Kind::Row | Kind::Column | Kind::ColumnGroup => {
                bx.pad = [0.0; 4];
                bx.margin = [0.0; 4];
                bx.border = [0.0; 4];
            }
            Kind::Cell => bx.margin = [0.0; 4],
            Kind::Table if s.text.collapse == BorderCollapse::Collapse => bx.pad = [0.0; 4],
            _ => {}
        }
    }
    /// Horizontal border + padding.
    pub fn bp_w(&self, b: BoxId) -> f32 {
        let x = self.b(b);
        x.pad[1] + x.pad[3] + x.border[1] + x.border[3]
    }
    pub fn bp_h(&self, b: BoxId) -> f32 {
        let x = self.b(b);
        x.pad[0] + x.pad[2] + x.border[0] + x.border[2]
    }

    /// Resolve a width-ish size to a border-box width. `None` for auto.
    pub fn resolve_w(&mut self, b: BoxId, s: &Size<Lp>, cs: &Cs, bp: f32) -> Option<f32> {
        let sizing = self.b(b).style.bx.sizing;
        if matches!(self.b(b).kind, Kind::Replaced(_)) && matches!(s, Size::MinContent | Size::MaxContent | Size::FitContent | Size::FitContentTo(_)) {
            return None;
        }
        Some(match s {
            Size::Auto | Size::None | Size::Content => return None,
            Size::Lp(l) => {
                let v = lp(l, cs.cb_w).max(0.0);
                if sizing == BoxSizing::BorderBox {
                    v.max(bp)
                } else {
                    v + bp
                }
            }
            Size::MinContent => self.intrinsic(b).0 + bp,
            Size::MaxContent => self.intrinsic(b).1 + bp,
            Size::FitContent => {
                let (a, z) = self.intrinsic(b);
                let m = &self.b(b).margin;
                (cs.cb_w - m[1] - m[3] - bp).clamp(a, z.max(a)) + bp
            }
            Size::FitContentTo(l) => {
                let (a, z) = self.intrinsic(b);
                lp(l, cs.cb_w).clamp(a, z.max(a)) + bp
            }
            Size::Stretch => {
                let m = &self.b(b).margin;
                (cs.cb_w - m[1] - m[3]).max(bp)
            }
        })
    }
    /// Resolve a height-ish size to a border-box height; `None` when it behaves as auto.
    pub fn resolve_h(&mut self, b: BoxId, s: &Size<Lp>, cb_h: Option<f32>, bp: f32) -> Option<f32> {
        match s {
            Size::Lp(l) => {
                if l.has_pct() && cb_h.is_none() {
                    self.indef_pct = true;
                }
                let v = l.resolve_opt(cb_h)?.max(0.0);
                Some(if self.b(b).style.bx.sizing == BoxSizing::BorderBox { v.max(bp) } else { v + bp })
            }
            Size::Stretch => {
                let m = &self.b(b).margin;
                Some((cb_h? - m[0] - m[2]).max(bp))
            }
            _ => None,
        }
    }
    pub fn clamp_w(&mut self, b: BoxId, w: f32, cs: &Cs, bp: f32) -> f32 {
        let s = self.b(b).style.clone();
        let mut w = w;
        if let Some(m) = self.resolve_w(b, &s.bx.max[0], cs, bp) {
            w = w.min(m);
        }
        if let Some(m) = self.resolve_w(b, &s.bx.min[0], cs, bp) {
            w = w.max(m);
        }
        w.max(bp)
    }
    pub fn clamp_h(&mut self, b: BoxId, h: f32, cb_h: Option<f32>, bp: f32) -> f32 {
        let s = self.b(b).style.clone();
        let mut h = h;
        if let Some(m) = self.resolve_h(b, &s.bx.max[1], cb_h, bp) {
            h = h.min(m);
        }
        if let Some(m) = self.resolve_h(b, &s.bx.min[1], cb_h, bp) {
            h = h.max(m);
        }
        h.max(bp)
    }

    pub fn used_width_pub(&mut self, b: BoxId, cs: &Cs) -> f32 {
        if matches!(self.b(b).kind, Kind::Replaced(_)) {
            return self.replaced_size(b, cs).0;
        }
        self.used_width(b, cs)
    }
    fn used_width(&mut self, b: BoxId, cs: &Cs) -> f32 {
        if self.b(b).kind == Kind::Table && self.b(b).style.text.collapse == BorderCollapse::Collapse {
            // Resolves the collapsed borders that determine the border box.
            self.intrinsic(b);
        }
        let bp = self.bp_w(b);
        if let Some(w) = cs.fix_w {
            return w.max(bp);
        }
        let s = self.b(b).style.clone();
        let w = match self.resolve_w(b, &s.bx.width, cs, bp) {
            Some(w) => w,
            None => {
                let ratio = s.bx.ratio.ratio;
                let h = cs.fix_h.or_else(|| {
                    let bph = self.bp_h(b);
                    self.resolve_h(b, &s.bx.height, cs.cb_h, bph)
                });
                if let (Some(r), Some(h)) = (ratio, h) {
                    let bph = self.bp_h(b);
                    if s.bx.sizing == BoxSizing::BorderBox && !s.bx.ratio.auto {
                        (h * r).max(bp)
                    } else {
                        (h - bph).max(0.0) * r + bp
                    }
                } else {
                    let m = &self.b(b).margin;
                    let avail = cs.cb_w - m[1] - m[3];
                    let table = self.b(b).kind == Kind::Table;
                    if cs.shrink || table || (self.b(b).flags.center && self.b(b).node.is_some()) {
                        let (a, z) = self.intrinsic(b);
                        // An aspect ratio with a max-height etc. is ignored here.
                        (avail - bp).min(z).max(a) + bp
                    } else {
                        avail
                    }
                }
            }
        };
        self.clamp_w(b, w, cs, bp)
    }

    /// Size a replaced element (CSS 2.1 §10.3.2, §10.6.2, §10.4). Border-box size.
    pub fn replaced_size(&mut self, b: BoxId, cs: &Cs) -> (f32, f32) {
        let (bw, bh) = (self.bp_w(b), self.bp_h(b));
        let s = self.b(b).style.clone();
        let nat = self.b(b).natural;
        let ratio = match s.bx.ratio {
            AspectRatio { auto: false, ratio } => ratio,
            AspectRatio { ratio: r, .. } => nat.2.or(match nat {
                (Some(w), Some(h), None) if w > 0.0 && h > 0.0 && matches!(self.b(b).kind, Kind::Replaced(Rep::Image(_) | Rep::Svg(_) | Rep::Video(..))) => Some(w / h),
                _ => None,
            }).or(r),
        };
        let border_ratio = s.bx.sizing == BoxSizing::BorderBox && !s.bx.ratio.auto;
        let from_h = |h: f32, r: f32| if border_ratio { h * r } else { (h - bh).max(0.0) * r + bw };
        let from_w = |w: f32, r: f32| if border_ratio { w / r } else { (w - bw).max(0.0) / r + bh };
        let mut w = cs.fix_w.or_else(|| self.resolve_w(b, &s.bx.width, cs, bw));
        let mut h = cs.fix_h.or_else(|| self.resolve_h(b, &s.bx.height, cs.cb_h, bh));
        let (aw, ah) = (w.is_none(), h.is_none());
        if aw {
            w = Some(match (h, ratio) {
                (Some(h), Some(r)) => from_h(h, r),
                _ => match (nat.0, nat.1, ratio) {
                    (Some(w), ..) => w + bw,
                    (None, Some(h), Some(r)) => h * r + bw,
                    (None, None, Some(_)) if !cs.shrink => {
                        let m = &self.b(b).margin;
                        (cs.cb_w - m[1] - m[3]).max(bw)
                    }
                    _ => match self.b(b).kind {
                        Kind::Replaced(Rep::Progress(_)) => s.font.size * 10.0 + bw,
                        Kind::Replaced(Rep::Meter(_)) => s.font.size * 5.0 + bw,
                        _ => 300.0f32.min(cs.cb_w.max(0.0)) + bw,
                    },
                },
            });
        }
        if ah {
            h = Some(match ratio {
                Some(r) if !aw || nat.1.is_none() || s.bx.ratio.ratio.is_some() && !s.bx.ratio.auto => from_w(w.unwrap(), r),
                _ => match nat.1 {
                    Some(h) => h + bh,
                    None => match self.b(b).kind {
                        Kind::Replaced(Rep::Progress(_) | Rep::Meter(_)) => s.font.size + bh,
                        _ => 150.0 + bh,
                    },
                },
            });
        }
        let (mut w, mut h) = (w.unwrap(), h.unwrap());
        // Min/max, keeping the ratio when both are automatic.
        let maxw = if cs.fix_w.is_some() { None } else { self.resolve_w(b, &s.bx.max[0], cs, bw) }.unwrap_or(f32::MAX);
        let minw = if cs.fix_w.is_some() { None } else { self.resolve_w(b, &s.bx.min[0], cs, bw) }.unwrap_or(bw).max(bw);
        let maxh = if cs.fix_h.is_some() { None } else { self.resolve_h(b, &s.bx.max[1], cs.cb_h, bh) }.unwrap_or(f32::MAX);
        let minh = if cs.fix_h.is_some() { None } else { self.resolve_h(b, &s.bx.min[1], cs.cb_h, bh) }.unwrap_or(bh).max(bh);
        let (maxw, maxh) = (maxw.max(minw), maxh.max(minh));
        match (aw, ah, ratio) {
            (true, true, Some(r)) if w > bw && h > bh => {
                let (cw, ch) = (w - bw, h - bh);
                let (mxw, mnw, mxh, mnh) = (maxw - bw, minw - bw, maxh - bh, minh - bh);
                let _ = r;
                let (nw, nh) = if cw > mxw && ch > mxh {
                    if mxw / cw <= mxh / ch { (mxw, (mxw * ch / cw).max(mnh)) } else { ((mxh * cw / ch).max(mnw), mxh) }
                } else if cw < mnw && ch < mnh {
                    if mnw / cw <= mnh / ch { ((mnh * cw / ch).min(mxw), mnh) } else { (mnw, (mnw * ch / cw).min(mxh)) }
                } else if cw < mnw && ch > mxh {
                    (mnw, mxh)
                } else if cw > mxw && ch < mnh {
                    (mxw, mnh)
                } else if cw > mxw {
                    (mxw, (mxw * ch / cw).max(mnh))
                } else if cw < mnw {
                    (mnw, (mnw * ch / cw).min(mxh))
                } else if ch > mxh {
                    ((mxh * cw / ch).max(mnw), mxh)
                } else if ch < mnh {
                    ((mnh * cw / ch).min(mxw), mnh)
                } else {
                    (cw, ch)
                };
                (w, h) = (nw + bw, nh + bh);
            }
            _ => {
                let nw = w.clamp(minw, maxw);
                if nw != w && ah {
                    if let Some(r) = ratio {
                        h = from_w(nw, r);
                    }
                }
                w = nw;
                let nh = h.clamp(minh, maxh);
                if nh != h && aw {
                    if let Some(r) = ratio {
                        w = from_h(nh, r).clamp(minw, maxw);
                    }
                }
                h = nh;
            }
        }
        (w, h)
    }

    /// Intrinsic content-box widths.
    pub fn intrinsic(&mut self, b: BoxId) -> (f32, f32) {
        let c = self.b(b).intr;
        if !c.0.is_nan() {
            return c;
        }
        let s = self.b(b).style.clone();
        let r = if s.bx.contain.size || s.bx.contain.inline_size {
            (0.0, 0.0)
        } else {
            match self.b(b).kind.clone() {
                Kind::Replaced(_) => {
                    let save = (self.b(b).pad, self.b(b).border);
                    self.edges(b, 0.0);
                    let mut cs = Cs::new(0.0, None);
                    cs.shrink = true;
                    let w = self.replaced_size(b, &cs).0 - self.bp_w(b);
                    let natural = self.b(b).natural;
                    let node = self.b(b).node;
                    let bx = self.bm(b);
                    (bx.pad, bx.border) = save;
                    let pct = |s: &Size<Lp>| matches!(s, Size::Lp(l) if l.has_pct());
                    if pct(&s.bx.width) || pct(&s.bx.max[0]) {
                        let nat = self.b_natural_w(node, w, &s, natural);
                        (0.0, nat)
                    } else {
                        (w, w)
                    }
                }
                Kind::Table => self.table_intrinsic(b),
                Kind::Flex => self.flex_intrinsic(b),
                Kind::Grid => self.grid_intrinsic(b),
                Kind::Column | Kind::ColumnGroup | Kind::RowGroup | Kind::Row => (0.0, 0.0),
                Kind::Block | Kind::Cell | Kind::Caption => {
                    let nat = self.b(b).natural.0;
                    if self.b(b).flags.text_control && nat.is_some() {
                        let w = nat.unwrap();
                        if matches!(&s.bx.width, Size::Lp(l) if l.has_pct()) {
                            (0.0, w)
                        } else {
                            (w, w)
                        }
                    } else if self.b(b).ifc.is_some() {
                        self.ifc_intrinsic(b)
                    } else {
                        self.block_intrinsic(b)
                    }
                }
            }
        };
        self.bm(b).intr = r;
        r
    }
    fn b_natural_w(&self, _n: NodeId, w: f32, _s: &Style, nat: (Option<f32>, Option<f32>, Option<f32>)) -> f32 {
        nat.0.unwrap_or(w).max(w)
    }
    fn block_intrinsic(&mut self, b: BoxId) -> (f32, f32) {
        let kids = std::mem::take(&mut self.bm(b).kids);
        let (mut min, mut max, mut fl, mut fr) = (0f32, 0f32, 0f32, 0f32);
        for &k in &kids {
            if self.b(k).is_abs() {
                continue;
            }
            let (a, z) = self.outer_intrinsic(k);
            min = min.max(a);
            let st = self.b(k).style.clone();
            if self.b(k).is_float() {
                match st.bx.clear {
                    Clear::None => {}
                    _ => {
                        max = max.max(fl + fr);
                        (fl, fr) = (0.0, 0.0);
                    }
                }
                if matches!(st.bx.float, Float::Right | Float::End) {
                    fr += z;
                } else {
                    fl += z;
                }
            } else {
                if st.bx.clear != Clear::None {
                    max = max.max(fl + fr);
                    (fl, fr) = (0.0, 0.0);
                }
                if self.b(k).is_bfc() {
                    max = max.max(fl + fr + z);
                } else {
                    max = max.max(z).max(fl + fr);
                }
                if !self.b(k).kids.is_empty() || self.b(k).ifc.is_some() {
                    (fl, fr) = (0.0, 0.0);
                }
            }
        }
        max = max.max(fl + fr);
        self.bm(b).kids = kids;
        let st = self.b(b).style.clone();
        if let Some(n) = st.bx.col_count.filter(|n| *n > 1) {
            let gap = st.fl.gap[1].as_ref().map_or(st.font.size, |g| lp(g, 0.0));
            max = max * n as f32 + gap * (n - 1) as f32;
        }
        (min, max.max(min))
    }

    /// Min/max-content contributions: the outer sizes a box adds to its container.
    pub fn outer_intrinsic(&mut self, b: BoxId) -> (f32, f32) {
        let (a, z) = self.border_intrinsic(b);
        let s = self.b(b).style.clone();
        let m = |i: usize| s.bx.margin[i].as_ref().map_or(0.0, |m| lp(m, 0.0));
        (a + m(1) + m(3), z + m(1) + m(3))
    }
    pub fn border_intrinsic(&mut self, b: BoxId) -> (f32, f32) {
        let s = self.b(b).style.clone();
        let mut bp = 0.0;
        for i in [1, 3] {
            bp += lp(&s.bx.padding[i], 0.0).max(0.0) + s.bo.w(i);
        }
        if self.b(b).kind == Kind::Table && s.text.collapse == BorderCollapse::Collapse {
            self.intrinsic(b);
            let w = self.b(b).border;
            bp = w[1] + w[3];
        }
        let bbox = s.bx.sizing == BoxSizing::BorderBox;
        // Sizes that do not depend on percentages.
        let fixed = |me: &mut Self, v: &Size<Lp>, max: bool| -> Option<(f32, f32)> {
            match v {
                Size::Lp(l) if !l.has_pct() => {
                    let v = lp(l, 0.0).max(0.0);
                    let v = if bbox { v.max(bp) } else { v + bp };
                    Some((v, v))
                }
                Size::MinContent => {
                    let a = me.intrinsic(b).0 + bp;
                    Some((a, a))
                }
                Size::MaxContent => {
                    let a = me.intrinsic(b).1 + bp;
                    Some((a, a))
                }
                Size::Lp(l) if max => {
                    let _ = l;
                    None
                }
                _ => None,
            }
        };
        let mut r = match fixed(self, &s.bx.width, false) {
            Some(r) => r,
            None => {
                let ratio_w = match (&s.bx.height, s.bx.ratio.ratio) {
                    (Size::Lp(h), Some(r)) if !h.has_pct() && is_auto(&s.bx.width) && !matches!(self.b(b).kind, Kind::Replaced(_)) => Some(lp(h, 0.0) * r + if bbox { 0.0 } else { bp }),
                    _ => None,
                };
                match ratio_w {
                    Some(w) => (w, w),
                    None => {
                        let (a, z) = self.intrinsic(b);
                        (a + bp, z + bp)
                    }
                }
            }
        };
        if let Some(m) = fixed(self, &s.bx.max[0], true) {
            r = (r.0.min(m.0), r.1.min(m.1));
        }
        if let Some(m) = fixed(self, &s.bx.min[0], false) {
            r = (r.0.max(m.0), r.1.max(m.1));
        }
        r
    }

    /// Collapsed top margin of `b`, and whether its margins collapse through it entirely.
    pub fn top_strut(&mut self, b: BoxId, cb_w: f32, floats: &mut bool) -> (Strut, bool) {
        let c = self.b(b).top_strut;
        if c.0 == cb_w && !*floats {
            return (c.1, c.2);
        }
        let seen0 = *floats;
        self.edges(b, cb_w);
        let bx = self.b(b);
        let mut st = Strut::of(bx.margin[0]);
        let mut through = false;
        if !bx.is_bfc() && bx.pad[0] == 0.0 && bx.border[0] == 0.0 {
            let s = bx.style.clone();
            let bottom_open = bx.pad[2] == 0.0 && bx.border[2] == 0.0;
            let inner_w = {
                let cs = Cs::new(cb_w, None);
                if is_auto(&s.bx.width) && is_auto(&s.bx.max[0]) && is_auto(&s.bx.min[0]) {
                    (cb_w - bx.margin[1] - bx.margin[3] - self.bp_w(b)).max(0.0)
                } else {
                    self.used_width(b, &cs) - self.bp_w(b)
                }
            };
            let mut all = true;
            if let Some(i) = &self.b(b).ifc {
                all = i.no_lines();
                if i.items.iter().any(|p| p.k == super::inline::PK::Float) {
                    *floats = true;
                }
            } else {
                for i in 0..self.b(b).kids.len() {
                    let k = self.b(b).kids[i];
                    if self.b(k).is_abs() {
                        continue;
                    }
                    if self.b(k).is_float() {
                        *floats = true;
                        continue;
                    }
                    if *floats && self.b(k).style.bx.clear != Clear::None {
                        all = false;
                        break;
                    }
                    let (ks, kt) = self.top_strut(k, inner_w, floats);
                    st = st.join(ks);
                    if !kt {
                        all = false;
                        break;
                    }
                }
            }
            if all && bottom_open {
                let zero_h = match &s.bx.height {
                    Size::Lp(l) => l.has_pct() || lp(l, 0.0) == 0.0,
                    _ => true,
                } && s.bx.ratio.ratio.is_none();
                let zero_min = match &s.bx.min[1] {
                    Size::Lp(l) => lp(l, 0.0) == 0.0,
                    _ => true,
                };
                let marker = self.b(b).marker != NO_BOX;
                if zero_h && zero_min && !marker {
                    through = true;
                    st = st.join(Strut::of(self.b(b).margin[2]));
                }
            }
        }
        if !seen0 {
            self.bm(b).top_strut = (cb_w, st, through);
        }
        (st, through)
    }

    /// Measure a box that establishes its own formatting context.
    pub fn measure(&mut self, b: BoxId, cs: &Cs) -> Sz {
        if let Some((_, z)) = self.b(b).sizes.iter().find(|(c, _)| c == cs) {
            return *z;
        }
        let old = std::mem::replace(&mut self.measuring, true);
        self.layout(b, cs, None);
        self.measuring = old;
        let x = self.b(b);
        let z = Sz { w: x.w, h: x.h, base: x.base, base_last: x.base_last };
        let sizes = &mut self.bm(b).sizes;
        if sizes.len() >= 6 {
            sizes.remove(0);
        }
        sizes.push((*cs, z));
        z
    }

    /// Lay out `b`. With `bfc`, a box that does not establish a formatting context takes part in
    /// the given one, with its border box at that position.
    pub fn layout(&mut self, b: BoxId, cs: &Cs, bfc: Option<Bfc>) {
        let own = bfc.is_none() || self.b(b).is_bfc();
        if own {
            if let Some((c, full)) = self.b(b).cache {
                if c == *cs && (full || self.measuring) {
                    return;
                }
            }
        }
        let skipped = std::mem::replace(&mut self.skipped, false);
        let indef = std::mem::replace(&mut self.indef_pct, false);
        self.edges(b, cs.cb_w);
        self.bm(b).base = f32::NAN;
        self.bm(b).base_last = f32::NAN;
        let kind = self.b(b).kind.clone();
        match kind {
            Kind::Replaced(_) => {
                let (w, h) = self.replaced_size(b, cs);
                let bx = self.bm(b);
                (bx.w, bx.h) = (w, h);
                bx.mb = Strut::of(bx.margin[2]);
                if matches!(bx.kind, Kind::Replaced(Rep::Checkbox(..) | Rep::Radio(..))) {
                    bx.base = h;
                    bx.base_last = h;
                } else if matches!(bx.kind, Kind::Replaced(Rep::Progress(_) | Rep::Meter(_))) {
                    let d = bx.style.font.size * 0.2;
                    bx.base = h - d;
                    bx.base_last = h - d;
                }
            }
            Kind::Table => self.layout_table(b, cs),
            Kind::Flex => self.layout_flex(b, cs),
            Kind::Grid => self.layout_grid(b, cs),
            _ => {
                if own {
                    let id = self.floats.len();
                    self.floats.push(Floats::default());
                    self.layout_block(b, cs, Bfc { id, x: 0.0, y: 0.0 }, true);
                    self.floats.truncate(id);
                } else {
                    self.layout_block(b, cs, bfc.unwrap(), false);
                }
            }
        }
        if own {
            let full = !self.skipped;
            self.bm(b).cache = Some((*cs, full));
        } else {
            self.bm(b).cache = None;
        }
        self.skipped |= skipped;
        self.bm(b).flags.dep_h = self.indef_pct;
        self.indef_pct |= indef;
    }

    /// Definite border-box height, if any.
    pub fn definite_h(&mut self, b: BoxId, cs: &Cs) -> Option<f32> {
        let bp = self.bp_h(b);
        if let Some(h) = cs.fix_h {
            return Some(h.max(bp));
        }
        if self.b(b).kind == Kind::Cell {
            // `height` on cells is a minimum handled by the table.
            return None;
        }
        let s = self.b(b).style.clone();
        let mut h = self.resolve_h(b, &s.bx.height, cs.cb_h, bp);
        if h.is_none() {
            if let Some(r) = s.bx.ratio.ratio {
                if !matches!(self.b(b).kind, Kind::Replaced(_)) {
                    let w = self.b(b).w;
                    let bw = self.bp_w(b);
                    h = Some(if s.bx.sizing == BoxSizing::BorderBox && !s.bx.ratio.auto { w / r } else { (w - bw).max(0.0) / r + bp });
                }
            }
        }
        h.map(|h| self.clamp_h(b, h, cs.cb_h, bp))
    }

    fn layout_block(&mut self, b: BoxId, cs: &Cs, bfc: Bfc, own: bool) {
        let w = self.used_width(b, cs);
        self.bm(b).w = w;
        let bp = self.bp_h(b);
        let bx = self.b(b);
        let s = bx.style.clone();
        let (x0, y0) = (bx.border[3] + bx.pad[3], bx.border[0] + bx.pad[0]);
        let cw = (w - self.bp_w(b)).max(0.0);
        let def = self.definite_h(b, cs);
        let mut cb_h = def.map(|h| (h - bp).max(0.0));
        if cb_h.is_none() && self.quirks && self.b(b).kind == Kind::Block && self.b(b).in_flow() && !self.b(b).flags.atomic {
            cb_h = cs.cb_h;
        }
        if self.b(b).flags.anon && !self.b(b).flags.pseudo && cb_h.is_none() && self.b(b).kind == Kind::Block {
            cb_h = cs.cb_h;
        }
        let mut content_h;
        let mut mb = Strut::of(self.b(b).margin[2]);
        let top_open = !own && self.b(b).pad[0] == 0.0 && self.b(b).border[0] == 0.0;
        let cols = self.columns(&s, cw);
        if self.b(b).ifc.is_some() {
            let r = self.layout_ifc(b, x0, y0, cw, cb_h, bfc);
            content_h = r.h;
            let bx = self.bm(b);
            bx.base = r.first;
            bx.base_last = r.last;
        } else if let Some((n, colw, gap)) = cols {
            content_h = self.layout_columns(b, x0, y0, n, colw, gap, cb_h, def.map(|h| (h - bp).max(0.0)));
        } else {
            let (y, pend, at_top) = self.layout_children(b, x0, y0, cw, cb_h, bfc, top_open);
            content_h = y - y0;
            let bottom_open = !own && self.b(b).pad[2] == 0.0 && self.b(b).border[2] == 0.0 && def.is_none();
            if bottom_open && !at_top {
                // The last child's margin sticks out, unless min-height separates them.
                let h = content_h + bp;
                if self.clamp_h(b, h, cs.cb_h, bp) <= h + EPS {
                    mb = mb.join(pend);
                }
            } else if !at_top {
                content_h += pend.sum();
            }
            content_h = content_h.max(0.0);
        }
        // Formatting contexts grow to contain their floats.
        if own {
            let fb = self.floats[bfc.id].bottom();
            if fb > f32::MIN {
                content_h = content_h.max(fb - y0);
            }
        }
        if self.b(b).flags.text_control {
            content_h = self.b(b).natural.1.unwrap_or(content_h);
        }
        if s.bx.contain.size {
            content_h = 0.0;
        }
        let auto = content_h + bp;
        let mut h = match def {
            Some(h) => h,
            None => self.clamp_h(b, auto, cs.cb_h, bp),
        };
        if def.is_some() && cs.fix_h.is_none() && s.bx.ratio.ratio.is_some() && is_auto(&s.bx.height) && s.bx.min[1] == Size::Auto && s.bx.overflow == [Overflow::Visible; 2] {
            // Automatic minimum of boxes with a preferred aspect ratio.
            h = h.max(self.clamp_h(b, auto, cs.cb_h, bp));
        }
        self.bm(b).h = h;
        // Vertically centred content (buttons, single-line inputs) and align-content.
        let free = h - bp - content_h;
        let shift = if self.b(b).flags.center && self.b(b).ifc.is_some() && self.b(b).flags.text_control {
            // Centre the line itself: text may be taller than the content box.
            let ih = self.b(b).ifc.as_ref().unwrap().lines.last().map_or(0.0, |l| l.y + l.h - y0);
            ((h - bp - ih) / 2.0).floor()
        } else if self.b(b).flags.center {
            (free / 2.0).max(0.0).floor()
        } else if own && free != 0.0 && self.b(b).kind == Kind::Block {
            match s.fl.align_content.v {
                Al::Center | Al::Around | Al::Evenly => {
                    if s.fl.align_content.safe || s.fl.align_content.v != Al::Center {
                        (free / 2.0).max(0.0)
                    } else {
                        free / 2.0
                    }
                }
                Al::End | Al::FlexEnd => {
                    if s.fl.align_content.safe {
                        free.max(0.0)
                    } else {
                        free
                    }
                }
                _ => 0.0,
            }
        } else {
            0.0
        };
        if shift != 0.0 {
            self.shift_content(b, shift);
        }
        self.bm(b).mb = mb;
        if own && self.b(b).scrolls() && self.b(b).style.bx.display == Display::InlineBlock {
            self.bm(b).base_last = f32::NAN;
        }
        self.place_marker(b, x0, y0, bfc);
    }

    /// Move everything inside `b` down by `dy`.
    pub fn shift_content(&mut self, b: BoxId, dy: f32) {
        let kids = std::mem::take(&mut self.bm(b).kids);
        for &k in &kids {
            self.bm(k).y += dy;
        }
        self.bm(b).kids = kids;
        if let Some(mut ifc) = self.bm(b).ifc.take() {
            for l in &mut ifc.lines {
                l.y += dy;
                l.base += dy;
            }
            for f in &mut ifc.frags {
                f.y += dy;
            }
            for c in ifc.box_ids() {
                self.bm(c).y += dy;
            }
            self.bm(b).ifc = Some(ifc);
        }
        let bx = self.bm(b);
        bx.base += dy;
        bx.base_last += dy;
        if bx.marker != NO_BOX {
            let m = bx.marker;
            self.bm(m).y += dy;
        }
    }

    /// Align an outside marker with the first line of its list item.
    fn place_marker(&mut self, b: BoxId, x0: f32, y0: f32, bfc: Bfc) {
        let m = self.b(b).marker;
        if m == NO_BOX {
            return;
        }
        let mut cs = Cs::new(1e6, None);
        cs.shrink = true;
        self.layout(m, &cs, None);
        let s = self.b(b).style.clone();
        let fm = self.fonts.metrics(&s.font);
        let lh = crate::style::line_height_px(&s.font, &fm);
        let base = self.b(b).base;
        let base = if base.is_nan() { y0 + ((lh - fm.ascent - fm.descent) / 2.0).floor() + fm.ascent } else { base };
        if self.b(b).base.is_nan() && self.b(b).h < lh && self.b(b).kids.is_empty() && self.b(b).ifc.is_none() && matches!(s.bx.height, Size::Auto) {
            let bp = self.bp_h(b);
            let bx = self.bm(b);
            bx.h = bx.h.max(lh + bp);
            bx.base = base;
            bx.base_last = base;
        }
        let bullet = matches!(self.b(m).kind, Kind::Replaced(Rep::Bullet(_)));
        let image = matches!(self.b(m).kind, Kind::Replaced(Rep::Image(_)));
        let (mw, mh) = (self.b(m).w, self.b(m).h);
        let mbase = if self.b(m).base.is_nan() { mh } else { self.b(m).base };
        let y = if bullet { base - ((fm.ascent * 2.0 / 3.0 + 1.0) / 2.0 + mh / 2.0).round().max(mh) + ((fm.ascent * 2.0 / 3.0 + 1.0) / 2.0 - mh / 2.0).max(0.0).round() * 0.0 } else { base - mbase };
        let y = if bullet { base - (3.0 * (fm.ascent - fm.ascent * 2.0 / 3.0) / 2.0).max(0.0) * 0.0 - ((fm.ascent * 0.68 - mh) / 2.0).floor() - mh } else { y };
        // Floats at the first line push the marker inwards.
        let (l, r) = self.floats.get(bfc.id).map_or((bfc.x + x0, bfc.x + self.b(b).w), |f| f.band(bfc.y + y0, bfc.y + y0 + 1.0, bfc.x + x0, bfc.x + self.b(b).w));
        let gap = if bullet { (s.font.size * 0.5).round().max(4.0) } else if image { 7.0 } else { 0.0 };
        let x = if s.text.direction == Direction::Rtl {
            r - bfc.x + gap - (self.b(b).w - (r - bfc.x)) * 0.0
        } else {
            l - bfc.x - gap - mw
        };
        let bx = self.bm(m);
        (bx.x, bx.y) = (x, y);
    }

    /// Lay out a float and place it no higher than `y` (relative to the box that owns `bfc`).
    pub fn place_float(&mut self, k: BoxId, x0: f32, cw: f32, y: f32, bfc: Bfc) {
        let st = self.b(k).style.clone();
        let rtl = self.b(self.b(k).parent).style.text.direction == Direction::Rtl;
        let left = match st.bx.float {
            Float::Right => false,
            Float::End => rtl,
            Float::Start => !rtl,
            _ => true,
        };
        let c = self.floats[bfc.id].clear(st.bx.clear);
        let y = y.max(c - bfc.y);
        let b = self.b(k);
        let m = b.margin;
        let (ow, oh) = (b.w + m[1] + m[3], b.h + m[0] + m[2]);
        let (fx, fy) = self.floats[bfc.id].place(left, ow, oh.max(0.0), bfc.y + y, bfc.x + x0, bfc.x + x0 + cw);
        self.place(k, fx - bfc.x + m[3], fy - bfc.y + m[0], cw, None);
    }

    /// Block-level children in normal flow. Returns the end position, the margin pending after the
    /// last child, and whether everything so far collapsed with the parent's top edge.
    #[allow(clippy::too_many_arguments)]
    fn layout_children(&mut self, b: BoxId, x0: f32, y0: f32, cw: f32, cb_h: Option<f32>, bfc: Bfc, top_open: bool) -> (f32, Strut, bool) {
        let kids = std::mem::take(&mut self.bm(b).kids);
        let bs = self.b(b).style.clone();
        let rtl = bs.text.direction == Direction::Rtl;
        let mut y = y0;
        let mut pend = Strut::default();
        let mut at_top = top_open;
        let (mut first, mut last) = (f32::NAN, f32::NAN);
        for &k in &kids {
            if self.b(k).is_abs() {
                let sy = if at_top { y } else { y + pend.sum() };
                let inl = self.b(k).style.bx.orig_inline;
                let bx = self.bm(k);
                bx.x = if rtl { x0 + cw } else { x0 };
                bx.y = sy;
                let _ = inl;
                continue;
            }
            if self.b(k).is_float() {
                let fy = if at_top { y } else { y + pend.sum() };
                let mut cs = Cs::new(cw, cb_h);
                cs.shrink = true;
                self.layout(k, &cs, None);
                self.place_float(k, x0, cw, fy, bfc);
                continue;
            }
            let mut seen = !self.floats[bfc.id].is_empty();
            let (ks, through) = self.top_strut(k, cw, &mut seen);
            let st = self.b(k).style.clone();
            let joined = pend.join(ks);
            let mut ky = if at_top { y } else { y + joined.sum() };
            let mut cleared = false;
            if st.bx.clear != Clear::None && !self.floats[bfc.id].is_empty() {
                let side = match (st.bx.clear, rtl) {
                    (Clear::Start, true) => Clear::Right,
                    (Clear::End, true) => Clear::Left,
                    (c, _) => c,
                };
                let c = self.floats[bfc.id].clear(side) - bfc.y;
                let hyp = y + joined.sum();
                if at_top {
                    ky = hyp;
                    at_top = false;
                }
                if c > hyp {
                    ky = c;
                    cleared = true;
                }
            }
            let mut cs = Cs::new(cw, cb_h);
            let bfc_child = self.b(k).is_bfc();
            let m = self.b(k).margin;
            let auto_w = is_auto(&st.bx.width) && self.b(k).kind != Kind::Table;
            let (mut lx, mut rx) = (x0, x0 + cw);
            if bfc_child && !self.floats[bfc.id].is_empty() {
                // Fit beside the floats, or move below them.
                let mut guess = 1.0;
                loop {
                    let (l, r) = self.floats[bfc.id].band(bfc.y + ky, bfc.y + ky + guess, bfc.x + x0, bfc.x + x0 + cw);
                    let (l, r) = (l - bfc.x, r - bfc.x);
                    let narrowed = l > x0 + EPS || r < x0 + cw - EPS;
                    let (ml, mr) = (if l > x0 + EPS { (m[3] - (l - x0)).max(0.0) } else { m[3] }, if r < x0 + cw - EPS { (m[1] - (x0 + cw - r)).max(0.0) } else { m[1] });
                    if auto_w && narrowed && !matches!(self.b(k).kind, Kind::Replaced(_)) {
                        let bp = self.bp_w(k);
                        let w = (r - l - ml - mr).max(bp);
                        cs.fix_w = Some(self.clamp_w(k, w, &cs, bp));
                    } else {
                        cs.fix_w = None;
                    }
                    self.layout(k, &cs, None);
                    let (w, h) = (self.b(k).w, self.b(k).h);
                    let too_wide = narrowed && w > r - l - ml.max(0.0) * 0.0 + EPS;
                    if !too_wide {
                        let (l2, r2) = self.floats[bfc.id].band(bfc.y + ky, bfc.y + ky + h.max(1.0), bfc.x + x0, bfc.x + x0 + cw);
                        if (l2 - bfc.x > l + EPS || r2 - bfc.x < r - EPS) && h > guess + EPS {
                            guess = h.max(1.0);
                            continue;
                        }
                        lx = l;
                        rx = r;
                        break;
                    }
                    match self.floats[bfc.id].next_bottom(bfc.y + ky) {
                        Some(nb) => {
                            ky = nb - bfc.y;
                            guess = 1.0;
                            cleared = true;
                        }
                        None => break,
                    }
                }
            } else if bfc_child {
                self.layout(k, &cs, None);
            } else {
                let kx = self.child_x(k, &st, &cs, x0, cw, rtl, &bs);
                self.layout(k, &cs, Some(Bfc { id: bfc.id, x: bfc.x + kx, y: bfc.y + ky }));
            }
            let kw = self.b(k).w;
            let narrowed = lx > x0 + EPS || rx < x0 + cw - EPS;
            let kx = if narrowed {
                let ml = if lx > x0 + EPS { (x0 + m[3]).max(lx) } else { x0 + m[3] };
                let mr = if rx < x0 + cw - EPS { (x0 + cw - m[1]).min(rx) } else { x0 + cw - m[1] };
                match (&st.bx.margin[3], &st.bx.margin[1]) {
                    (None, None) => ml + ((mr - ml - kw) / 2.0).max(0.0),
                    (None, _) => mr - kw,
                    _ if rtl => mr - kw,
                    _ => ml,
                }
            } else {
                self.align_x(&st, m, kw, x0, cw, rtl, &bs)
            };
            self.place(k, kx, ky, cw, cb_h);
            let kb = self.b(k);
            if first.is_nan() && !kb.base.is_nan() {
                first = ky + kb.base;
            }
            if !kb.base_last.is_nan() {
                last = ky + kb.base_last;
            }
            if through && !cleared {
                if !at_top {
                    pend = joined;
                }
                continue;
            }
            if through {
                // Cleared empty boxes: their own margins collapse, below the clearance.
                y = ky;
                pend = Strut::default();
                at_top = false;
                continue;
            }
            y = ky + kb.h;
            pend = kb.mb;
            at_top = false;
        }
        let bx = self.bm(b);
        bx.kids = kids;
        bx.base = first;
        bx.base_last = last;
        (y, pend, at_top)
    }

    /// Horizontal position a block child will get, computed before it is laid out.
    #[allow(clippy::too_many_arguments)]
    fn child_x(&mut self, k: BoxId, st: &Style, cs: &Cs, x0: f32, cw: f32, rtl: bool, bs: &Style) -> f32 {
        let w = self.used_width(k, cs);
        let m = self.b(k).margin;
        self.align_x(st, m, w, x0, cw, rtl, bs)
    }
    #[allow(clippy::too_many_arguments)]
    fn align_x(&self, st: &Style, m: [f32; 4], w: f32, x0: f32, cw: f32, rtl: bool, bs: &Style) -> f32 {
        let free = cw - w - m[1] - m[3];
        match (&st.bx.margin[3], &st.bx.margin[1]) {
            (None, None) if free > 0.0 => return x0 + free / 2.0,
            (None, Some(_)) if free > 0.0 => return x0 + free,
            (Some(_), None) if free > 0.0 => return x0 + m[3],
            (Some(_), Some(_)) | (None, _) | (_, None) => {}
        }
        match bs.text.align {
            TextAlign::WebkitCenter if free > 0.0 => x0 + m[3] + free / 2.0,
            TextAlign::WebkitRight => x0 + m[3] + free,
            TextAlign::WebkitLeft => x0 + m[3],
            _ => match st.fl.justify_self.v {
                Al::Center if free > 0.0 => x0 + m[3] + free / 2.0,
                Al::End | Al::Right => x0 + m[3] + free,
                _ if rtl => x0 + m[3] + free,
                _ => x0 + m[3],
            },
        }
    }

    // ---- multi-column ----

    fn columns(&self, s: &Style, cw: f32) -> Option<(usize, f32, f32)> {
        if s.bx.col_count.is_none() && s.bx.col_width.is_none() {
            return None;
        }
        let gap = s.fl.gap[1].as_ref().map_or(s.font.size, |g| lp(g, cw)).max(0.0);
        let by_w = |w: f32| (((cw + gap) / (w.max(1.0) + gap)).floor() as usize).max(1);
        let n = match (s.bx.col_count, s.bx.col_width) {
            (Some(n), None) => n.max(1) as usize,
            (None, Some(w)) => by_w(w),
            (Some(n), Some(w)) => by_w(w).min(n.max(1) as usize),
            _ => 1,
        };
        Some((n, ((cw - gap * (n - 1) as f32) / n as f32).max(0.0), gap))
    }

    /// Balanced columns. Content is only divided between block-level children (recursing into a
    /// single wrapper is not attempted), never inside them.
    #[allow(clippy::too_many_arguments)]
    fn layout_columns(&mut self, b: BoxId, x0: f32, y0: f32, n: usize, cw: f32, gap: f32, cb_h: Option<f32>, fixed: Option<f32>) -> f32 {
        let id = self.floats.len();
        self.floats.push(Floats::default());
        let (end, pend, _) = self.layout_children(b, x0, y0, cw, cb_h, Bfc { id, x: 0.0, y: 0.0 }, false);
        self.floats.truncate(id);
        let total = end - y0 + pend.sum();
        let kids: Vec<BoxId> = self.b(b).kids.iter().copied().filter(|&k| self.b(k).in_flow()).collect();
        if n <= 1 || kids.is_empty() {
            return total;
        }
        let spans: Vec<(f32, f32)> = kids.iter().map(|&k| (self.b(k).y, self.b(k).y + self.b(k).h)).collect();
        let used = |limit: f32| -> Option<Vec<usize>> {
            let mut cols = vec![0usize];
            let mut top = spans[0].0;
            for (i, s) in spans.iter().enumerate() {
                if s.1 - top > limit + 0.01 && i > *cols.last().unwrap() {
                    cols.push(i);
                    top = s.0;
                }
            }
            (cols.len() <= n).then_some(cols)
        };
        let (mut lo, mut hi) = (total / n as f32, total);
        if let Some(f) = fixed {
            hi = f.min(total).max(1.0);
            lo = lo.min(hi);
        }
        for _ in 0..20 {
            let mid = (lo + hi) / 2.0;
            if used(mid).is_some() {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let cols = used(hi).unwrap_or_else(|| vec![0]);
        let mut maxh = 0f32;
        for (c, &st) in cols.iter().enumerate() {
            let en = cols.get(c + 1).copied().unwrap_or(kids.len());
            let top = if c == 0 { y0 } else { spans[st].0 };
            for i in st..en {
                let bx = self.bm(kids[i]);
                bx.x += c as f32 * (cw + gap);
                bx.y += y0 - top;
                maxh = maxh.max(spans[i].1 - top);
            }
        }
        maxh
    }
}
