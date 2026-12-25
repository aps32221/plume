//! Table layout (CSS 2.1 §17 with the width distribution of css-tables-3).
use super::*;
use crate::css::color::Rgba;

const EPS: f32 = 1.0 / 64.0;

/// A segment of a collapsed border, relative to the table's border box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CBorder {
    pub r: Rect,
    pub horizontal: bool,
    pub style: BorderStyle,
    pub color: Rgba,
}

#[derive(Debug, Clone, Copy)]
struct Cell {
    b: BoxId,
    r: usize,
    c: usize,
    rs: usize,
    cs: usize,
}
#[derive(Debug, Clone, Copy)]
struct Edge {
    w: f32,
    style: BorderStyle,
    color: Rgba,
    prio: u8,
}
const NO_EDGE: Edge = Edge { w: 0.0, style: BorderStyle::None, color: Rgba::TRANSPARENT, prio: 0 };

#[derive(Debug, Default)]
pub struct TGrid {
    /// (row box, row group box or NO_BOX)
    rows: Vec<(BoxId, BoxId)>,
    groups: Vec<BoxId>,
    cells: Vec<Cell>,
    ncols: usize,
    /// Column box and column group box per column.
    cols: Vec<(BoxId, BoxId)>,
    captions: Vec<BoxId>,
    spacing: (f32, f32),
    collapsed: bool,
    /// Horizontal edges: (rows + 1) * cols; vertical edges: rows * (cols + 1).
    he: Vec<Edge>,
    ve: Vec<Edge>,
}

#[derive(Clone, Copy, Default, Debug)]
struct Col {
    min: f32,
    max: f32,
    pct: f32,
    fixed: bool,
    /// Has cells or an explicit width.
    used: bool,
}

fn rank(s: BorderStyle) -> u8 {
    use BorderStyle::*;
    match s {
        None => 0,
        Inset => 1,
        Groove => 2,
        Outset => 3,
        Ridge => 4,
        Dotted => 5,
        Dashed => 6,
        Solid => 7,
        Double => 8,
        Hidden => 9,
    }
}
fn win(a: &mut Edge, b: Edge) {
    let better = if a.style == BorderStyle::Hidden {
        false
    } else if b.style == BorderStyle::Hidden {
        true
    } else if b.w != a.w {
        b.w > a.w
    } else if rank(a.style) != rank(b.style) {
        rank(b.style) > rank(a.style)
    } else {
        b.prio > a.prio
    };
    if better {
        *a = b;
    }
}

impl Cx<'_> {
    fn edge_of(&self, b: BoxId, side: usize, prio: u8) -> Edge {
        if b == NO_BOX {
            return NO_EDGE;
        }
        let s = &self.b(b).style;
        Edge { w: s.bo.w(side), style: s.bo.style[side], color: s.bo.color[side].get(s.text.color), prio }
    }

    fn table_grid(&mut self, b: BoxId) -> Rc<TGrid> {
        if let Some(g) = self.b(b).tbl.as_ref().and_then(|t| t.grid.clone()) {
            return g;
        }
        let s = self.b(b).style.clone();
        let mut g = TGrid { collapsed: s.text.collapse == BorderCollapse::Collapse, ..Default::default() };
        g.spacing = if g.collapsed { (0.0, 0.0) } else { s.text.spacing };
        let kids = self.b(b).kids.clone();
        let (mut heads, mut bodies, mut foots): (Vec<BoxId>, Vec<BoxId>, Vec<BoxId>) = (vec![], vec![], vec![]);
        for &k in &kids {
            let bx = self.b(k);
            if bx.is_abs() {
                continue;
            }
            match bx.kind {
                Kind::Caption => g.captions.push(k),
                Kind::ColumnGroup => {
                    let cols: Vec<BoxId> = bx.kids.iter().copied().filter(|&c| self.b(c).kind == Kind::Column).collect();
                    if cols.is_empty() {
                        for _ in 0..bx.spans.0.max(1) {
                            g.cols.push((NO_BOX, k));
                        }
                    }
                    for c in cols {
                        for _ in 0..self.b(c).spans.0.max(1) {
                            g.cols.push((c, k));
                        }
                    }
                }
                Kind::Column => {
                    for _ in 0..bx.spans.0.max(1) {
                        g.cols.push((k, NO_BOX));
                    }
                }
                Kind::RowGroup => match bx.style.bx.display {
                    Display::HeaderGroup if heads.is_empty() => heads.push(k),
                    Display::FooterGroup if foots.is_empty() => foots.push(k),
                    _ => bodies.push(k),
                },
                Kind::Row => bodies.push(k),
                _ => {}
            }
        }
        let mut occ: Vec<Vec<bool>> = vec![];
        for top in heads.into_iter().chain(bodies).chain(foots) {
            let first = g.rows.len();
            let is_group = self.b(top).kind == Kind::RowGroup;
            let rows: Vec<BoxId> = if is_group { self.b(top).kids.iter().copied().filter(|&r| self.b(r).kind == Kind::Row).collect() } else { vec![top] };
            if is_group {
                g.groups.push(top);
            }
            let last = first + rows.len();
            for row in rows {
                let r = g.rows.len();
                g.rows.push((row, if is_group { top } else { NO_BOX }));
                let mut c = 0;
                for i in 0..self.b(row).kids.len() {
                    let k = self.b(row).kids[i];
                    if self.b(k).kind != Kind::Cell || self.b(k).is_abs() {
                        continue;
                    }
                    if occ.len() <= r {
                        occ.resize(r + 1, vec![]);
                    }
                    while occ[r].get(c) == Some(&true) {
                        c += 1;
                    }
                    let (cs, rs) = self.b(k).spans;
                    let cs = (cs.max(1) as usize).min(1000);
                    // Row spans stay inside their group; 0 means "to the end".
                    let rs = if rs == 0 { usize::MAX } else { rs as usize };
                    let end = if is_group { last } else { usize::MAX };
                    let rs = if rs == usize::MAX { end.saturating_sub(r).min(65534) } else { rs.min(end.saturating_sub(r)) }.max(1);
                    let rs = if is_group { rs } else { rs.min(1000) };
                    for rr in r..r + rs {
                        if occ.len() <= rr {
                            occ.resize(rr + 1, vec![]);
                        }
                        if occ[rr].len() < c + cs {
                            occ[rr].resize(c + cs, false);
                        }
                        occ[rr][c..c + cs].fill(true);
                    }
                    g.cells.push(Cell { b: k, r, c, rs, cs });
                    c += cs;
                }
            }
        }
        let nr = g.rows.len();
        for c in &mut g.cells {
            c.rs = c.rs.min(nr - c.r);
        }
        g.ncols = g.cells.iter().map(|c| c.c + c.cs).max().unwrap_or(0).max(g.cols.len());
        g.cols.resize(g.ncols, (NO_BOX, NO_BOX));
        if g.collapsed {
            self.collapse_borders(b, &mut g);
        }
        let g = Rc::new(g);
        let bx = self.bm(b);
        let t = bx.tbl.get_or_insert_with(Default::default);
        t.grid = Some(g.clone());
        t.collapsed = g.collapsed;
        g
    }

    fn collapse_borders(&mut self, b: BoxId, g: &mut TGrid) {
        let (nr, nc) = (g.rows.len(), g.ncols);
        let mut he = vec![NO_EDGE; (nr + 1) * nc];
        let mut ve = vec![NO_EDGE; nr * (nc + 1)];
        // Interior edges of spanning cells never get borders.
        let mut dead_h = vec![false; he.len()];
        let mut dead_v = vec![false; ve.len()];
        for c in &g.cells {
            for x in c.c..c.c + c.cs {
                win(&mut he[c.r * nc + x], self.edge_of(c.b, 0, 6));
                win(&mut he[(c.r + c.rs) * nc + x], self.edge_of(c.b, 2, 6));
                for r in c.r + 1..c.r + c.rs {
                    dead_h[r * nc + x] = true;
                }
            }
            for r in c.r..c.r + c.rs {
                win(&mut ve[r * (nc + 1) + c.c], self.edge_of(c.b, 3, 6));
                win(&mut ve[r * (nc + 1) + c.c + c.cs], self.edge_of(c.b, 1, 6));
                for x in c.c + 1..c.c + c.cs {
                    dead_v[r * (nc + 1) + x] = true;
                }
            }
        }
        for r in 0..nr {
            let (row, grp) = g.rows[r];
            for x in 0..nc {
                win(&mut he[r * nc + x], self.edge_of(row, 0, 5));
                win(&mut he[(r + 1) * nc + x], self.edge_of(row, 2, 5));
                if r == 0 || g.rows[r - 1].1 != grp {
                    win(&mut he[r * nc + x], self.edge_of(grp, 0, 4));
                }
                if r + 1 == nr || g.rows[r + 1].1 != grp {
                    win(&mut he[(r + 1) * nc + x], self.edge_of(grp, 2, 4));
                }
            }
            for (o, p) in [(row, 5), (grp, 4), (b, 1)] {
                if nc > 0 {
                    win(&mut ve[r * (nc + 1)], self.edge_of(o, 3, p));
                    win(&mut ve[r * (nc + 1) + nc], self.edge_of(o, 1, p));
                }
            }
            for x in 0..nc {
                let (col, cg) = g.cols[x];
                win(&mut ve[r * (nc + 1) + x], self.edge_of(col, 3, 3));
                win(&mut ve[r * (nc + 1) + x + 1], self.edge_of(col, 1, 3));
                if x == 0 || g.cols[x - 1].1 != cg {
                    win(&mut ve[r * (nc + 1) + x], self.edge_of(cg, 3, 2));
                }
                if x + 1 == nc || g.cols[x + 1].1 != cg {
                    win(&mut ve[r * (nc + 1) + x + 1], self.edge_of(cg, 1, 2));
                }
            }
        }
        for x in 0..nc {
            let (col, cg) = g.cols[x];
            for (o, p) in [(col, 3), (cg, 2), (b, 1)] {
                win(&mut he[x], self.edge_of(o, 0, p));
                win(&mut he[nr * nc + x], self.edge_of(o, 2, p));
            }
        }
        for (e, d) in he.iter_mut().zip(&dead_h).chain(ve.iter_mut().zip(&dead_v)) {
            if *d || matches!(e.style, BorderStyle::Hidden | BorderStyle::None) {
                *e = NO_EDGE;
            }
        }
        // Cells and the table get half of their adjoining borders.
        let half = |w: f32, second: bool| if second { (w / 2.0).floor() } else { (w / 2.0).ceil() };
        for c in &g.cells {
            let top = (c.c..c.c + c.cs).map(|x| he[c.r * nc + x].w).fold(0.0, f32::max);
            let bot = (c.c..c.c + c.cs).map(|x| he[(c.r + c.rs) * nc + x].w).fold(0.0, f32::max);
            let left = (c.r..c.r + c.rs).map(|r| ve[r * (nc + 1) + c.c].w).fold(0.0, f32::max);
            let right = (c.r..c.r + c.rs).map(|r| ve[r * (nc + 1) + c.c + c.cs].w).fold(0.0, f32::max);
            let bx = self.bm(c.b);
            bx.border = [half(top, false), half(right, true), half(bot, true), half(left, false)];
            bx.flags.collapsed = true;
        }
        let (mut t, mut r, mut bo, mut l) = (0f32, 0f32, 0f32, 0f32);
        for x in 0..nc {
            t = t.max(he[x].w);
            bo = bo.max(he[nr * nc + x].w);
        }
        for y in 0..nr {
            l = l.max(ve[y * (nc + 1)].w);
            r = r.max(ve[y * (nc + 1) + nc].w);
        }
        if nc == 0 || nr == 0 {
            let w = self.b(b).style.bo.widths();
            (t, r, bo, l) = (w[0], w[1], w[2], w[3]);
        }
        let bx = self.bm(b);
        bx.border = [half(t, true), half(r, false), half(bo, false), half(l, true)];
        bx.flags.collapsed = true;
        g.he = he;
        g.ve = ve;
    }

    fn cell_bp(&self, k: BoxId) -> f32 {
        let b = self.b(k);
        let s = &b.style;
        let bw = if b.flags.collapsed { b.border } else { s.bo.widths() };
        bw[1] + bw[3] + lp(&s.bx.padding[1], 0.0).max(0.0) + lp(&s.bx.padding[3], 0.0).max(0.0)
    }

    fn columns_auto(&mut self, g: &TGrid) -> Vec<Col> {
        let mut cols = vec![Col::default(); g.ncols];
        for (i, (c, cg)) in g.cols.iter().enumerate() {
            for b in [*c, *cg] {
                if b == NO_BOX {
                    continue;
                }
                let s = self.b(b).style.clone();
                if let Size::Lp(l) = &s.bx.width {
                    let col = &mut cols[i];
                    col.used = true;
                    if l.has_pct() {
                        col.pct = col.pct.max(lp(l, 1.0));
                    } else {
                        col.fixed = true;
                        col.max = col.max.max(lp(l, 0.0));
                    }
                }
                if let Size::Lp(l) = &s.bx.min[0] {
                    if !l.has_pct() {
                        cols[i].min = cols[i].min.max(lp(l, 0.0));
                        cols[i].max = cols[i].max.max(cols[i].min);
                    }
                }
                if s.bx.width != Size::Auto {
                    break;
                }
            }
        }
        // (min, max, pct, fixed) of a cell.
        let mut info: Vec<(Cell, f32, f32, f32, bool)> = vec![];
        for c in &g.cells {
            let s = self.b(c.b).style.clone();
            let bp = self.cell_bp(c.b);
            let (mut a, mut z) = self.intrinsic(c.b);
            a += bp;
            z += bp;
            let (mut pct, mut fixed) = (0.0, false);
            let border = s.bx.sizing == BoxSizing::BorderBox;
            if let Size::Lp(l) = &s.bx.width {
                if l.has_pct() {
                    pct = lp(l, 1.0).max(0.0);
                } else {
                    let v = lp(l, 0.0);
                    if v > 0.0 {
                        z = a.max(if border { v } else { v + bp });
                        fixed = true;
                    }
                }
            }
            if let Size::Lp(l) = &s.bx.min[0] {
                let v = lp(l, 0.0) + if border { 0.0 } else { bp };
                a = a.max(v);
                z = z.max(a);
            }
            if let Size::Lp(l) = &s.bx.max[0] {
                if !l.has_pct() {
                    let v = lp(l, 0.0) + if border { 0.0 } else { bp };
                    z = z.min(v).max(a);
                }
            }
            info.push((*c, a, z, pct, fixed));
        }
        for (c, a, z, pct, fixed) in info.iter().filter(|i| i.0.cs == 1) {
            let col = &mut cols[c.c];
            col.used = true;
            col.min = col.min.max(*a);
            if *fixed && !col.fixed {
                // A specified width overrides content-based maximums of other cells only upwards.
                col.fixed = true;
            }
            col.max = col.max.max(*z).max(col.min);
            col.pct = col.pct.max(*pct);
        }
        let mut wide: Vec<_> = info.iter().filter(|i| i.0.cs > 1).collect();
        wide.sort_by_key(|i| i.0.cs);
        for (c, a, z, pct, _) in wide {
            let r = c.c..c.c + c.cs;
            let gaps = g.spacing.0 * (c.cs - 1) as f32;
            for col in &mut cols[r.clone()] {
                col.used = true;
            }
            let own: f32 = cols[r.clone()].iter().map(|c| c.pct).sum();
            if *pct > own {
                let open: Vec<usize> = r.clone().filter(|&i| cols[i].pct == 0.0).collect();
                let sum: f32 = open.iter().map(|&i| cols[i].max).sum();
                for &i in &open {
                    cols[i].pct = (pct - own) * if sum > 0.0 { cols[i].max / sum } else { 1.0 / open.len() as f32 };
                }
            }
            for is_max in [false, true] {
                let want = if is_max { *z } else { *a } - gaps;
                let get = |c: &Col| if is_max { c.max } else { c.min };
                let have: f32 = cols[r.clone()].iter().map(get).sum();
                let extra = want - have;
                if extra <= 0.0 {
                    continue;
                }
                // Prefer columns without a fixed or percentage width.
                let mut t: Vec<usize> = r.clone().filter(|&i| !cols[i].fixed && cols[i].pct == 0.0).collect();
                if t.is_empty() {
                    t = r.clone().filter(|&i| cols[i].pct == 0.0).collect();
                }
                if t.is_empty() {
                    t = r.clone().collect();
                }
                let w: Vec<f32> = t.iter().map(|&i| cols[i].max).collect();
                let sum: f32 = w.iter().sum();
                for (&i, w) in t.iter().zip(w) {
                    let add = if sum > 0.0 { extra * w / sum } else { extra / t.len() as f32 };
                    if is_max {
                        cols[i].max += add;
                    } else {
                        cols[i].min += add;
                        cols[i].max = cols[i].max.max(cols[i].min);
                    }
                }
            }
        }
        cols
    }

    pub fn table_intrinsic(&mut self, b: BoxId) -> (f32, f32) {
        let g = self.table_grid(b);
        let cols = self.columns_auto(&g);
        let gaps = if g.ncols > 0 { g.spacing.0 * (g.ncols + 1) as f32 } else { 0.0 };
        let min: f32 = cols.iter().map(|c| c.min).sum::<f32>() + gaps;
        let mut max: f32 = cols.iter().map(|c| c.max).sum::<f32>();
        // Percentages scale the preferred width up.
        let pct: f32 = cols.iter().map(|c| c.pct).sum::<f32>().min(1.0);
        if pct > 0.0 {
            for c in cols.iter().filter(|c| c.pct > 0.0) {
                max = max.max(c.max / c.pct);
            }
            let rest: f32 = cols.iter().filter(|c| c.pct == 0.0).map(|c| c.max).sum();
            if rest > 0.0 {
                max = max.max(if pct < 1.0 { rest / (1.0 - pct) } else { 1e6 });
            }
            max = max.min(1e6);
        }
        max += gaps;
        let mut cap = 0f32;
        for &c in &g.captions {
            cap = cap.max(self.outer_intrinsic(c).0);
        }
        let min = min.max(cap);
        (min, max.max(min))
    }

    pub fn layout_table(&mut self, b: BoxId, cs: &Cs) {
        let g = self.table_grid(b);
        self.edges(b, cs.cb_w);
        let s = self.b(b).style.clone();
        let bpw = self.bp_w(b);
        let mut w = self.used_width_pub(b, cs);
        let fixed_layout = s.bx.table_layout == TableLayout::Fixed && !matches!(s.bx.width, Size::Auto | Size::MaxContent);
        if !fixed_layout {
            w = w.max(self.intrinsic(b).0 + bpw);
        }
        let (sx, sy) = g.spacing;
        let nc = g.ncols;
        let nr = g.rows.len();
        let gaps = if nc > 0 { sx * (nc + 1) as f32 } else { 0.0 };
        let avail = (w - bpw - gaps).max(0.0);
        let widths = if fixed_layout { self.fixed_columns(&g, avail) } else { distribute_columns(&self.columns_auto(&g), avail) };
        if fixed_layout {
            w = w.max(widths.iter().sum::<f32>() + gaps + bpw);
        }
        self.bm(b).w = w;
        let rtl = s.text.direction == Direction::Rtl;
        // Column positions from the start edge of the content box.
        let mut xs = Vec::with_capacity(nc);
        let mut x = sx;
        for w in &widths {
            xs.push(x);
            x += w + sx;
        }
        // Captions.
        let (mut ct, mut cb) = (0f32, 0f32);
        for &c in &g.captions {
            let ccs = Cs::new(w, None);
            self.layout(c, &ccs, None);
            let bx = self.b(c);
            let m = bx.margin;
            let h = bx.h + m[0] + m[2];
            if bx.style.text.caption_side == CaptionSide::Bottom {
                cb += h;
            } else {
                ct += h;
            }
        }
        // Row heights.
        let mut hs = vec![0f32; nr];
        let mut asc = vec![0f32; nr];
        let mut desc = vec![0f32; nr];
        let def_h = {
            let bp = self.bp_h(b);
            self.definite_h(b, cs).map(|h| (h - bp).max(0.0))
        };
        let mut pct_rows: Vec<Option<f32>> = vec![None; nr];
        let mut fixed_rows = vec![false; nr];
        for (r, (row, _)) in g.rows.iter().enumerate() {
            if let Size::Lp(l) = &self.b(*row).style.bx.height {
                if l.has_pct() {
                    pct_rows[r] = Some(lp(l, 1.0));
                } else {
                    hs[r] = lp(l, 0.0);
                    fixed_rows[r] = true;
                }
            }
            if let Size::Lp(l) = &self.b(*row).style.bx.min[1] {
                if !l.has_pct() {
                    hs[r] = hs[r].max(lp(l, 0.0));
                }
            }
        }
        let mut meas: Vec<(Cs, f32, f32, f32)> = Vec::with_capacity(g.cells.len());
        for c in &g.cells {
            let cw = widths[c.c..c.c + c.cs].iter().sum::<f32>() + sx * (c.cs - 1) as f32;
            let mut ccs = Cs::new(cw, None);
            ccs.fix_w = Some(cw);
            let z = self.measure(c.b, &ccs);
            let st = self.b(c.b).style.clone();
            let bp = self.bp_h(c.b);
            let mut want = z.h;
            if let Size::Lp(l) = &st.bx.height {
                if l.has_pct() {
                    if c.rs == 1 && pct_rows[c.r].is_none() {
                        pct_rows[c.r] = Some(lp(l, 1.0));
                    }
                } else {
                    let v = lp(l, 0.0);
                    let quirk = self.quirks;
                    want = want.max(if st.bx.sizing == BoxSizing::BorderBox || quirk { v } else { v + bp });
                    if c.rs == 1 {
                        fixed_rows[c.r] = true;
                    }
                }
            }
            // Cells without a line box or table stay at the top.
            let base = z.base;
            meas.push((ccs, z.h, base, want));
            if self.is_baseline(c.b) && !base.is_nan() {
                asc[c.r] = asc[c.r].max(base);
                if c.rs == 1 {
                    desc[c.r] = desc[c.r].max(z.h - base);
                }
            }
            if c.rs == 1 {
                hs[c.r] = hs[c.r].max(want);
            }
        }
        for r in 0..nr {
            hs[r] = hs[r].max(asc[r] + desc[r]);
        }
        let mut spanning: Vec<usize> = (0..g.cells.len()).filter(|&i| g.cells[i].rs > 1).collect();
        spanning.sort_by_key(|&i| g.cells[i].rs);
        for i in spanning {
            let c = &g.cells[i];
            let rr = c.r..c.r + c.rs;
            let have = hs[rr.clone()].iter().sum::<f32>() + sy * (c.rs - 1) as f32;
            let extra = meas[i].3 - have;
            if extra > 0.0 {
                let mut t: Vec<usize> = rr.clone().filter(|&r| !fixed_rows[r]).collect();
                if t.is_empty() {
                    t = rr.collect();
                }
                let sum: f32 = t.iter().map(|&r| hs[r]).sum();
                let n = t.len() as f32;
                for &r in &t {
                    hs[r] += if sum > 0.0 { extra * hs[r] / sum } else { extra / n };
                }
            }
        }
        // Row group heights.
        for &grp in &g.groups {
            if let Size::Lp(l) = &self.b(grp).style.bx.height {
                if !l.has_pct() {
                    let want = lp(l, 0.0);
                    let rows: Vec<usize> = (0..nr).filter(|&r| g.rows[r].1 == grp).collect();
                    let have = rows.iter().map(|&r| hs[r]).sum::<f32>() + sy * rows.len().saturating_sub(1) as f32;
                    if want > have && !rows.is_empty() {
                        for &r in &rows {
                            hs[r] += (want - have) / rows.len() as f32;
                        }
                    }
                }
            }
        }
        let vgaps = if nr > 0 { sy * (nr + 1) as f32 } else { 0.0 };
        let bph = self.bp_h(b);
        let mut grid_h = hs.iter().sum::<f32>() + vgaps;
        let target = {
            let min = self.clamp_h(b, grid_h + bph, cs.cb_h, bph) - bph;
            def_h.map(|h| if cs.fix_h.is_some() { h - ct - cb } else { h }).unwrap_or(0.0).max(min)
        };
        if target > grid_h + EPS && nr > 0 {
            let inner = target - vgaps;
            let mut extra = target - grid_h;
            // Percentage rows first, then auto rows, then all.
            for r in 0..nr {
                if let Some(p) = pct_rows[r] {
                    let add = (inner * p - hs[r]).clamp(0.0, extra);
                    hs[r] += add;
                    extra -= add;
                }
            }
            if extra > 0.0 {
                let mut t: Vec<usize> = (0..nr).filter(|&r| !fixed_rows[r] && pct_rows[r].is_none()).collect();
                if t.is_empty() {
                    t = (0..nr).filter(|&r| pct_rows[r].is_none()).collect();
                }
                if t.is_empty() {
                    t = (0..nr).collect();
                }
                let sum: f32 = t.iter().map(|&r| hs[r]).sum();
                let n = t.len() as f32;
                for &r in &t {
                    hs[r] += if sum > 0.0 { extra * hs[r] / sum } else { extra / n };
                }
            }
            grid_h = target;
        } else if nr == 0 {
            grid_h = target;
        }
        // Snap rows to whole pixels: cells of one row must line up.
        let mut ys = Vec::with_capacity(nr);
        let mut y = sy;
        for h in &hs {
            ys.push(y);
            y += h + sy;
        }
        let bx = self.b(b);
        let (ox, oy) = (bx.border[3] + bx.pad[3], ct + bx.border[0] + bx.pad[0]);
        let inner_w = w - bpw;
        self.bm(b).h = ct + cb + grid_h + bph;
        self.bm(b).mb = Strut::of(self.b(b).margin[2]);
        // Captions.
        let (mut yt, mut yb) = (0.0, ct + grid_h + bph);
        for &c in &g.captions {
            let m = self.b(c).margin;
            let h = self.b(c).h + m[0] + m[2];
            let bottom = self.b(c).style.text.caption_side == CaptionSide::Bottom;
            let y = if bottom { &mut yb } else { &mut yt };
            let free = w - self.b(c).w - m[1] - m[3];
            let cx = m[3] + if self.b(c).style.bx.margin[3].is_none() { free / 2.0 } else { 0.0 };
            let cy = *y + m[0];
            *y += h;
            self.place(c, cx, cy, w, None);
        }
        // Groups and rows.
        let (gx, gw) = (sx, (inner_w - 2.0 * sx).max(0.0));
        for &grp in &g.groups {
            let rows: Vec<usize> = (0..nr).filter(|&r| g.rows[r].1 == grp).collect();
            let (y0, y1) = match (rows.first(), rows.last()) {
                (Some(&a), Some(&z)) => (ys[a], ys[z] + hs[z]),
                _ => (0.0, 0.0),
            };
            let bx = self.bm(grp);
            (bx.w, bx.h) = (gw, y1 - y0);
            self.place(grp, ox + gx, oy + y0, w, None);
        }
        for (r, &(row, grp)) in g.rows.iter().enumerate() {
            let y0 = if grp == NO_BOX { oy } else { -(0..nr).find(|&q| g.rows[q].1 == grp).map_or(0.0, |q| ys[q]) };
            let bx = self.bm(row);
            (bx.w, bx.h) = (gw, hs[r]);
            let x = if grp == NO_BOX { ox + gx } else { 0.0 };
            self.place(row, x, y0 + ys[r], w, None);
        }
        // Cells.
        for (i, c) in g.cells.iter().enumerate() {
            let (ccs, mh, base, _) = meas[i];
            let cw = ccs.cb_w;
            let h = hs[c.r..c.r + c.rs].iter().sum::<f32>() + sy * (c.rs - 1) as f32;
            if self.measuring {
                self.skipped = true;
            } else {
                self.layout(c.b, &ccs, None);
                let mut shift_from = mh;
                if self.b(c.b).flags.dep_h {
                    let mut f = ccs;
                    f.fix_h = Some(h);
                    f.cb_h = Some(h);
                    self.layout(c.b, &f, None);
                    let content = self.content_bottom(c.b) + self.b(c.b).pad[2] + self.b(c.b).border[2];
                    shift_from = content.max(0.0);
                }
                let dy = match self.b(c.b).style.bx.valign {
                    VAlign::Top => 0.0,
                    VAlign::Middle => ((h - shift_from) / 2.0).max(0.0),
                    VAlign::Bottom => (h - shift_from).max(0.0),
                    _ if base.is_nan() => 0.0,
                    _ => (asc[c.r] - base).max(0.0),
                };
                let bx = self.bm(c.b);
                bx.h = h;
                bx.cache = None;
                if dy != 0.0 {
                    self.shift_content(c.b, dy);
                }
            }
            let mut x = xs[c.c];
            if rtl {
                x = inner_w - x - cw;
            }
            self.place(c.b, x - gx, 0.0, cw, None);
        }
        if nr > 0 {
            let a = if asc[0] > 0.0 { asc[0] } else { hs[0] };
            let v = oy + ys[0] + a;
            let bx = self.bm(b);
            bx.base = v;
            bx.base_last = v;
        }
        // What the painter needs.
        let mut cols_out: Vec<(BoxId, f32, f32)> = vec![];
        for (i, (c, cg)) in g.cols.iter().enumerate() {
            let x = if rtl { inner_w - xs[i] - widths[i] } else { xs[i] };
            for b in [*cg, *c] {
                if b != NO_BOX {
                    // A group, or a column with a span, covers all its columns.
                    match cols_out.iter_mut().find(|c| c.0 == b) {
                        Some(c) => {
                            let (l, r) = (c.1.min(ox + x), (c.1 + c.2).max(ox + x + widths[i]));
                            (c.1, c.2) = (l, r - l);
                        }
                        None => cols_out.push((b, ox + x, widths[i])),
                    }
                }
            }
        }
        let mut borders = vec![];
        if g.collapsed {
            let xe = |i: usize| -> f32 {
                let v = if i < nc { xs[i] } else { xs.last().map_or(0.0, |x| x + widths[nc - 1]) };
                ox + if rtl { inner_w - v } else { v }
            };
            let ye = |r: usize| oy + if r < nr { ys[r] } else { ys.last().map_or(0.0, |y| y + hs[nr - 1]) };
            let floor2 = |w: f32| (w / 2.0).floor();
            // Vertical edges, merged along the column; they run under the horizontal ones.
            for x in 0..=nc {
                let mut r = 0;
                while r < nr {
                    let e = g.ve[r * (nc + 1) + x];
                    if e.w == 0.0 {
                        r += 1;
                        continue;
                    }
                    let mut z = r + 1;
                    while z < nr && {
                        let f = g.ve[z * (nc + 1) + x];
                        f.w == e.w && f.style == e.style && f.color == e.color
                    } {
                        z += 1;
                    }
                    borders.push(CBorder { r: Rect::new(xe(x) - floor2(e.w), ye(r), e.w, ye(z) - ye(r)), horizontal: false, style: e.style, color: e.color });
                    r = z;
                }
            }
            for r in 0..=nr {
                let mut x = 0;
                while x < nc {
                    let e = g.he[r * nc + x];
                    if e.w == 0.0 {
                        x += 1;
                        continue;
                    }
                    let mut z = x + 1;
                    while z < nc && {
                        let f = g.he[r * nc + z];
                        f.w == e.w && f.style == e.style && f.color == e.color
                    } {
                        z += 1;
                    }
                    // Extend over the corners: half of the widest vertical border there.
                    let corner = |x: usize| -> f32 {
                        let up = if r > 0 { g.ve[(r - 1) * (nc + 1) + x].w } else { 0.0 };
                        let dn = if r < nr { g.ve[r * (nc + 1) + x].w } else { 0.0 };
                        up.max(dn)
                    };
                    let (a, b2) = if rtl { (xe(z), xe(x)) } else { (xe(x), xe(z)) };
                    let (ca, cb) = if rtl { (corner(z), corner(x)) } else { (corner(x), corner(z)) };
                    let (a, b2) = (a - floor2(ca), b2 + (cb / 2.0).ceil());
                    borders.push(CBorder { r: Rect::new(a, ye(r) - floor2(e.w), b2 - a, e.w), horizontal: true, style: e.style, color: e.color });
                    x = z;
                }
            }
            // Wider borders win at corners, so draw them last.
            borders.sort_by(|a, b| {
                let w = |c: &CBorder| if c.horizontal { c.r.h } else { c.r.w };
                w(a).total_cmp(&w(b))
            });
        }
        let t = self.bm(b).tbl.as_mut().unwrap();
        t.cap_top = ct;
        t.cap_bottom = cb;
        t.borders = borders;
        t.cols = cols_out;
        t.grid_y = (oy + sy, (grid_h - 2.0 * sy).max(0.0));
    }

    fn is_baseline(&self, c: BoxId) -> bool {
        !matches!(self.b(c).style.bx.valign, VAlign::Top | VAlign::Middle | VAlign::Bottom)
    }
    /// Bottom of the in-flow content of a block container.
    fn content_bottom(&self, b: BoxId) -> f32 {
        let bx = self.b(b);
        let mut m = bx.border[0] + bx.pad[0];
        for &k in &bx.kids {
            let k = self.b(k);
            if !k.is_abs() {
                m = m.max(k.y + k.h + k.margin[2]);
            }
        }
        if let Some(l) = bx.ifc.as_ref().and_then(|i| i.lines.last()) {
            m = m.max(l.y + l.h);
        }
        m
    }

    fn fixed_columns(&mut self, g: &TGrid, avail: f32) -> Vec<f32> {
        let n = g.ncols;
        let mut w: Vec<Option<f32>> = vec![None; n];
        for (i, (c, cg)) in g.cols.iter().enumerate() {
            for b in [*c, *cg] {
                if b != NO_BOX && w[i].is_none() {
                    if let Size::Lp(l) = &self.b(b).style.bx.width {
                        w[i] = Some(lp(l, avail));
                    }
                }
            }
        }
        for c in g.cells.iter().filter(|c| c.r == 0) {
            if let Size::Lp(l) = &self.b(c.b).style.bx.width {
                let bp = self.cell_bp(c.b);
                let v = lp(l, avail).max(0.0) + if self.b(c.b).style.bx.sizing == BoxSizing::BorderBox { 0.0 } else { bp };
                let v = (v - g.spacing.0 * (c.cs - 1) as f32).max(0.0) / c.cs as f32;
                for x in w[c.c..c.c + c.cs].iter_mut() {
                    if x.is_none() {
                        *x = Some(v);
                    }
                }
            }
        }
        let used: f32 = w.iter().flatten().sum();
        let auto = w.iter().filter(|x| x.is_none()).count();
        if auto > 0 {
            let each = ((avail - used) / auto as f32).max(0.0);
            return w.into_iter().map(|x| x.unwrap_or(each)).collect();
        }
        // Everything specified: scale up to fill the table.
        let f = if used > 0.0 && used < avail { avail / used } else { 1.0 };
        let zero = used == 0.0 && n > 0;
        w.into_iter().map(|x| if zero { avail / n as f32 } else { x.unwrap() * f }).collect()
    }
}

/// css-tables-3 §3.9: assign the available width by interpolating between sizing guesses.
fn distribute_columns(cols: &[Col], avail: f32) -> Vec<f32> {
    let n = cols.len();
    if n == 0 {
        return vec![];
    }
    let mut left = 1.0f32;
    let pct: Vec<f32> = cols
        .iter()
        .map(|c| {
            let p = c.pct.min(left);
            left -= p;
            p
        })
        .collect();
    let g0: Vec<f32> = cols.iter().map(|c| c.min).collect();
    let g1: Vec<f32> = cols.iter().zip(&pct).map(|(c, p)| if *p > 0.0 { (p * avail).max(c.min) } else { c.min }).collect();
    let g2: Vec<f32> = cols.iter().zip(&pct).zip(&g1).map(|((c, p), g)| if *p == 0.0 && c.fixed { c.max } else { *g }).collect();
    let g3: Vec<f32> = cols.iter().zip(&pct).zip(&g1).map(|((c, p), g)| if *p > 0.0 { *g } else { c.max }).collect();
    let sum = |v: &[f32]| v.iter().sum::<f32>();
    if avail <= sum(&g0) {
        return g0;
    }
    for (a, z) in [(&g0, &g1), (&g1, &g2), (&g2, &g3)] {
        let (sa, sz) = (sum(a), sum(z));
        if avail <= sz && sz > sa {
            let t = (avail - sa) / (sz - sa);
            return a.iter().zip(z).map(|(a, z)| a + (z - a) * t).collect();
        }
    }
    let mut out = g3;
    let extra = avail - sum(&out);
    // Excess width: auto columns by their maximum, then fixed, then percentage columns.
    let auto: Vec<usize> = (0..n).filter(|&i| !cols[i].fixed && pct[i] == 0.0 && cols[i].max > 0.0).collect();
    let fixed: Vec<usize> = (0..n).filter(|&i| cols[i].fixed && pct[i] == 0.0 && cols[i].max > 0.0).collect();
    let pcts: Vec<usize> = (0..n).filter(|&i| pct[i] > 0.0).collect();
    if !auto.is_empty() || !fixed.is_empty() {
        let t = if auto.is_empty() { fixed } else { auto };
        let s: f32 = t.iter().map(|&i| cols[i].max).sum();
        for &i in &t {
            out[i] += extra * cols[i].max / s;
        }
    } else if !pcts.is_empty() {
        let s: f32 = pcts.iter().map(|&i| pct[i]).sum();
        for &i in &pcts {
            out[i] += extra * pct[i] / s;
        }
    } else {
        let used: Vec<usize> = (0..n).filter(|&i| cols[i].used).collect();
        let t = if used.is_empty() { (0..n).collect() } else { used };
        for &i in &t {
            out[i] += extra / t.len() as f32;
        }
    }
    out
}
