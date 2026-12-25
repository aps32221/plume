//! Grid layout (css-grid-1/2, without subgrid).
use super::flex::distribute;
use super::*;
use crate::atom::Atom;

const EPS: f32 = 1.0 / 64.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Avail {
    Def(f32),
    Min,
    Max,
}
#[derive(Clone, Copy, PartialEq)]
enum Contrib {
    Minimum,
    MinC,
    MaxC,
}
#[derive(Clone, Debug)]
struct GItem {
    b: BoxId,
    /// start, span per axis: [column, row]
    at: [(usize, usize); 2],
}
struct Tr {
    base: f32,
    limit: f32,
    t: Track<Lp>,
    /// An `auto-fit` track that ended up empty.
    collapsed: bool,
}

/// One axis of the explicit grid.
#[derive(Default, Debug)]
struct Axis {
    tracks: Vec<Track<Lp>>,
    names: Vec<Vec<Atom>>,
    /// Range of auto-fit tracks.
    fit: Option<(usize, usize)>,
}

fn track_size(t: &Track<Lp>, base: f32) -> f32 {
    let f = |b: &Breadth<Lp>| match b {
        Breadth::Lp(l) => Some(lp(l, base)),
        _ => None,
    };
    if let Some(l) = &t.fit {
        return lp(l, base).max(1.0);
    }
    match (f(&t.max), f(&t.min)) {
        (Some(a), Some(b)) => a.max(b),
        (Some(a), None) | (None, Some(a)) => a,
        _ => 0.0,
    }
    .max(1.0)
}

fn expand(list: &TrackList<Lp>, avail: Option<f32>, floor: Option<f32>, gap: f32) -> Axis {
    let mut ax = Axis { tracks: vec![], names: vec![vec![]], fit: None };
    fn add(ax: &mut Axis, items: &[TrackItem<Lp>]) {
        for i in items {
            match i {
                TrackItem::Names(n) => ax.names.last_mut().unwrap().extend(n.iter().copied()),
                TrackItem::Track(t) => {
                    ax.tracks.push(t.clone());
                    ax.names.push(vec![]);
                }
                TrackItem::Repeat(..) => {}
            }
        }
    }
    fn count(v: &[TrackItem<Lp>], base: f32) -> (f32, usize) {
        v.iter().filter_map(|i| if let TrackItem::Track(t) = i { Some(track_size(t, base)) } else { None }).fold((0.0, 0), |a, w| (a.0 + w, a.1 + 1))
    }
    for i in &list.items {
        if let TrackItem::Repeat(kind, inner) = i {
            let base = avail.or(floor).unwrap_or(0.0);
            let (rw, rn) = count(inner, base);
            let (ow, on) = count(&list.items, base);
            let n = match (avail, floor) {
                (Some(a), _) => {
                    let room = a - ow - gap * on as f32 + gap;
                    ((room + EPS) / (rw + gap * rn as f32).max(1.0)).floor().max(1.0) as usize
                }
                (None, Some(a)) => {
                    let room = a - ow - gap * on as f32 + gap;
                    ((room - EPS) / (rw + gap * rn as f32).max(1.0)).ceil().max(1.0) as usize
                }
                _ => 1,
            }
            .min(1000);
            let st = ax.tracks.len();
            for _ in 0..n {
                add(&mut ax, inner);
            }
            if *kind == RepeatN::Fit {
                ax.fit = Some((st, ax.tracks.len()));
            }
        } else {
            add(&mut ax, std::slice::from_ref(i));
        }
    }
    ax
}

/// Resolve a pair of grid lines to (start, span), with `None` start for auto placement. Lines are
/// zero-based and may be negative (implicit tracks before the explicit grid).
fn resolve_lines(s: &GridLine, e: &GridLine, names: &[Vec<Atom>]) -> (Option<i32>, u32) {
    let n = names.len() as i32;
    let nth = |k: i32, name: Option<Atom>| -> i32 {
        match name {
            None => {
                if k > 0 {
                    k - 1
                } else {
                    n + k
                }
            }
            Some(a) => {
                let has: Vec<i32> = (0..n).filter(|&i| names[i as usize].contains(&a)).collect();
                if k > 0 {
                    let k = k as usize;
                    has.get(k - 1).copied().unwrap_or(n - 1 + (k - has.len()) as i32)
                } else {
                    let k = (-k) as usize;
                    if k <= has.len() {
                        has[has.len() - k]
                    } else {
                        -((k - has.len()) as i32)
                    }
                }
            }
        }
    };
    let line = |l: &GridLine, start: bool| -> Option<i32> {
        match l {
            GridLine::Line(k, name) => Some(nth(*k, *name)),
            GridLine::Name(a) => {
                let ext = Atom::new(&format!("{}{}", a.as_str(), if start { "-start" } else { "-end" }));
                (0..n).find(|&i| names[i as usize].contains(&ext)).or_else(|| Some(nth(1, Some(*a))))
            }
            _ => None,
        }
    };
    let (a, z) = (line(s, true), line(e, false));
    let span_to = |from: i32, k: u32, name: Option<Atom>, fwd: bool| -> i32 {
        match name {
            None => {
                if fwd {
                    from + k as i32
                } else {
                    from - k as i32
                }
            }
            Some(a) => {
                let mut left = k;
                let mut i = from;
                loop {
                    i += if fwd { 1 } else { -1 };
                    if i < 0 || i >= n || names[i as usize].contains(&a) {
                        left -= 1;
                        if left == 0 {
                            return i;
                        }
                    }
                }
            }
        }
    };
    match (a, z) {
        (Some(a), Some(z)) => {
            if a == z {
                (Some(a), 1)
            } else {
                (Some(a.min(z)), (a - z).unsigned_abs())
            }
        }
        (Some(a), None) => match e {
            GridLine::Span(k, name) => {
                let z = span_to(a, *k, *name, true);
                (Some(a), (z - a) as u32)
            }
            _ => (Some(a), 1),
        },
        (None, Some(z)) => match s {
            GridLine::Span(k, name) => {
                let a = span_to(z, *k, *name, false);
                (Some(a), (z - a) as u32)
            }
            _ => (Some(z - 1), 1),
        },
        _ => {
            let sp = |l: &GridLine| if let GridLine::Span(k, None) = l { Some(*k) } else { None };
            (None, sp(s).or(sp(e)).unwrap_or(1).max(1))
        }
    }
}

struct Grid {
    items: Vec<GItem>,
    cols: Vec<Tr>,
    rows: Vec<Tr>,
    names: [Vec<Vec<Atom>>; 2],
    /// First implicit line, relative to the explicit grid.
    lo: [i32; 2],
}

impl Cx<'_> {
    fn grid_setup(&mut self, b: BoxId, cw: Option<f32>, ch: Option<f32>, min_h: Option<f32>, gaps: (f32, f32)) -> Grid {
        let s = self.b(b).style.clone();
        let mut cx = expand(&s.fl.cols, cw, None, gaps.0);
        let mut rx = expand(&s.fl.rows, ch, min_h, gaps.1);
        // Areas extend the explicit grid and name its lines.
        let areas = s.fl.areas.clone();
        while cx.tracks.len() < areas.cols {
            cx.tracks.push(s.fl.auto_cols[(cx.tracks.len() - 0) % s.fl.auto_cols.len()].clone());
            cx.names.push(vec![]);
        }
        while rx.tracks.len() < areas.rows.len() {
            rx.tracks.push(s.fl.auto_rows[rx.tracks.len() % s.fl.auto_rows.len()].clone());
            rx.names.push(vec![]);
        }
        let mut seen: Vec<Atom> = vec![];
        for (r, row) in areas.rows.iter().enumerate() {
            for (c, a) in row.iter().enumerate() {
                let Some(a) = a else { continue };
                if seen.contains(a) {
                    continue;
                }
                seen.push(*a);
                let c1 = row[c..].iter().take_while(|x| *x == &Some(*a)).count() + c;
                let r1 = areas.rows[r..].iter().take_while(|x| x.get(c) == Some(&Some(*a))).count() + r;
                let (st, en) = (Atom::new(&format!("{}-start", a.as_str())), Atom::new(&format!("{}-end", a.as_str())));
                cx.names[c].push(st);
                cx.names[c1].push(en);
                rx.names[r].push(st);
                rx.names[r1].push(en);
            }
        }
        // Placement. Coordinates may be negative until normalised.
        let ids = self.items_in_order(b);
        let colflow = s.fl.flow.column;
        let dense = s.fl.flow.dense;
        // (major, minor): minor is the axis filled first (columns for row flow).
        let minor = if colflow { 1 } else { 0 };
        let mut req: Vec<(BoxId, [(Option<i32>, u32); 2])> = vec![];
        for k in ids {
            let l = self.b(k).style.fl.lines.clone();
            req.push((k, [resolve_lines(&l[1], &l[3], &cx.names), resolve_lines(&l[0], &l[2], &rx.names)]));
        }
        let expl = [cx.tracks.len() as i32, rx.tracks.len() as i32];
        let (mut lo, mut hi) = ([0i32; 2], expl);
        for (_, r) in &req {
            for a in 0..2 {
                match r[a].0 {
                    Some(s) => {
                        lo[a] = lo[a].min(s);
                        hi[a] = hi[a].max(s + r[a].1 as i32);
                    }
                    None => hi[a] = hi[a].max(lo[a] + r[a].1 as i32),
                }
            }
        }
        let major = 1 - minor;
        let mut occ: Occupied = Occupied { lo: lo[minor], hi: hi[minor].max(lo[minor] + 1), rows: Default::default() };
        let mut placed: Vec<Option<[(i32, u32); 2]>> = vec![None; req.len()];
        for (i, (_, r)) in req.iter().enumerate() {
            if let (Some(a), Some(z)) = (r[0].0, r[1].0) {
                let p = [(a, r[0].1), (z, r[1].1)];
                occ.fill(p[major], p[minor]);
                placed[i] = Some(p);
            }
        }
        // Items locked to a major line.
        let mut cursors: crate::atom::FxMap<i32, i32> = Default::default();
        for (i, (_, r)) in req.iter().enumerate() {
            if placed[i].is_none() {
                if let Some(mj) = r[major].0 {
                    let span = r[minor].1;
                    let mut m = if dense { occ.lo } else { *cursors.get(&mj).unwrap_or(&occ.lo) };
                    while !occ.free((mj, r[major].1), (m, span)) {
                        m += 1;
                    }
                    occ.hi = occ.hi.max(m + span as i32);
                    occ.fill((mj, r[major].1), (m, span));
                    cursors.insert(mj, m + span as i32);
                    let mut p = [(0, 0); 2];
                    p[major] = (mj, r[major].1);
                    p[minor] = (m, span);
                    placed[i] = Some(p);
                }
            }
        }
        let (mut cm, mut cn) = (lo[major], occ.lo);
        for (i, (_, r)) in req.iter().enumerate() {
            if placed[i].is_some() {
                continue;
            }
            let (mj_span, mn_span) = (r[major].1, r[minor].1);
            if dense {
                (cm, cn) = (lo[major], occ.lo);
            }
            let p = if let Some(mn) = r[minor].0 {
                if mn < cn {
                    cm += 1;
                }
                cn = mn;
                while !occ.free((cm, mj_span), (mn, mn_span)) {
                    cm += 1;
                }
                (cm, mn)
            } else {
                loop {
                    if cn + mn_span as i32 > occ.hi {
                        cm += 1;
                        cn = occ.lo;
                        if mn_span as i32 > occ.hi - occ.lo {
                            break;
                        }
                        continue;
                    }
                    if occ.free((cm, mj_span), (cn, mn_span)) {
                        break;
                    }
                    cn += 1;
                }
                (cm, cn)
            };
            occ.fill((p.0, mj_span), (p.1, mn_span));
            let mut q = [(0, 0); 2];
            q[major] = (p.0, mj_span);
            q[minor] = (p.1, mn_span);
            placed[i] = Some(q);
            if r[minor].0.is_none() {
                cn = p.1 + mn_span as i32;
            }
        }
        lo = [0, 0];
        hi = expl;
        for p in placed.iter().flatten() {
            for a in 0..2 {
                lo[a] = lo[a].min(p[a].0);
                hi[a] = hi[a].max(p[a].0 + p[a].1 as i32);
            }
        }
        if !req.is_empty() || expl[0] > 0 {
            hi[minor] = hi[minor].max(if req.is_empty() { 0 } else { occ.hi.min(hi[minor].max(1)) });
        }
        let items: Vec<GItem> = req
            .iter()
            .zip(&placed)
            .map(|((k, _), p)| {
                let p = p.unwrap();
                GItem { b: *k, at: [((p[0].0 - lo[0]) as usize, p[0].1 as usize), ((p[1].0 - lo[1]) as usize, p[1].1 as usize)] }
            })
            .collect();
        let build = |ax: &Axis, a: usize, auto: &[Track<Lp>]| -> Vec<Tr> {
            let n = (hi[a] - lo[a]).max(0) as usize;
            let before = (-lo[a]) as usize;
            let mut v: Vec<Tr> = (0..n)
                .map(|i| {
                    let t = if i < before {
                        let k = (before - i - 1) % auto.len();
                        auto[auto.len() - 1 - k].clone()
                    } else if i - before < ax.tracks.len() {
                        ax.tracks[i - before].clone()
                    } else {
                        auto[(i - before - ax.tracks.len()) % auto.len()].clone()
                    };
                    Tr { base: 0.0, limit: 0.0, t, collapsed: false }
                })
                .collect();
            if let Some((s, e)) = ax.fit {
                for i in s + before..e + before {
                    if !items.iter().any(|it| it.at[a].0 <= i && i < it.at[a].0 + it.at[a].1) {
                        v[i].collapsed = true;
                    }
                }
            }
            v
        };
        let cols = build(&cx, 0, &s.fl.auto_cols);
        let rows = build(&rx, 1, &s.fl.auto_rows);
        Grid { items, cols, rows, names: [cx.names, rx.names], lo }
    }

    /// §12.3 track sizing for one axis.
    fn size_tracks(&mut self, tr: &mut [Tr], items: &[GItem], ax: usize, avail: Avail, gap: f32, stretch: bool, col_info: Option<(&[Tr], f32)>, cb_h: Option<f32>) {
        let def = if let Avail::Def(a) = avail { Some(a) } else { None };
        let n_gaps = tr.iter().filter(|t| !t.collapsed).count().saturating_sub(1) as f32;
        // Percentages against an indefinite size behave as auto.
        let br = |b: &Breadth<Lp>| match b {
            Breadth::Lp(l) if l.has_pct() && def.is_none() => Breadth::Auto,
            b => b.clone(),
        };
        for t in tr.iter_mut() {
            t.t.min = br(&t.t.min);
            t.t.max = br(&t.t.max);
            if let Breadth::Fr(_) = t.t.min {
                t.t.min = Breadth::Auto;
            }
            if t.collapsed {
                t.base = 0.0;
                t.limit = 0.0;
                t.t = Track { min: Breadth::Lp(Lp::ZERO), max: Breadth::Lp(Lp::ZERO), fit: None };
                continue;
            }
            t.base = if let Breadth::Lp(l) = &t.t.min { lp(l, def.unwrap_or(0.0)).max(0.0) } else { 0.0 };
            t.limit = match &t.t.max {
                Breadth::Lp(l) => lp(l, def.unwrap_or(0.0)).max(t.base),
                Breadth::Fr(_) => t.base,
                _ => f32::INFINITY,
            };
        }
        let is_fr = |t: &Tr| matches!(t.t.max, Breadth::Fr(_));
        let intrinsic_min = |t: &Tr| !matches!(t.t.min, Breadth::Lp(_));
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|&i| {
            let (s, n) = items[i].at[ax];
            let fr = tr[s..s + n].iter().any(is_fr);
            (fr, n)
        });
        let any_intrinsic = tr.iter().any(|t| intrinsic_min(t) || !matches!(t.t.max, Breadth::Lp(_) | Breadth::Fr(_)));
        if any_intrinsic {
            let mut g0 = 0;
            while g0 < order.len() {
                // Group of items with the same span (and flexibility).
                let key = |i: usize| {
                    let (s, n) = items[i].at[ax];
                    (tr[s..s + n].iter().any(is_fr), n)
                };
                let (fr, n) = key(order[g0]);
                let g1 = (g0..order.len()).find(|&i| key(order[i]).0 != fr || (!fr && key(order[i]).1 != n)).unwrap_or(order.len());
                let group: Vec<usize> = order[g0..g1].to_vec();
                g0 = g1;
                let relevant = |s: usize, n: usize| tr[s..s + n].iter().any(|t| intrinsic_min(t) || !matches!(t.t.max, Breadth::Lp(_) | Breadth::Fr(_)));
                let group: Vec<usize> = group.into_iter().filter(|&i| relevant(items[i].at[ax].0, items[i].at[ax].1)).collect();
                if group.is_empty() {
                    continue;
                }
                let size = |me: &mut Self, i: usize, c: Contrib, tr: &[Tr]| me.grid_contrib(&items[i], ax, c, tr, col_info, gap, def, cb_h);
                // phases: (which tracks, contribution, grows base?)
                type Sel = fn(&Tr) -> bool;
                let min_all: Sel = |t| !matches!(t.t.min, Breadth::Lp(_));
                let min_content: Sel = |t| matches!(t.t.min, Breadth::Min | Breadth::Max);
                let min_max: Sel = |t| matches!(t.t.min, Breadth::Max);
                let max_int: Sel = |t| !matches!(t.t.max, Breadth::Lp(_) | Breadth::Fr(_));
                let max_max: Sel = |t| matches!(t.t.max, Breadth::Max | Breadth::Auto);
                let c1 = match avail {
                    Avail::Min => Contrib::MinC,
                    Avail::Max => Contrib::MaxC,
                    _ => Contrib::Minimum,
                };
                let phases: [(Sel, Contrib, bool); 5] = [(min_all, c1, true), (min_content, Contrib::MinC, true), (min_max, Contrib::MaxC, true), (max_int, Contrib::MinC, false), (max_max, Contrib::MaxC, false)];
                for (pi, (sel, c, base)) in phases.iter().enumerate() {
                    let mut plan = vec![0f32; tr.len()];
                    for &i in &group {
                        let (s, n) = items[i].at[ax];
                        let target: Vec<usize> = (s..s + n).filter(|&k| sel(&tr[k]) && (!fr || is_fr(&tr[k]))).collect();
                        if target.is_empty() {
                            continue;
                        }
                        let sz = size(self, i, *c, tr);
                        let gaps = gap * (tr[s..s + n].iter().filter(|t| !t.collapsed).count().saturating_sub(1)) as f32;
                        let cur = |k: usize| if *base { tr[k].base } else if tr[k].limit.is_finite() { tr[k].limit } else { tr[k].base };
                        let have: f32 = (s..s + n).map(cur).sum::<f32>() + gaps;
                        let mut extra = (sz - have).max(0.0);
                        if extra <= 0.0 {
                            continue;
                        }
                        let mut add = vec![0f32; n];
                        // Distribute up to growth limits first, then beyond.
                        if fr {
                            let f = |k: usize| if let Breadth::Fr(f) = tr[k].t.max { f } else { 0.0 };
                            let sum: f32 = target.iter().map(|&k| f(k)).sum();
                            for &k in &target {
                                add[k - s] += if sum > 0.0 { extra * f(k) / sum } else { extra / target.len() as f32 };
                            }
                        } else {
                            let lim = |k: usize| -> f32 {
                                if *base {
                                    let fit = tr[k].t.fit.as_ref().map(|l| lp(l, def.unwrap_or(0.0)));
                                    match fit {
                                        Some(f) => f.max(tr[k].base).min(tr[k].limit),
                                        None => tr[k].limit,
                                    }
                                } else if tr[k].limit.is_finite() {
                                    if pi == 4 { f32::INFINITY } else { tr[k].limit }
                                } else {
                                    f32::INFINITY
                                }
                            };
                            let mut open: Vec<usize> = target.clone();
                            while extra > EPS / 8.0 && !open.is_empty() {
                                let share = extra / open.len() as f32;
                                let mut next = vec![];
                                for &k in &open {
                                    let room = lim(k) - cur(k) - add[k - s];
                                    if room <= share {
                                        add[k - s] += room.max(0.0);
                                        extra -= room.max(0.0);
                                    } else {
                                        next.push(k);
                                    }
                                }
                                if next.len() == open.len() {
                                    for &k in &open {
                                        add[k - s] += share;
                                    }
                                    extra = 0.0;
                                }
                                open = next;
                            }
                            if extra > EPS / 8.0 && *base {
                                // Beyond limits: tracks with an intrinsic max, or all targets.
                                let mut t2: Vec<usize> = target.iter().copied().filter(|&k| max_int(&tr[k])).collect();
                                if t2.is_empty() {
                                    t2 = target.clone();
                                }
                                for &k in &t2 {
                                    add[k - s] += extra / t2.len() as f32;
                                }
                            }
                        }
                        for (j, a) in add.iter().enumerate() {
                            plan[s + j] = plan[s + j].max(*a);
                        }
                    }
                    for (k, a) in plan.iter().enumerate() {
                        let t = &mut tr[k];
                        if *base {
                            t.base += a;
                            if t.limit < t.base {
                                t.limit = t.base;
                            }
                        } else if *a > 0.0 || (!t.limit.is_finite() && group.iter().any(|&i| items[i].at[ax].0 <= k && k < items[i].at[ax].0 + items[i].at[ax].1) && max_int(t)) {
                            let cur = if t.limit.is_finite() { t.limit } else { t.base };
                            let mut l = cur + a;
                            if let Some(f) = &t.t.fit {
                                l = l.min(lp(f, def.unwrap_or(0.0)).max(t.base));
                            }
                            if t.limit.is_finite() || pi == 4 || matches!(t.t.max, Breadth::Min) || *a > 0.0 {
                                t.limit = l.max(t.base);
                            }
                        }
                    }
                }
            }
        }
        for t in tr.iter_mut() {
            if !t.limit.is_finite() {
                t.limit = t.base;
            }
            t.limit = t.limit.max(t.base);
        }
        // Maximise.
        let gaps = gap * n_gaps;
        match avail {
            Avail::Max => tr.iter_mut().for_each(|t| if !is_fr(t) { t.base = t.limit }),
            Avail::Min => {}
            Avail::Def(a) => {
                let mut free = a - gaps - tr.iter().map(|t| t.base).sum::<f32>();
                while free > EPS {
                    let open: Vec<usize> = (0..tr.len()).filter(|&k| tr[k].limit > tr[k].base + 1e-4).collect();
                    if open.is_empty() {
                        break;
                    }
                    let share = free / open.len() as f32;
                    for k in open {
                        let g = share.min(tr[k].limit - tr[k].base);
                        tr[k].base += g;
                        free -= g;
                    }
                }
            }
        }
        // Flexible tracks.
        if tr.iter().any(is_fr) {
            let fr_size = |tr: &[Tr], range: std::ops::Range<usize>, space: f32| -> f32 {
                let mut inflexible: Vec<bool> = tr[range.clone()].iter().map(|t| !is_fr(t)).collect();
                loop {
                    let mut left = space;
                    let mut sum = 0.0;
                    for (i, t) in tr[range.clone()].iter().enumerate() {
                        if inflexible[i] {
                            left -= t.base;
                        } else if let Breadth::Fr(f) = t.t.max {
                            sum += f;
                        }
                    }
                    let h = left / sum.max(1.0);
                    let mut again = false;
                    for (i, t) in tr[range.clone()].iter().enumerate() {
                        if !inflexible[i] {
                            if let Breadth::Fr(f) = t.t.max {
                                if h * f < t.base - 1e-4 {
                                    inflexible[i] = true;
                                    again = true;
                                }
                            }
                        }
                    }
                    if !again {
                        return h.max(0.0);
                    }
                }
            };
            let fr = match avail {
                Avail::Min => 0.0,
                Avail::Def(a) => fr_size(tr, 0..tr.len(), a - gaps),
                Avail::Max => {
                    let mut f = 0f32;
                    for t in tr.iter() {
                        if let Breadth::Fr(x) = t.t.max {
                            f = f.max(if x > 1.0 { t.base / x } else { t.base });
                        }
                    }
                    for it in items {
                        let (s, n) = it.at[ax];
                        if tr[s..s + n].iter().any(is_fr) {
                            let sz = self.grid_contrib(it, ax, Contrib::MaxC, tr, col_info, gap, def, cb_h);
                            f = f.max(fr_size(tr, s..s + n, sz - gap * (n - 1) as f32));
                        }
                    }
                    f
                }
            };
            for t in tr.iter_mut() {
                if let Breadth::Fr(f) = t.t.max {
                    t.base = t.base.max(fr * f);
                }
            }
        }
        // Stretch `auto` tracks.
        if stretch {
            if let Avail::Def(a) = avail {
                let free = a - gaps - tr.iter().map(|t| t.base).sum::<f32>();
                let autos: Vec<usize> = (0..tr.len()).filter(|&k| matches!(tr[k].t.max, Breadth::Auto) && tr[k].t.fit.is_none() && !tr[k].collapsed).collect();
                if free > 0.0 && !autos.is_empty() {
                    for &k in &autos {
                        tr[k].base += free / autos.len() as f32;
                    }
                }
            }
        }
    }

    fn area(tr: &[Tr], at: (usize, usize), gap: f32) -> f32 {
        let t = &tr[at.0..at.0 + at.1];
        t.iter().map(|t| t.base).sum::<f32>() + gap * t.iter().filter(|t| !t.collapsed).count().saturating_sub(1) as f32
    }

    /// An item's outer size contribution to the tracks it spans.
    #[allow(clippy::too_many_arguments)]
    fn grid_contrib(&mut self, it: &GItem, ax: usize, c: Contrib, tr: &[Tr], cols: Option<(&[Tr], f32)>, gap: f32, def: Option<f32>, cb_h: Option<f32>) -> f32 {
        let s = self.b(it.b).style.clone();
        let (st, n) = it.at[ax];
        let tracks = &tr[st..st + n];
        let v = if ax == 0 {
            let (a, z) = self.outer_intrinsic(it.b);
            match c {
                Contrib::MinC => a,
                Contrib::MaxC => z,
                Contrib::Minimum => {
                    let auto = matches!(&s.bx.width, Size::Auto | Size::Content) || matches!(&s.bx.width, Size::Lp(l) if l.has_pct());
                    if auto && matches!(s.bx.min[0], Size::Auto) {
                        let spans_auto = tracks.iter().any(|t| matches!(t.t.min, Breadth::Auto));
                        let spans_fr = n > 1 && tracks.iter().any(|t| matches!(t.t.max, Breadth::Fr(_)));
                        if self.b(it.b).scrolls() || !spans_auto || spans_fr {
                            let m = |i: usize| s.bx.margin[i].as_ref().map_or(0.0, |m| lp(m, 0.0));
                            m(1) + m(3) + s.bo.w(1) + s.bo.w(3) + lp(&s.bx.padding[1], 0.0) + lp(&s.bx.padding[3], 0.0)
                        } else {
                            a
                        }
                    } else if auto {
                        let m = |i: usize| s.bx.margin[i].as_ref().map_or(0.0, |m| lp(m, 0.0));
                        let bp = s.bo.w(1) + s.bo.w(3) + lp(&s.bx.padding[1], 0.0) + lp(&s.bx.padding[3], 0.0);
                        let mw = match &s.bx.min[0] {
                            Size::Lp(l) => lp(l, 0.0) + if s.bx.sizing == BoxSizing::BorderBox { 0.0 } else { bp },
                            _ => a,
                        };
                        mw.max(bp) + m(1) + m(3)
                    } else {
                        a
                    }
                }
            }
        } else {
            let (ct, cgap) = cols.unwrap();
            let aw = Self::area(ct, it.at[0], cgap);
            let cs = self.grid_cs(it.b, aw, cb_h, None);
            let z = self.measure(it.b, &cs);
            let m = self.b(it.b).margin;
            if c == Contrib::Minimum && self.b(it.b).scrolls() && matches!(s.bx.height, Size::Auto) && matches!(s.bx.min[1], Size::Auto) && tracks.iter().all(|t| matches!(t.t.max, Breadth::Lp(_) | Breadth::Fr(_))) {
                self.bp_h(it.b) + m[0] + m[2]
            } else {
                z.h + m[0] + m[2]
            }
        };
        // Automatic minimums are limited by fixed track maximums.
        if c == Contrib::Minimum && tracks.iter().all(|t| matches!(t.t.max, Breadth::Lp(_)) || t.t.fit.is_some()) {
            let auto = if ax == 0 { matches!(s.bx.width, Size::Auto) } else { matches!(s.bx.height, Size::Auto) };
            if auto {
                let lim: f32 = tracks
                    .iter()
                    .map(|t| match (&t.t.fit, &t.t.max) {
                        (Some(l), _) => lp(l, def.unwrap_or(0.0)),
                        (_, Breadth::Lp(l)) => lp(l, def.unwrap_or(0.0)),
                        _ => 0.0,
                    })
                    .sum::<f32>()
                    + gap * (n - 1) as f32;
                return v.min(lim);
            }
        }
        v
    }

    /// Constraints for laying out an item in an area of width `aw`; heights stay automatic
    /// unless `ah` is given.
    fn grid_cs(&mut self, k: BoxId, aw: f32, cb_h: Option<f32>, ah: Option<f32>) -> Cs {
        self.edges(k, aw);
        let s = self.b(k).style.clone();
        let ps = self.b(self.b(k).parent).style.clone();
        let mut cs = Cs::new(aw, ah.or(cb_h.filter(|_| false)));
        cs.shrink = true;
        let replaced = matches!(self.b(k).kind, Kind::Replaced(_));
        let m = self.b(k).margin;
        let js = Self::self_align(s.fl.justify_self, ps.fl.justify_items).v;
        let has_ratio = s.bx.ratio.ratio.is_some();
        let st = |a: Al| a == Al::Stretch || (a == Al::Normal && !replaced && !has_ratio);
        let al = Self::self_align(s.fl.align_self, ps.fl.align_items).v;
        if matches!(s.bx.width, Size::Auto) && (st(js) || js == Al::Normal && has_ratio && !replaced && matches!(s.bx.height, Size::Auto)) && s.bx.margin[1].is_some() && s.bx.margin[3].is_some() {
            let bp = self.bp_w(k);
            cs.fix_w = Some(self.clamp_w(k, (aw - m[1] - m[3]).max(bp), &cs, bp));
        }
        if let Some(ah) = ah {
            if matches!(s.bx.height, Size::Auto) && st(al) && s.bx.margin[0].is_some() && s.bx.margin[2].is_some() {
                let bp = self.bp_h(k);
                cs.fix_h = Some(self.clamp_h(k, (ah - m[0] - m[2]).max(bp), Some(ah), bp));
            }
        }
        cs
    }

    fn grid_gaps(s: &Style, cw: Option<f32>, ch: Option<f32>) -> (f32, f32) {
        let g = |i: usize, b: Option<f32>| s.fl.gap[i].as_ref().map_or(0.0, |g| g.resolve_opt(b).unwrap_or(0.0)).max(0.0);
        (g(1, cw), g(0, ch))
    }

    pub fn grid_intrinsic(&mut self, b: BoxId) -> (f32, f32) {
        let s = self.b(b).style.clone();
        let gaps = Self::grid_gaps(&s, None, None);
        let mut r = [0.0; 2];
        for (i, av) in [Avail::Min, Avail::Max].into_iter().enumerate() {
            let mut g = self.grid_setup(b, None, None, None, gaps);
            self.size_tracks(&mut g.cols, &g.items, 0, av, gaps.0, false, None, None);
            r[i] = Self::area(&g.cols, (0, g.cols.len()), gaps.0);
        }
        (r[0], r[1].max(r[0]))
    }

    pub fn layout_grid(&mut self, b: BoxId, cs: &Cs) {
        let w = self.used_width_pub(b, cs);
        self.bm(b).w = w;
        let s = self.b(b).style.clone();
        let bp = self.bp_h(b);
        let bx = self.b(b);
        let (x0, y0) = (bx.border[3] + bx.pad[3], bx.border[0] + bx.pad[0]);
        let cw = (w - self.bp_w(b)).max(0.0);
        let def_h = self.definite_h(b, cs).map(|h| (h - bp).max(0.0));
        let gaps = Self::grid_gaps(&s, Some(cw), def_h);
        for i in 0..self.b(b).kids.len() {
            let k = self.b(b).kids[i];
            if self.b(k).is_abs() {
                let k = self.bm(k);
                (k.x, k.y) = (x0, y0);
            }
        }
        let min_h = {
            let m = self.clamp_h(b, 0.0, cs.cb_h, bp) - bp;
            (m > 0.0).then_some(m)
        };
        let mut g = self.grid_setup(b, Some(cw), def_h, min_h, gaps);
        let jst = matches!(s.fl.justify_content.v, Al::Normal | Al::Stretch);
        let ast = matches!(s.fl.align_content.v, Al::Normal | Al::Stretch);
        self.size_tracks(&mut g.cols, &g.items, 0, Avail::Def(cw), gaps.0, jst, None, None);
        let av = def_h.map_or(Avail::Max, Avail::Def);
        self.size_tracks(&mut g.rows, &g.items, 1, av, gaps.1, ast, Some((&g.cols, gaps.0)), def_h);
        let mut content = Self::area(&g.rows, (0, g.rows.len()), gaps.1);
        let mut inner_h = def_h.unwrap_or_else(|| self.clamp_h(b, content + bp, cs.cb_h, bp) - bp);
        if def_h.is_none() && (inner_h - content).abs() > EPS && g.rows.iter().any(|t| matches!(t.t.max, Breadth::Fr(_) | Breadth::Auto)) {
            let mut g2 = self.grid_setup(b, Some(cw), def_h, min_h, gaps);
            std::mem::swap(&mut g.rows, &mut g2.rows);
            self.size_tracks(&mut g.rows, &g.items, 1, Avail::Def(inner_h), gaps.1, ast, Some((&g.cols, gaps.0)), None);
            content = Self::area(&g.rows, (0, g.rows.len()), gaps.1);
            inner_h = inner_h.max(0.0);
        }
        self.bm(b).h = inner_h + bp;
        self.bm(b).mb = Strut::of(self.b(b).margin[2]);
        // Track positions.
        let rtl = s.text.direction == Direction::Rtl;
        let positions = |tr: &[Tr], al: Align, size: f32, gap: f32| -> Vec<f32> {
            let used = Self::area(tr, (0, tr.len()), gap);
            let n = tr.iter().filter(|t| !t.collapsed).count();
            let (o, ex) = distribute(al, size - used, n.max(1), true);
            let mut p = o;
            let mut v = vec![];
            for t in tr {
                v.push(p);
                if !t.collapsed {
                    p += t.base + gap + ex;
                }
            }
            v
        };
        let mut jc = s.fl.justify_content;
        if rtl {
            jc.v = match jc.v {
                Al::Left => Al::End,
                Al::Right => Al::Start,
                v => v,
            };
        }
        let xs = positions(&g.cols, jc, cw, gaps.0);
        let ys = positions(&g.rows, s.fl.align_content, inner_h, gaps.1);
        let _ = content;
        if !self.measuring {
            self.abs_areas(b, &g, &xs, &ys, rtl, cw, (x0, y0));
        }
        // Baseline groups per row.
        let mut row_base = vec![0f32; g.rows.len()];
        let align_of = |me: &Self, k: BoxId| Self::self_align(me.b(k).style.fl.align_self, s.fl.align_items);
        for it in &g.items {
            if align_of(self, it.b).v == Al::Baseline {
                let aw = Self::span_len(&xs, &g.cols, it.at[0]);
                let c = self.grid_cs(it.b, aw, None, None);
                let z = self.measure(it.b, &c);
                let base = if z.base.is_nan() { z.h } else { z.base } + self.b(it.b).margin[0];
                let r = it.at[1].0;
                row_base[r] = row_base[r].max(base);
            }
        }
        let mut first_base = f32::NAN;
        for it in &g.items {
            let k = it.b;
            let aw = Self::span_len(&xs, &g.cols, it.at[0]);
            let ah = Self::span_len(&ys, &g.rows, it.at[1]);
            let mut ax = xs[it.at[0].0];
            if rtl {
                ax = cw - ax - aw;
            }
            let ay = ys[it.at[1].0];
            let to = self.grid_cs(k, aw, None, Some(ah));
            let from = self.grid_cs(k, aw, None, None);
            if self.measuring {
                self.skipped = true;
                self.measure(k, &to);
            } else if to.fix_h.is_some() && from.fix_w == to.fix_w {
                let mut to2 = to;
                // The measuring pass had no definite containing block height.
                let b = self.b(k);
                if b.kind == Kind::Block && !b.flags.dep_h {
                    to2.cb_h = from.cb_h;
                    self.relayout(k, &from, &to2);
                    if self.b(k).flags.dep_h {
                        self.layout(k, &to, None);
                    }
                } else {
                    self.layout(k, &to, None);
                }
            } else {
                self.layout(k, &to, None);
            }
            let st = self.b(k).style.clone();
            let m = self.b(k).margin;
            let (iw, ih) = (self.b(k).w, self.b(k).h);
            let js = Self::self_align(st.fl.justify_self, s.fl.justify_items);
            let als = align_of(self, k);
            let item_rtl = st.text.direction == Direction::Rtl;
            let pos = |al: Align, free: f32, a0: bool, a1: bool, m0: f32, rtl: bool, own_rtl: bool| -> f32 {
                match (a0, a1) {
                    (true, true) => return m0 + free.max(0.0) / 2.0,
                    (true, false) => return m0 + free.max(0.0),
                    (false, true) => return m0 + if rtl && free < 0.0 { free } else { 0.0 },
                    _ => {}
                }
                let f = if al.safe { free.max(0.0) } else { free };
                let end = match al.v {
                    Al::Center => return m0 + f / 2.0,
                    Al::End | Al::FlexEnd => !rtl,
                    Al::Right => true,
                    Al::Left => false,
                    Al::SelfStart => own_rtl,
                    Al::SelfEnd => !own_rtl,
                    _ => rtl,
                };
                if end {
                    m0 + f
                } else {
                    m0
                }
            };
            let x = ax + pos(js, aw - iw - m[1] - m[3], st.bx.margin[3].is_none(), st.bx.margin[1].is_none(), m[3], rtl, item_rtl);
            let mut y = ay + pos(als, ah - ih - m[0] - m[2], st.bx.margin[0].is_none(), st.bx.margin[2].is_none(), m[0], false, false);
            let ib = self.b(k).base;
            if als.v == Al::Baseline {
                y = ay + row_base[it.at[1].0] - if ib.is_nan() { ih } else { ib };
            }
            self.place(k, x0 + x, y0 + y, aw, Some(ah));
            if first_base.is_nan() && it.at[1].0 == 0 {
                first_base = y0 + y + if ib.is_nan() { ih } else { ib };
            }
        }
        let bx = self.bm(b);
        bx.base = first_base;
        bx.base_last = first_base;
    }
    /// Containing blocks of absolutely positioned children that name grid lines.
    #[allow(clippy::too_many_arguments)]
    fn abs_areas(&mut self, b: BoxId, g: &Grid, xs: &[f32], ys: &[f32], rtl: bool, cw: f32, o: (f32, f32)) {
        for i in 0..self.b(b).kids.len() {
            let k = self.b(b).kids[i];
            if !self.b(k).is_abs() {
                continue;
            }
            let l = self.b(k).style.fl.lines.clone();
            self.l.grid_areas.remove(&k);
            if l.iter().all(|l| matches!(l, GridLine::Auto | GridLine::Span(..))) {
                continue;
            }
            // Offsets of the start and end edges from the content box; None = padding edge.
            let edge = |a: usize| -> [Option<f32>; 2] {
                let (s, e, p, tr) = if a == 0 { (&l[1], &l[3], xs, &g.cols) } else { (&l[0], &l[2], ys, &g.rows) };
                let (Some(st), n) = resolve_lines(s, e, &g.names[a]) else { return [None, None] };
                let count = tr.len() as i32;
                let ok = |i: i32| (0..=count).contains(&i).then_some(i as usize);
                let auto = |l: &GridLine| *l == GridLine::Auto;
                let (i, j) = (st - g.lo[a], st - g.lo[a] + n as i32);
                [
                    ok(i).filter(|_| !auto(s) && count > 0).map(|i| if i < tr.len() { p[i] } else { p[i - 1] + tr[i - 1].base }),
                    ok(j).filter(|_| !auto(e) && count > 0).map(|j| if j > 0 { p[j - 1] + tr[j - 1].base } else { p[0] }),
                ]
            };
            let (h, v) = (edge(0), edge(1));
            let bx = self.b(b);
            let pr = bx.padding_rect();
            let (mut x, mut z) = (h[0].map(|v| v + o.0), h[1].map(|v| v + o.0));
            if rtl {
                (x, z) = (h[1].map(|v| o.0 + cw - v), h[0].map(|v| o.0 + cw - v));
            }
            let (x, z) = (x.unwrap_or(pr.x), z.unwrap_or(pr.right()));
            let (y, w) = (v[0].map_or(pr.y, |v| v + o.1), v[1].map_or(pr.bottom(), |v| v + o.1));
            self.l.grid_areas.insert(k, Rect::new(x, y, (z - x).max(0.0), (w - y).max(0.0)));
        }
    }
    fn span_len(pos: &[f32], tr: &[Tr], at: (usize, usize)) -> f32 {
        let e = at.0 + at.1 - 1;
        pos[e] + tr[e].base - pos[at.0]
    }
}

/// Which cells are taken, per major line.
struct Occupied {
    lo: i32,
    hi: i32,
    rows: crate::atom::FxMap<i32, Vec<(i32, i32)>>,
}
impl Occupied {
    fn free(&self, mj: (i32, u32), mn: (i32, u32)) -> bool {
        (mj.0..mj.0 + mj.1 as i32).all(|r| self.rows.get(&r).is_none_or(|v| v.iter().all(|&(a, z)| z <= mn.0 || a >= mn.0 + mn.1 as i32)))
    }
    fn fill(&mut self, mj: (i32, u32), mn: (i32, u32)) {
        for r in mj.0..mj.0 + mj.1 as i32 {
            self.rows.entry(r).or_default().push((mn.0, mn.0 + mn.1 as i32));
        }
    }
}
