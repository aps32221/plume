//! Absolutely positioned boxes and overflow extents, both after normal flow.
use super::*;

pub fn has_transform(s: &Style) -> bool {
    let f = &s.fx;
    !f.transform.is_empty() || f.translate.is_some() || f.rotate.is_some() || f.scale.is_some()
}
/// Containing block for fixed-position descendants.
pub fn contains_fixed(s: &Style) -> bool {
    has_transform(s) || !s.fx.filter.is_empty() || !s.fx.backdrop.is_empty() || s.fx.perspective || s.bx.contain.layout || s.bx.contain.paint
}
pub fn contains_abs(s: &Style) -> bool {
    s.bx.position != Position::Static || contains_fixed(s)
}

#[derive(Clone, Copy)]
struct Cbs {
    abs: BoxId,
    fixed: BoxId,
}

impl Cx<'_> {
    /// Every box directly inside `b`, in tree order.
    pub fn all_kids(&self, b: BoxId) -> Vec<BoxId> {
        let bx = self.b(b);
        let mut v = Vec::new();
        if bx.marker != NO_BOX {
            v.push(bx.marker);
        }
        if let Some(i) = &bx.ifc {
            v.extend(i.box_ids());
        }
        v.extend(&bx.kids);
        v
    }

    pub fn layout_abspos(&mut self) {
        let root = self.root;
        self.abs_walk(root, 0.0, 0.0, Cbs { abs: NO_BOX, fixed: NO_BOX });
    }
    /// `px`/`py`: origin of the parent's border box in document coordinates.
    fn abs_walk(&mut self, b: BoxId, px: f32, py: f32, cbs: Cbs) {
        if self.b(b).is_abs() && b != self.root {
            self.layout_abs(b, px, py, cbs);
        }
        let bx = self.b(b);
        let (x, y) = (px + bx.x, py + bx.y);
        if bx.kids.is_empty() && bx.ifc.is_none() && bx.marker == NO_BOX {
            return;
        }
        let internal = matches!(bx.kind, Kind::Column | Kind::ColumnGroup);
        if internal {
            return;
        }
        let mut inner = cbs;
        if contains_abs(&bx.style) {
            inner.abs = b;
        }
        if contains_fixed(&bx.style) {
            inner.fixed = b;
        }
        // Plain text needs no walk.
        if let Some(i) = &bx.ifc {
            let v: Vec<BoxId> = i.box_ids().collect();
            for k in v {
                self.abs_walk(k, x, y, inner);
            }
        }
        for i in 0..self.b(b).kids.len() {
            let k = self.b(b).kids[i];
            self.abs_walk(k, x, y, inner);
        }
    }

    fn cb_rect(&self, cb: BoxId) -> Rect {
        if cb == NO_BOX {
            return Rect::new(0.0, 0.0, self.vw, self.vh);
        }
        let (x, y) = self.abs_pos(cb);
        self.b(cb).padding_rect().offset(x, y)
    }

    /// Containing block formed by an inline element: the bounds of its fragments.
    fn inline_cb(&self, b: BoxId, n: NodeId) -> Option<Rect> {
        let p = self.b(b).parent;
        // Find the block container holding the element's fragments: the parent or its siblings.
        let mut cands = vec![p];
        cands.extend(self.b(p).kids.iter().copied());
        let gp = self.b(p).parent;
        if gp != NO_BOX {
            cands.extend(self.b(gp).kids.iter().copied());
        }
        let mut r: Option<Rect> = None;
        for c in cands {
            let Some(ifc) = &self.b(c).ifc else { continue };
            let (ox, oy) = self.abs_pos(c);
            for f in &ifc.frags {
                if let inline::FK::Box { span, h, edges } = f.k {
                    let sp = &ifc.spans[span as usize];
                    if sp.node == n {
                        let w = sp.style.bo.widths();
                        let mut q = Rect::new(f.x + ox, f.y + oy, f.w, h);
                        q = q.inset(&[w[0], if edges & 2 != 0 { w[1] } else { 0.0 }, w[2], if edges & 1 != 0 { w[3] } else { 0.0 }]);
                        r = Some(r.map_or(q, |r| r.union(&q)));
                    }
                }
            }
            if r.is_some() {
                break;
            }
        }
        r
    }

    fn layout_abs(&mut self, b: BoxId, px: f32, py: f32, cbs: Cbs) {
        let s = self.b(b).style.clone();
        let fixed = s.bx.position == Position::Fixed;
        let mut cb = self.cb_rect(if fixed { cbs.fixed } else { cbs.abs });
        if self.b(b).flags.inline_cb {
            if let Some(&(_, n)) = self.inline_cbs.iter().find(|c| c.0 == b) {
                if let Some(r) = self.inline_cb(b, n) {
                    cb = r;
                }
            }
        }
        let gp = self.b(b).parent;
        let mut area = None;
        if gp != NO_BOX && self.b(gp).kind == Kind::Grid && gp == if fixed { cbs.fixed } else { cbs.abs } {
            if let Some(r) = self.grid_areas.get(&b) {
                cb = r.offset(px, py);
                area = Some(cb);
            }
        }
        self.edges(b, cb.w);
        let m = self.b(b).margin;
        let (bpw, bph) = (self.bp_w(b), self.bp_h(b));
        let parent = self.b(b).parent;
        let (sx, sy) = (px + self.b(b).x, py + self.b(b).y);
        let i = &s.bx.inset;
        let h = |l: &Option<Lp>, base: f32| l.as_ref().map(|l| lp(l, base));
        let (t, r, bo, l) = (h(&i[0], cb.h), h(&i[1], cb.w), h(&i[2], cb.h), h(&i[3], cb.w));
        let prtl = parent != NO_BOX && self.b(parent).style.text.direction == Direction::Rtl;
        let pkind = if parent != NO_BOX { self.b(parent).kind.clone() } else { Kind::Block };
        let replaced = matches!(self.b(b).kind, Kind::Replaced(_));
        let table = self.b(b).kind == Kind::Table;
        let mut cs = Cs::new(cb.w, Some(cb.h));
        cs.shrink = true;
        if !replaced {
            if matches!(s.bx.width, Size::Auto) && s.bx.ratio.ratio.is_none_or(|_| matches!(s.bx.height, Size::Auto)) {
                let avail = match (l, r) {
                    (Some(l), Some(r)) => cb.w - l - r,
                    (Some(l), None) => cb.w - l,
                    (None, Some(r)) => cb.w - r,
                    _ if matches!(pkind, Kind::Flex | Kind::Grid) => cb.w,
                    _ if prtl => sx - cb.x,
                    _ => cb.right() - sx,
                } - m[1] - m[3];
                let w = if l.is_some() && r.is_some() && !table {
                    avail
                } else {
                    let (a, z) = self.intrinsic(b);
                    (avail - bpw).min(z).max(a) + bpw
                };
                cs.fix_w = Some(self.clamp_w(b, w.max(bpw), &cs, bpw));
            }
            if matches!(s.bx.height, Size::Auto) && t.is_some() && bo.is_some() && !table && s.bx.ratio.ratio.is_none() {
                let v = cb.h - t.unwrap() - bo.unwrap() - m[0] - m[2];
                cs.fix_h = Some(self.clamp_h(b, v.max(bph), Some(cb.h), bph));
            }
        }
        self.layout(b, &cs, None);
        let (w, hh) = (self.b(b).w, self.b(b).h);
        let auto = |i: usize| s.bx.margin[i].is_none();
        // Static position inside flex and grid containers follows their alignment.
        let (mut stx, mut sty) = (if prtl && pkind == Kind::Block { sx - w - m[1] } else { sx + m[3] }, sy + m[0]);
        if matches!(pkind, Kind::Flex | Kind::Grid) {
            let ps = self.b(parent).style.clone();
            let c = area.unwrap_or_else(|| self.b(parent).content_rect().offset(px, py));
            let (fx, fy) = (c.w - w - m[1] - m[3], c.h - hh - m[0] - m[2]);
            let (jh, jv) = if pkind == Kind::Flex {
                let row = matches!(ps.fl.direction, FlexDirection::Row | FlexDirection::RowReverse);
                let rev = matches!(ps.fl.direction, FlexDirection::RowReverse | FlexDirection::ColumnReverse);
                let j = match ps.fl.justify_content.v {
                    Al::Center | Al::Around | Al::Evenly => 0.5,
                    Al::End | Al::Right => 1.0,
                    Al::Start | Al::Left => 0.0,
                    Al::FlexEnd => !rev as u8 as f32,
                    _ => rev as u8 as f32,
                };
                let wr = ps.fl.wrap == FlexWrap::WrapReverse;
                let a = match Self::self_align(s.fl.align_self, ps.fl.align_items).v {
                    Al::Center => 0.5,
                    Al::End | Al::SelfEnd => 1.0,
                    Al::FlexEnd => !wr as u8 as f32,
                    Al::FlexStart | Al::Normal | Al::Stretch => wr as u8 as f32,
                    _ => 0.0,
                };
                let j = if row && prtl { 1.0 - j } else { j };
                if row { (j, a) } else { (if prtl { 1.0 - a } else { a }, j) }
            } else {
                let f = |a: Al| match a {
                    Al::Center => 0.5,
                    Al::End | Al::FlexEnd | Al::SelfEnd | Al::Right => 1.0,
                    _ => 0.0,
                };
                let j = f(Self::self_align(s.fl.justify_self, ps.fl.justify_items).v);
                (if prtl { 1.0 - j } else { j }, f(Self::self_align(s.fl.align_self, ps.fl.align_items).v))
            };
            stx = c.x + m[3] + fx * jh;
            sty = c.y + m[0] + fy * jv;
        }
        let rtl_cb = {
            let c = if fixed { cbs.fixed } else { cbs.abs };
            c != NO_BOX && self.b(c).style.text.direction == Direction::Rtl
        };
        let x = match (l, r) {
            (Some(l), Some(r)) => {
                let free = cb.w - l - r - w - m[1] - m[3];
                cb.x + l + match (auto(3), auto(1)) {
                    (true, true) if free >= 0.0 => free / 2.0,
                    (true, true) => if rtl_cb { free } else { 0.0 },
                    (true, false) => free,
                    (false, true) => m[3],
                    _ if rtl_cb => m[3] + free,
                    _ => match s.fl.justify_self.v {
                        Al::Center => m[3] + free / 2.0,
                        Al::End => m[3] + free,
                        _ => m[3],
                    },
                }
            }
            (Some(l), None) => cb.x + l + m[3],
            (None, Some(r)) => cb.right() - r - m[1] - w,
            _ => stx,
        };
        let y = match (t, bo) {
            (Some(t), Some(b)) => {
                let free = cb.h - t - b - hh - m[0] - m[2];
                cb.y + t + match (auto(0), auto(2)) {
                    (true, true) => free / 2.0,
                    (true, false) => free,
                    (false, true) => m[0],
                    _ => match s.fl.align_self.v {
                        Al::Center => m[0] + free / 2.0,
                        Al::End => m[0] + free,
                        _ => m[0],
                    },
                }
            }
            (Some(t), None) => cb.y + t + m[0],
            (None, Some(b)) => cb.bottom() - b - m[2] - hh,
            _ => sty,
        };
        let bx = self.bm(b);
        bx.x = x - px;
        bx.y = y - py;
    }

    // ---- overflow ----

    pub fn overflow_pass(&mut self) {
        let r = self.root;
        self.ovf(r);
    }
    /// Computes `ov` and `scroll`. Returns the extents of absolutely and fixed positioned
    /// descendants that are not contained by `b`, in its coordinates.
    fn ovf(&mut self, b: BoxId) -> (Option<Rect>, Option<Rect>) {
        let add = |a: &mut Option<Rect>, r: Rect| *a = Some(a.map_or(r, |x| x.union(&r)));
        let s = self.b(b).style.clone();
        let own = self.b(b).rect();
        let mut vis = own;
        for sh in s.fx.shadow.iter().filter(|s| !s.inset) {
            let e = sh.blur + sh.spread;
            vis = vis.union(&own.offset(sh.x, sh.y).inflate(e, e, e, e));
        }
        if s.bo.outline_style.0 != BorderStyle::None || s.bo.outline_style.1 {
            let e = s.bo.outline_width + s.bo.outline_offset.max(0.0) + 1.0;
            vis = vis.union(&own.inflate(e, e, e, e));
        }
        if matches!(self.b(b).kind, Kind::Replaced(Rep::Svg(_))) && s.bx.overflow == [Overflow::Visible; 2] {
            // How far the graphics reach is not known here.
            vis = vis.inflate(1e4, 1e4, 1e4, 1e4);
        }
        let mut content: Option<Rect> = None;
        let mut scroll: Option<Rect> = None;
        let (mut ea, mut ef) = (None, None);
        if let Some(ifc) = &self.b(b).ifc {
            for l in &ifc.lines {
                if l.w > 0.0 {
                    let r = Rect::new(l.x, l.y, l.w, l.h);
                    add(&mut content, r);
                    add(&mut scroll, r);
                }
            }
            let mut ink: Option<Rect> = None;
            for f in &ifc.frags {
                match f.k {
                    inline::FK::Text { piece, .. } => {
                        let sp = &ifc.spans[ifc.items[piece as usize].span as usize];
                        let e = sp.style.font.size;
                        let sh = sp.style.text.shadow.iter().map(|s| s.x.abs().max(s.y.abs()) + s.blur * 1.5).fold(0.0, f32::max);
                        add(&mut ink, Rect::new(f.x, f.y - sp.m.ascent, f.w, sp.m.ascent + sp.m.descent).inflate(sh + e * 0.2, sh + e * 0.4, sh + e * 0.2, sh + e * 0.4));
                    }
                    inline::FK::Extra(_) => add(&mut ink, Rect::new(f.x, f.y - 20.0, f.w, 30.0)),
                    inline::FK::Box { span, h, .. } => {
                        let s = &ifc.spans[span as usize].style;
                        let mut e = if s.bo.outline_style.0 != BorderStyle::None || s.bo.outline_style.1 { s.bo.outline_width + s.bo.outline_offset.max(0.0) + 1.0 } else { 0.0 };
                        for sh in s.fx.shadow.iter() {
                            e = e.max(sh.blur + sh.spread + sh.x.abs().max(sh.y.abs()));
                        }
                        add(&mut ink, Rect::new(f.x, f.y, f.w, h).inflate(e, e, e, e));
                    }
                    _ => {}
                }
            }
            if let Some(i) = ink {
                add(&mut content, i);
            }
        }
        let clips = self.b(b).clips();
        let kids = self.all_kids(b);
        for k in kids {
            if matches!(self.b(k).kind, Kind::Column | Kind::ColumnGroup) {
                continue;
            }
            let (ka, kf) = self.ovf(k);
            let kb = self.b(k);
            let (dx, dy) = (kb.x, kb.y);
            let mut o = kb.ov;
            let mut lay = kb.rect();
            if !kb.clips() {
                // Scrollable overflow follows descendants, not ink; `scroll` holds their extent.
                lay.w = lay.w.max(kb.scroll.0 + kb.border[3]);
                lay.h = lay.h.max(kb.scroll.1 + kb.border[0]);
            }
            let ks = kb.style.clone();
            if has_transform(&ks) {
                let m = crate::paint::box_transform(&ks, &self.b(k).rect());
                o = m.bounds(&o);
                lay = m.bounds(&lay);
            }
            for f in ks.fx.filter.iter() {
                if let Filter::Blur(r) = f {
                    o = o.inflate(r * 3.0, r * 3.0, r * 3.0, r * 3.0);
                }
                if let Filter::DropShadow(x, y, r, _) = f {
                    o = o.union(&o.offset(*x, *y).inflate(r * 3.0, r * 3.0, r * 3.0, r * 3.0));
                }
            }
            let kb = self.b(k);
            let (o, mut lay) = (o.offset(dx, dy), lay.offset(dx, dy));
            if kb.in_flow() {
                lay.h += kb.margin[2].max(0.0);
                lay.w += kb.margin[1].max(0.0);
            }
            if kb.is_abs() {
                add(if ks.bx.position == Position::Fixed { &mut ef } else { &mut ea }, o);
                if ks.bx.position == Position::Absolute {
                    // Remember layout extents through `ov`; ink overflow is negligible here.
                }
            } else {
                add(&mut content, o);
                if lay.x + lay.w > 0.0 && lay.y + lay.h > 0.0 && !lay.is_empty() {
                    add(&mut scroll, lay);
                }
            }
            if let Some(r) = ka {
                add(&mut ea, r.offset(dx, dy));
            }
            if let Some(r) = kf {
                add(&mut ef, r.offset(dx, dy));
            }
        }
        if contains_abs(&s) || b == self.root {
            if let Some(r) = ea.take() {
                add(&mut content, r);
                add(&mut scroll, r);
            }
        }
        if contains_fixed(&s) {
            if let Some(r) = ef.take() {
                add(&mut content, r);
                add(&mut scroll, r);
            }
        }
        if !clips || b == self.root {
            if let Some(c) = content {
                vis = vis.union(&c);
            }
        } else if s.bx.overflow.contains(&Overflow::Visible) {
            if let Some(c) = content {
                vis = vis.union(&c);
            }
        }
        for e in [ea, ef].iter().flatten() {
            vis = vis.union(e);
        }
        let bx = self.bm(b);
        let p = bx.padding_rect();
        let mut sc = (p.w, p.h);
        if let Some(c) = scroll {
            let pad = if clips || bx.flags.root { (bx.pad[1], bx.pad[2]) } else { (0.0, 0.0) };
            sc = (sc.0.max(c.right() - p.x + pad.0 * (c.right() > p.right() - bx.pad[1]) as u8 as f32), sc.1.max(c.bottom() - p.y + pad.1 * (c.bottom() > p.bottom() - bx.pad[2]) as u8 as f32));
        }
        bx.scroll = sc;
        bx.ov = vis;
        (ea, ef)
    }
}
