//! Flexible box layout (css-flexbox-1 §9).
use super::*;

const EPS: f32 = 1.0 / 64.0;

struct Item {
    b: BoxId,
    /// Border-box sizes along the main axis.
    base: f32,
    hyp: f32,
    min: f32,
    max: f32,
    size: f32,
    frozen: bool,
    grow: f32,
    shrink: f32,
    /// Border + padding on the main axis.
    bp: f32,
    /// Main margins (start+end) and cross margins, with auto as zero.
    mm: f32,
    cm: f32,
    cross: f32,
    base_off: f32,
    align: Al,
    stretch: bool,
    main_pos: f32,
    cross_pos: f32,
    cs: Cs,
}

/// Offsets for distributing free space: (before the first item, extra between items).
pub fn distribute(al: Align, free: f32, n: usize, stretch_like_start: bool) -> (f32, f32) {
    let _ = stretch_like_start;
    let nf = n as f32;
    match al.v {
        Al::End | Al::FlexEnd | Al::SelfEnd | Al::Right => (if al.safe { free.max(0.0) } else { free }, 0.0),
        Al::Center => (if al.safe { free.max(0.0) / 2.0 } else { free / 2.0 }, 0.0),
        Al::Between if free > 0.0 && n > 1 => (0.0, free / (nf - 1.0)),
        Al::Around if free > 0.0 => (free / nf / 2.0, free / nf),
        Al::Evenly if free > 0.0 => (free / (nf + 1.0), free / (nf + 1.0)),
        _ => (0.0, 0.0),
    }
}

impl Cx<'_> {
    fn sort_by_order(&mut self, b: BoxId) -> Vec<BoxId> {
        let mut kids = std::mem::take(&mut self.bm(b).kids);
        if kids.iter().any(|&k| self.b(k).style.fl.order != 0) {
            kids.sort_by_key(|&k| self.b(k).style.fl.order);
        }
        let items = kids.iter().copied().filter(|&k| !self.b(k).is_abs()).collect();
        self.bm(b).kids = kids;
        items
    }
    pub fn items_in_order(&mut self, b: BoxId) -> Vec<BoxId> {
        self.sort_by_order(b)
    }
    /// `align-self` / `justify-self` with `auto` resolved.
    pub fn self_align(own: Align, items: Align) -> Align {
        if own.v == Al::Auto {
            items
        } else {
            own
        }
    }
    /// After sizing a child with `from`, give it the final constraints `to`, avoiding a second
    /// layout when only the height changes and nothing inside depends on it.
    pub fn relayout(&mut self, k: BoxId, from: &Cs, to: &Cs) {
        let b = self.b(k);
        let simple = b.kind == Kind::Block && !b.flags.dep_h && !b.flags.center && !b.flags.text_control && matches!(b.style.fl.align_content.v, Al::Normal | Al::Start | Al::Stretch);
        if simple && from.fix_w == to.fix_w && from.cb_w == to.cb_w && from.shrink == to.shrink && to.fix_h.is_some() && from.fix_h.is_none() {
            self.layout(k, from, None);
            let bp = self.bp_h(k);
            if !self.b(k).flags.dep_h {
                let b = self.bm(k);
                b.h = to.fix_h.unwrap().max(bp);
                b.cache = b.cache.map(|c| (*to, c.1));
                return;
            }
        }
        self.layout(k, to, None);
    }

    pub fn layout_flex(&mut self, b: BoxId, cs: &Cs) {
        let w = self.used_width_pub(b, cs);
        self.bm(b).w = w;
        let s = self.b(b).style.clone();
        let bp = self.bp_h(b);
        let bx = self.b(b);
        let (x0, y0) = (bx.border[3] + bx.pad[3], bx.border[0] + bx.pad[0]);
        let cw = (w - self.bp_w(b)).max(0.0);
        let def_h = self.definite_h(b, cs).map(|h| (h - bp).max(0.0));
        let fl = s.fl.clone();
        let row = matches!(fl.direction, FlexDirection::Row | FlexDirection::RowReverse);
        let rtl = s.text.direction == Direction::Rtl;
        let main_rev = matches!(fl.direction, FlexDirection::RowReverse | FlexDirection::ColumnReverse) != (row && rtl);
        let cross_rev = (fl.wrap == FlexWrap::WrapReverse) != (!row && rtl);
        let wrap = fl.wrap != FlexWrap::Nowrap;
        let gap_v = |i: usize, base: Option<f32>| fl.gap[i].as_ref().map_or(0.0, |g| g.resolve_opt(base).unwrap_or(0.0)).max(0.0);
        let (gm, gc) = if row { (gap_v(1, Some(cw)), gap_v(0, def_h)) } else { (gap_v(0, def_h), gap_v(1, Some(cw))) };
        let ids = self.sort_by_order(b);
        for i in 0..self.b(b).kids.len() {
            let k = self.b(b).kids[i];
            if self.b(k).is_abs() {
                let k = self.bm(k);
                (k.x, k.y) = (x0, y0);
            }
        }
        let cont_main = if row { Some(cw) } else { def_h };
        let cont_cross = if row { def_h } else { Some(cw) };
        let single = !wrap;
        let mut items: Vec<Item> = Vec::with_capacity(ids.len());
        for k in ids {
            self.edges(k, cw);
            let it = self.flex_item(k, &fl, row, cw, cont_main, cont_cross, single);
            items.push(it);
        }
        // Container main size.
        let main = match cont_main {
            Some(m) => m,
            None => {
                let sum: f32 = items.iter().map(|i| i.hyp + i.mm).sum::<f32>() + gm * items.len().saturating_sub(1) as f32;
                let h = self.clamp_h(b, sum + bp, cs.cb_h, bp);
                h - bp
            }
        };
        // Lines.
        let limit = if row || cont_main.is_some() {
            main
        } else {
            // Auto-height columns wrap only at a max-height.
            let h = self.clamp_h(b, f32::MAX / 4.0, cs.cb_h, bp);
            h - bp
        };
        let mut lines: Vec<(usize, usize)> = vec![];
        let mut st = 0;
        let mut acc = 0.0;
        for i in 0..items.len() {
            let o = items[i].hyp + items[i].mm;
            if wrap && i > st && acc + gm + o > limit + EPS {
                lines.push((st, i));
                st = i;
                acc = 0.0;
            }
            acc += o + if i > st { gm } else { 0.0 };
        }
        if st < items.len() {
            lines.push((st, items.len()));
        }
        let main = if !row && cont_main.is_none() && wrap {
            let longest = lines.iter().map(|&(a, z)| items[a..z].iter().map(|i| i.hyp + i.mm).sum::<f32>() + gm * (z - a - 1) as f32).fold(0.0, f32::max);
            self.clamp_h(b, longest + bp, cs.cb_h, bp) - bp
        } else {
            main
        };
        for &(a, z) in &lines {
            resolve_flex(&mut items[a..z], main - gm * (z - a - 1) as f32);
        }
        // Cross sizes.
        for it in &mut items {
            let mut c = Cs::new(cw, def_h);
            if row {
                c.fix_w = Some(it.size);
                let z = self.measure(it.b, &c);
                it.cross = z.h;
                it.base_off = z.base;
            } else {
                c.fix_h = Some(it.size);
                c.shrink = true;
                if it.stretch && single {
                    let m = it.cm;
                    let bpw = self.bp_w(it.b);
                    let w = self.clamp_w(it.b, (cw - m).max(bpw), &c, bpw);
                    c.fix_w = Some(w);
                    it.cross = w;
                } else {
                    it.cross = self.used_width_pub(it.b, &c);
                }
            }
            it.cs = c;
        }
        // Line cross sizes and baselines.
        let mut lc: Vec<(f32, f32)> = vec![];
        for &(a, z) in &lines {
            let (mut size, mut asc, mut desc) = (0f32, 0f32, 0f32);
            for it in &mut items[a..z] {
                let m = self.b(it.b).margin;
                if row && matches!(it.align, Al::Baseline | Al::LastBaseline) && !self.cross_auto(it.b, row) {
                    if it.base_off.is_nan() {
                        it.base_off = it.cross;
                    }
                    asc = asc.max(m[0] + it.base_off);
                    desc = desc.max(it.cross - it.base_off + m[2]);
                } else {
                    size = size.max(it.cross + it.cm);
                }
            }
            lc.push((size.max(asc + desc), asc));
        }
        if single && lc.len() == 1 {
            if let Some(c) = cont_cross {
                lc[0].0 = c;
            } else {
                lc[0].0 = self.clamp_h(b, lc[0].0 + bp, cs.cb_h, bp) - bp;
            }
        }
        let total: f32 = lc.iter().map(|l| l.0).sum::<f32>() + gc * lc.len().saturating_sub(1) as f32;
        let cross = match cont_cross {
            Some(c) => c,
            None => self.clamp_h(b, total + bp, cs.cb_h, bp) - bp,
        };
        // align-content
        let mut free = cross - total;
        let mut ac = fl.align_content;
        if ac.v == Al::Normal {
            ac.v = Al::Stretch;
        }
        if wrap && ac.v == Al::Stretch && free > 0.0 && !lc.is_empty() {
            let add = free / lc.len() as f32;
            for l in &mut lc {
                l.0 += add;
            }
            free = 0.0;
        }
        // `start`/`end` are physical-ish, `flex-*` follow wrap-reverse.
        if cross_rev {
            ac.v = match ac.v {
                Al::Start => Al::End,
                Al::End => Al::Start,
                v => v,
            };
        }
        let (off, extra) = if wrap { distribute(ac, free, lc.len(), true) } else { (0.0, 0.0) };
        let mut cpos = off;
        for (li, &(a, z)) in lines.iter().enumerate() {
            let (lsize, lasc) = lc[li];
            // Main axis alignment.
            let used: f32 = items[a..z].iter().map(|i| i.size + i.mm).sum::<f32>() + gm * (z - a - 1) as f32;
            let mut free = main - used;
            let autos: usize = items[a..z].iter().map(|i| self.main_autos(i.b, row)).sum();
            let per_auto = if autos > 0 && free > 0.0 { free / autos as f32 } else { 0.0 };
            if per_auto > 0.0 {
                free = 0.0;
            }
            let mut jc = fl.justify_content;
            jc.v = match jc.v {
                Al::Start if main_rev => Al::End,
                Al::End if main_rev => Al::Start,
                Al::Left if row && main_rev => Al::End,
                Al::Right if row && !main_rev => Al::End,
                Al::Left | Al::Right => {
                    if main_rev && !row {
                        Al::End
                    } else {
                        Al::Start
                    }
                }
                v => v,
            };
            let (o, ex) = distribute(jc, free, z - a, false);
            let mut p = o;
            for it in &mut items[a..z] {
                let m = self.b(it.b).margin;
                let st = self.b(it.b).style.clone();
                // Margin at the main-start side.
                let (si, ei) = match (row, main_rev) {
                    (true, false) => (3, 1),
                    (true, true) => (1, 3),
                    (false, false) => (0, 2),
                    (false, true) => (2, 0),
                };
                let ms = if st.bx.margin[si].is_none() { per_auto } else { m[si] };
                let me = if st.bx.margin[ei].is_none() { per_auto } else { m[ei] };
                p += ms;
                it.main_pos = if main_rev { main - p - it.size } else { p };
                p += it.size + me + gm + ex;
                // Cross axis.
                let (cs_i, ce_i) = if row { (0, 2) } else { (3, 1) };
                let (a0, a1) = (st.bx.margin[cs_i].is_none(), st.bx.margin[ce_i].is_none());
                if it.stretch && !a0 && !a1 {
                    let inner = (lsize - it.cm).max(0.0);
                    if row {
                        let bph = self.bp_h(it.b);
                        let h = self.clamp_h(it.b, inner, def_h, bph);
                        it.cs.fix_h = Some(h);
                        it.cross = h;
                    } else {
                        let bpw = self.bp_w(it.b);
                        let w = self.clamp_w(it.b, inner, &it.cs, bpw);
                        it.cs.fix_w = Some(w);
                        it.cross = w;
                    }
                }
                let free = lsize - it.cross - it.cm;
                let (mt, mb) = (m[cs_i], m[ce_i]);
                // Offset of the border box from the physical top/left of the line.
                let safe = Self::self_align(st.fl.align_self, fl.align_items).safe;
                let f = |v: f32| if safe { v.max(0.0) } else { v };
                it.cross_pos = if a0 || a1 {
                    let fr = free.max(0.0);
                    match (a0, a1) {
                        (true, true) => mt + fr / 2.0,
                        (true, false) => mt + fr,
                        _ => mt,
                    }
                } else {
                    let at_end = match it.align {
                        Al::End | Al::SelfEnd => !row && rtl == false || row,
                        Al::FlexEnd => !cross_rev,
                        Al::Start | Al::SelfStart => !row && rtl,
                        Al::FlexStart | Al::Stretch | Al::Normal => cross_rev,
                        _ => false,
                    };
                    match it.align {
                        Al::Center => mt + f(free / 2.0),
                        Al::Baseline | Al::LastBaseline if row => lasc - it.base_off,
                        Al::End | Al::SelfEnd if !row && rtl => mt,
                        _ if at_end => mt + f(free),
                        _ => mt,
                    }
                };
                let line_top = if cross_rev { cross - cpos - lsize } else { cpos };
                it.cross_pos += line_top;
                let _ = mb;
            }
            cpos += lsize + gc + extra;
        }
        // Final sizes and positions.
        let h = if row { cross } else { main } + bp;
        self.bm(b).h = match self.definite_h(b, cs) {
            Some(h) => h,
            None => h,
        };
        self.bm(b).mb = Strut::of(self.b(b).margin[2]);
        for it in &items {
            let (x, y) = if row { (it.main_pos, it.cross_pos) } else { (it.cross_pos, it.main_pos) };
            if self.measuring {
                self.skipped = true;
            } else {
                let mut from = it.cs;
                if row {
                    from.fix_h = None;
                }
                let to = it.cs;
                if from == to {
                    self.layout(it.b, &to, None);
                } else {
                    self.relayout(it.b, &from, &to);
                }
            }
            self.place(it.b, x0 + x, y0 + y, cw, def_h);
        }
        // Container baseline.
        if let Some(&(a, z)) = lines.first() {
            let line = &items[a..z];
            let pick = line.iter().find(|i| row && matches!(i.align, Al::Baseline)).unwrap_or(&line[0]);
            let bs = if pick.base_off.is_nan() || !row {
                let bb = self.measure_base(pick);
                if bb.is_nan() {
                    pick.cross_or_main(row)
                } else {
                    bb
                }
            } else {
                pick.base_off
            };
            let top = if row { pick.cross_pos } else { pick.main_pos };
            let v = y0 + top + bs;
            let bx = self.bm(b);
            bx.base = v;
            bx.base_last = v;
        }
    }
    fn measure_base(&mut self, it: &Item) -> f32 {
        let c = it.cs;
        self.measure(it.b, &c).base
    }
    fn main_autos(&self, k: BoxId, row: bool) -> usize {
        let m = &self.b(k).style.bx.margin;
        let (a, z) = if row { (3, 1) } else { (0, 2) };
        m[a].is_none() as usize + m[z].is_none() as usize
    }
    fn cross_auto(&self, k: BoxId, row: bool) -> bool {
        self.main_autos(k, !row) > 0
    }

    #[allow(clippy::too_many_arguments)]
    fn flex_item(&mut self, k: BoxId, fl: &FlexS, row: bool, cw: f32, main: Option<f32>, cross: Option<f32>, single: bool) -> Item {
        let s = self.b(k).style.clone();
        let m = self.b(k).margin;
        let (bpm, bpc) = if row { (self.bp_w(k), self.bp_h(k)) } else { (self.bp_h(k), self.bp_w(k)) };
        let (mm, cm) = if row { (m[1] + m[3], m[0] + m[2]) } else { (m[0] + m[2], m[1] + m[3]) };
        let align = {
            let a = Self::self_align(s.fl.align_self, fl.align_items).v;
            if a == Al::Normal {
                Al::Stretch
            } else {
                a
            }
        };
        let cross_size = if row { &s.bx.height } else { &s.bx.width };
        let stretch = align == Al::Stretch && matches!(cross_size, Size::Auto) && !self.cross_auto(k, row);
        let replaced = matches!(self.b(k).kind, Kind::Replaced(_));
        let cb_h = if row { cross } else { main };
        let mut cs = Cs::new(cw, cb_h);
        cs.shrink = true;
        // Definite cross size known up front (for aspect ratios and column text wrapping).
        let cross_def: Option<f32> = if row {
            match self.resolve_h(k, &s.bx.height, cross, bpc) {
                Some(h) => Some(self.clamp_h(k, h, cross, bpc)),
                None if stretch && single => cross.map(|c| (c - cm).max(bpc)),
                None => None,
            }
        } else {
            match self.resolve_w(k, &s.bx.width, &cs, bpc) {
                Some(w) => Some(self.clamp_w(k, w, &cs, bpc)),
                None if stretch && single => Some(self.clamp_w(k, (cw - cm).max(bpc), &cs, bpc)),
                None => None,
            }
        };
        let bbox = s.bx.sizing == BoxSizing::BorderBox;
        let ratio = s.bx.ratio.ratio.filter(|_| !s.bx.ratio.auto || !replaced).or(match (&self.b(k).kind, self.b(k).natural) {
            (Kind::Replaced(Rep::Image(_) | Rep::Svg(_) | Rep::Video(..) | Rep::Plain), (w, h, r)) => r.or(match (w, h) {
                (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some(w / h),
                _ => None,
            }),
            _ => None,
        });
        // Content-based main size (border box).
        let content_size = |me: &mut Self, min: bool| -> f32 {
            if let (Some(r), Some(c)) = (ratio, cross_def) {
                let inner = (c - bpc).max(0.0);
                let v = if row { inner * r } else { inner / r } + bpm;
                if replaced || !min {
                    return v;
                }
            }
            if row {
                let (a, z) = me.intrinsic(k);
                if min { a + bpm } else { z + bpm }
            } else {
                let mut c = cs;
                c.fix_w = cross_def;
                if replaced {
                    return me.replaced_size(k, &c).1;
                }
                // Measure with an automatic height.
                me.measure_auto_h(k, &c)
            }
        };
        let specified = |me: &mut Self, sz: &Size<Lp>| -> Option<f32> {
            match sz {
                Size::Auto | Size::Content | Size::None => None,
                _ if row => {
                    if let Size::Lp(l) = sz {
                        l.resolve_opt(main)?;
                    }
                    me.resolve_w(k, sz, &cs, bpm)
                }
                Size::Lp(_) | Size::Stretch => me.resolve_h(k, sz, main, bpm),
                _ => Some(content_size(me, false)),
            }
        };
        let own = if row { s.bx.width.clone() } else { s.bx.height.clone() };
        let base = match &s.fl.basis {
            Size::Auto => match specified(self, &own) {
                Some(v) => v,
                None => content_size(self, false),
            },
            Size::Content => content_size(self, false),
            other => match specified(self, other) {
                Some(v) => v,
                None => content_size(self, false),
            },
        };
        let base = base.max(bpm);
        let (mn, mx) = if row { (&s.bx.min[0], &s.bx.max[0]) } else { (&s.bx.min[1], &s.bx.max[1]) };
        let max = specified(self, mx).unwrap_or(f32::INFINITY);
        let min = match mn {
            Size::Auto | Size::None => {
                if self.b(k).scrolls() {
                    bpm
                } else {
                    let content = content_size(self, true).min(max);
                    let spec = specified(self, &own).map(|v| v.min(max));
                    // Percentage-sized replaced elements compress.
                    match spec {
                        Some(v) => v.min(content),
                        None => content,
                    }
                }
            }
            v => specified(self, v).unwrap_or(bpm),
        }
        .max(bpm);
        let _ = bbox;
        let hyp = base.min(max).max(min);
        Item { b: k, base, hyp, min, max, size: hyp, frozen: false, grow: s.fl.grow, shrink: s.fl.shrink, bp: bpm, mm, cm, cross: 0.0, base_off: f32::NAN, align, stretch, main_pos: 0.0, cross_pos: 0.0, cs }
    }

    /// Height of `k` as if its `height` were auto.
    fn measure_auto_h(&mut self, k: BoxId, c: &Cs) -> f32 {
        if matches!(self.b(k).style.bx.height, Size::Auto) && matches!(self.b(k).style.bx.min[1], Size::Auto) && matches!(self.b(k).style.bx.max[1], Size::None) {
            return self.measure(k, c).h;
        }
        let old = self.b(k).style.clone();
        let mut s = (*old).clone();
        {
            let bx = Rc::make_mut(&mut s.bx);
            bx.height = Size::Auto;
            bx.min[1] = Size::Auto;
            bx.max[1] = Size::None;
        }
        let b = self.bm(k);
        b.style = Rc::new(s);
        let sizes = std::mem::take(&mut b.sizes);
        b.cache = None;
        let h = self.measure(k, c).h;
        let b = self.bm(k);
        b.style = old;
        b.sizes = sizes;
        b.cache = None;
        h
    }

    pub fn flex_intrinsic(&mut self, b: BoxId) -> (f32, f32) {
        let s = self.b(b).style.clone();
        let row = matches!(s.fl.direction, FlexDirection::Row | FlexDirection::RowReverse);
        let wrap = s.fl.wrap != FlexWrap::Nowrap;
        let gap = s.fl.gap[1].as_ref().map_or(0.0, |g| lp(g, 0.0));
        let ids: Vec<BoxId> = self.b(b).kids.iter().copied().filter(|&k| !self.b(k).is_abs()).collect();
        let (mut min, mut max) = (0f32, 0f32);
        for (i, &k) in ids.iter().enumerate() {
            let ks = self.b(k).style.clone();
            let (mut a, mut z) = self.outer_intrinsic(k);
            if row {
                // A definite flex-basis replaces the width for inflexible directions.
                if let Size::Lp(l) = &ks.fl.basis {
                    if !l.has_pct() {
                        let bp = lp(&ks.bx.padding[1], 0.0) + lp(&ks.bx.padding[3], 0.0) + ks.bo.w(1) + ks.bo.w(3);
                        let m = |i: usize| ks.bx.margin[i].as_ref().map_or(0.0, |m| lp(m, 0.0));
                        let v = if ks.bx.sizing == BoxSizing::BorderBox { lp(l, 0.0).max(bp) } else { lp(l, 0.0) + bp } + m(1) + m(3);
                        z = if ks.fl.grow > 0.0 { z.max(v) } else { v.max(if ks.fl.shrink == 0.0 { 0.0 } else { a.min(v) }) };
                        a = a.min(v.max(a));
                        if ks.fl.shrink == 0.0 {
                            a = v;
                        }
                    }
                } else if ks.fl.shrink == 0.0 {
                    a = z;
                }
                let g = if i > 0 { gap } else { 0.0 };
                max += z + g;
                if wrap {
                    min = min.max(a);
                } else {
                    min += a + g;
                }
            } else {
                min = min.max(a);
                max = max.max(z);
            }
        }
        (min, max.max(min))
    }
}

impl Item {
    fn cross_or_main(&self, row: bool) -> f32 {
        if row {
            self.cross
        } else {
            self.size
        }
    }
}

/// §9.7 Resolving flexible lengths. `avail` excludes gaps.
fn resolve_flex(items: &mut [Item], avail: f32) {
    let sum_hyp: f32 = items.iter().map(|i| i.hyp + i.mm).sum();
    let growing = sum_hyp < avail;
    for i in items.iter_mut() {
        let f = if growing { i.grow } else { i.shrink };
        i.frozen = f == 0.0 || (growing && i.base > i.hyp) || (!growing && i.base < i.hyp);
        i.size = if i.frozen { i.hyp } else { i.base };
    }
    let free_of = |items: &[Item]| avail - items.iter().map(|i| if i.frozen { i.size } else { i.base } + i.mm).sum::<f32>();
    let initial = free_of(items);
    for _ in 0..items.len() + 1 {
        if items.iter().all(|i| i.frozen) {
            break;
        }
        let mut free = free_of(items);
        let sum: f32 = items.iter().filter(|i| !i.frozen).map(|i| if growing { i.grow } else { i.shrink }).sum();
        if sum < 1.0 {
            let v = initial * sum;
            if v.abs() < free.abs() {
                free = v;
            }
        }
        if free != 0.0 {
            if growing {
                for i in items.iter_mut().filter(|i| !i.frozen) {
                    i.size = i.base + free.max(0.0) * (i.grow / sum);
                }
            } else {
                let scaled: f32 = items.iter().filter(|i| !i.frozen).map(|i| i.shrink * (i.base - i.bp)).sum();
                for i in items.iter_mut().filter(|i| !i.frozen) {
                    let r = if scaled > 0.0 { i.shrink * (i.base - i.bp) / scaled } else { 0.0 };
                    i.size = i.base + free.min(0.0) * r;
                }
            }
        } else {
            for i in items.iter_mut().filter(|i| !i.frozen) {
                i.size = i.base;
            }
        }
        let mut viol = 0.0;
        let mut clamped: Vec<f32> = Vec::with_capacity(items.len());
        for i in items.iter() {
            let c = if i.frozen { i.size } else { i.size.min(i.max).max(i.min) };
            clamped.push(c);
            viol += c - i.size;
        }
        for (i, c) in items.iter_mut().zip(clamped) {
            if i.frozen {
                continue;
            }
            let v = c - i.size;
            i.size = c;
            if viol.abs() < 1e-3 || (viol > 0.0 && v > 0.0) || (viol < 0.0 && v < 0.0) {
                i.frozen = true;
            }
        }
    }
}
