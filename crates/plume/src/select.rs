//! Text positions: caret geometry, hit testing, page selection and find-in-page.
use crate::dom::NodeId;
use crate::layout::inline::{Ifc, FK};
use crate::css::props::{Overflow, Position};
use crate::layout::abs::{contains_abs, contains_fixed, has_transform};
use crate::layout::{BoxId, Rect, NO_BOX};
use crate::paint::{box_transform, Mat};
use crate::page::Page;

/// A place in the laid-out text: a box with inline content, and a byte offset in its text.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Pos(pub BoxId, pub usize);

/// Offset of the glyph boundary nearest to `x` (relative to the box) on a fragment.
fn frag_offset(ifc: &Ifc, i: usize, x: f32) -> Option<usize> {
    let f = &ifc.frags[i];
    let FK::Text { piece, g0, g1 } = f.k else { return None };
    let (a, z) = ifc.frag_bytes(f)?;
    let it = &ifc.items[piece as usize];
    let Some(sh) = &it.shaped else { return Some(a) };
    let ls = ifc.spans[it.span as usize].style.font.letter_spacing;
    let mut at = f.x;
    let g = &sh.glyphs[g0 as usize..g1 as usize];
    for (k, q) in g.iter().enumerate() {
        let w = q.advance + if q.first { ls } else { 0.0 };
        if x < at + w / 2.0 {
            return Some((it.start as usize + q.cluster as usize).clamp(a, z));
        }
        at += w;
        if k + 1 == g.len() {
            return Some(z);
        }
    }
    Some(z)
}

impl Page {
    /// How a box is shown: the map from its own coordinates to the viewport, with scrolling,
    /// sticky positions and transforms applied, and what the boxes around it leave visible.
    /// `inner` is for its contents, which its own scrolling moves too. Follows `paint::build`.
    pub fn place(&self, b: BoxId, inner: bool) -> (Mat, Rect) {
        let l = self.layout.as_ref().unwrap();
        let mut chain = vec![b];
        while l.b(chain[chain.len() - 1]).parent != NO_BOX {
            chain.push(l.b(chain[chain.len() - 1]).parent);
        }
        let port = Rect::new(0.0, 0.0, self.env.width, self.env.height);
        #[derive(Clone, Copy)]
        struct At {
            s: (f32, f32),
            clip: Rect,
        }
        let page = At { s: self.scroll, clip: port };
        let (mut at, mut abs, mut fix) = (page, page, At { s: (0.0, 0.0), clip: port });
        let (mut x, mut y, mut m) = (0.0, 0.0, Mat::ID);
        let mut view = (port, self.scroll);
        for (i, &k) in chain.iter().enumerate().rev() {
            let bx = l.b(k);
            let s = &bx.style;
            if bx.is_abs() {
                at = if s.bx.position == Position::Fixed { fix } else { abs };
            }
            if s.bx.position == Position::Sticky && bx.parent != NO_BOX {
                let d = crate::paint::build::stick(bx, l.b(bx.parent), view.0, (x - view.1 .0, y - view.1 .1));
                (x, y) = (x + d.0, y + d.1);
            }
            (x, y) = (x + bx.x, y + bx.y);
            let r = Rect::new(x - at.s.0, y - at.s.1, bx.w, bx.h);
            if has_transform(s) {
                m = m.mul(&box_transform(s, &r));
            }
            if i == 0 && !inner {
                break;
            }
            if bx.clips() && !bx.flags.root {
                let o = s.bx.overflow;
                let pr = bx.padding_rect().offset(r.x, r.y);
                let mut c = if bx.flags.text_control { bx.content_rect().offset(r.x, r.y) } else { pr };
                if o[0] == Overflow::Visible {
                    (c.x, c.w) = (-1e6, 2e6);
                }
                if o[1] == Overflow::Visible {
                    (c.y, c.h) = (-1e6, 2e6);
                }
                at.clip = at.clip.intersect(&m.bounds(&c));
                if bx.scrolls() {
                    let o = if bx.node.is_some() { self.scrolls.get(&bx.node).copied().unwrap_or((0.0, 0.0)) } else { (0.0, 0.0) };
                    at.s = (at.s.0 + o.0.min(bx.scroll.0 - pr.w).max(0.0), at.s.1 + o.1.min(bx.scroll.1 - pr.h).max(0.0));
                    view = (pr, at.s);
                }
            }
            if contains_abs(s) {
                abs = at;
            }
            if contains_fixed(s) {
                fix = at;
            }
        }
        (m.mul(&Mat::translate(x - at.s.0, y - at.s.1)), at.clip)
    }
    /// Where an element is shown, in viewport coordinates.
    pub fn client_rect(&self, n: NodeId) -> Option<Rect> {
        if let Some(b) = self.box_of(n) {
            let bx = self.layout.as_ref()?.b(b);
            return Some(self.place(b, false).0.bounds(&Rect::new(0.0, 0.0, bx.w, bx.h)));
        }
        let mut out: Option<Rect> = None;
        self.inline_rects(n, |b, r| {
            let q = self.place(b, true).0.bounds(&r);
            out = Some(out.map_or(q, |o| o.union(&q)));
        });
        out
    }
    pub fn field_box(&self, n: NodeId) -> Option<BoxId> {
        let l = self.layout.as_ref()?;
        let b = self.box_of(n)?;
        if l.b(b).ifc.is_some() {
            return Some(b);
        }
        l.b(b).kids.iter().copied().find(|&k| l.b(k).ifc.is_some())
    }
    /// The caret of the focused field: x, top and height in viewport coordinates.
    pub fn caret_rect(&self) -> Option<(f32, f32, f32)> {
        let (n, at) = self.caret?;
        let b = self.field_box(n)?;
        let (x, y, h) = crate::paint::build::caret_pos(self.layout.as_ref()?.b(b).ifc.as_ref()?, at);
        let r = self.place(b, true).0.bounds(&Rect::new(x, y, 1.0, h));
        Some((r.x, r.y, r.h))
    }
    /// Byte offset in a field's value nearest to a viewport point.
    pub fn offset_at(&self, n: NodeId, x: f32, y: f32) -> Option<usize> {
        let b = self.field_box(n)?;
        if self.value(n).is_empty() {
            return Some(0);
        }
        let o = self.near(b, x, y)?;
        let pw = self.doc.elem(n).is_some_and(|e| e.is(crate::atom::t::input) && crate::forms::input_type(e) == "password");
        let v = self.value(n);
        Some(if pw { v.char_indices().nth(o / 3).map_or(v.len(), |c| c.0) } else { o.min(v.len()) })
    }
    fn near(&self, b: BoxId, x: f32, y: f32) -> Option<usize> {
        let ifc = self.layout.as_ref()?.b(b).ifc.as_ref()?;
        let (x, y) = self.place(b, true).0.invert()?.pt(x, y);
        let m = &ifc.spans[0].m;
        // The line closest to y, then the fragment closest to x.
        let line = ifc.lines.iter().filter(|l| l.f1 > l.f0).min_by(|p, q| {
            let d = |l: &crate::layout::inline::Line| { let (t, b) = (l.base - m.ascent, l.base + m.descent); if y < t { t - y } else if y > b { y - b } else { 0.0 } };
            d(p).total_cmp(&d(q))
        })?;
        let f = (line.f0 as usize..line.f1 as usize).filter(|&i| matches!(ifc.frags[i].k, FK::Text { .. })).min_by(|&p, &q| {
            let d = |i: usize| { let f = &ifc.frags[i]; if x < f.x { f.x - x } else if x > f.x + f.w { x - f.x - f.w } else { 0.0 } };
            d(p).total_cmp(&d(q))
        })?;
        frag_offset(ifc, f, x)
    }
    /// The text position nearest to a viewport point.
    pub fn pos_at(&self, x: f32, y: f32) -> Option<Pos> {
        let l = self.layout.as_ref()?;
        let mut best: Option<(f32, BoxId)> = None;
        for (i, b) in l.boxes.iter().enumerate() {
            let Some(ifc) = &b.ifc else { continue };
            if ifc.no_lines() || b.flags.text_control || b.w <= 0.0 {
                continue;
            }
            let (m, clip) = self.place(i as BoxId, true);
            let r = m.bounds(&Rect::new(0.0, 0.0, b.w, b.h)).intersect(&clip);
            if r.w <= 0.0 || r.h <= 0.0 {
                continue;
            }
            let dx = (r.x - x).max(x - r.right()).max(0.0);
            let dy = (r.y - y).max(y - r.bottom()).max(0.0);
            let d = dy * 4.0 + dx;
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, i as BoxId));
            }
        }
        let b = best?.1;
        Some(Pos(b, self.near(b, x, y)?))
    }
    /// Rectangles covering a range of text, in viewport coordinates.
    pub fn range_rects(&self, a: Pos, z: Pos) -> Vec<Rect> {
        let (a, z) = if a <= z { (a, z) } else { (z, a) };
        let mut out = vec![];
        let Some(l) = &self.layout else { return out };
        for b in a.0..=z.0.min(l.boxes.len() as BoxId - 1) {
            let bx = l.b(b);
            let Some(ifc) = &bx.ifc else { continue };
            if bx.flags.text_control && a.0 != z.0 {
                continue;
            }
            let from = if b == a.0 { a.1 } else { 0 };
            let to = if b == z.0 { z.1 } else { usize::MAX };
            let (m, clip) = self.place(b, true);
            if clip.w <= 0.0 || clip.h <= 0.0 {
                continue;
            }
            for f in ifc.frags.iter() {
                let FK::Text { piece, g0, g1 } = f.k else { continue };
                let Some((s, e)) = ifc.frag_bytes(f) else { continue };
                if e <= from || s >= to {
                    continue;
                }
                let it = &ifc.items[piece as usize];
                let sp = &ifc.spans[it.span as usize];
                let (mut x0, mut x1) = (f.x, f.x + f.w);
                if let (Some(sh), true) = (&it.shaped, s < from || e > to) {
                    (x0, x1) = (f32::MAX, f32::MIN);
                    let mut x = f.x;
                    for g in &sh.glyphs[g0 as usize..g1 as usize] {
                        let w = g.advance + if g.first { sp.style.font.letter_spacing } else { 0.0 };
                        let c = it.start as usize + g.cluster as usize;
                        if c >= from && c < to {
                            x0 = x0.min(x);
                            x1 = x1.max(x + w);
                        }
                        x += w;
                    }
                }
                if x1 > x0 {
                    let r = m.bounds(&Rect::new(x0, f.y - sp.m.ascent, x1 - x0, sp.m.ascent + sp.m.descent)).intersect(&clip);
                    if r.w > 0.0 && r.h > 0.0 {
                        out.push(r);
                    }
                }
            }
        }
        out
    }
    pub fn range_text(&self, a: Pos, z: Pos) -> String {
        let (a, z) = if a <= z { (a, z) } else { (z, a) };
        let mut out = String::new();
        let Some(l) = &self.layout else { return out };
        for b in a.0..=z.0.min(l.boxes.len() as BoxId - 1) {
            let bx = l.b(b);
            let Some(ifc) = &bx.ifc else { continue };
            if ifc.no_lines() || bx.flags.text_control {
                continue;
            }
            let s = if b == a.0 { a.1 } else { 0 }.min(ifc.text.len());
            let e = if b == z.0 { z.1.min(ifc.text.len()) } else { ifc.text.len() };
            if let Some(t) = ifc.text.get(s..e.max(s)) {
                if !out.is_empty() && !t.is_empty() {
                    out.push('\n');
                }
                out.extend(t.chars().filter(|c| !matches!(c, '\u{fffc}' | '\u{200b}')));
            }
        }
        out
    }
    pub fn selection_text(&self) -> String {
        self.selection.map_or(String::new(), |(a, b)| self.range_text(a, b))
    }
    pub fn select_all(&mut self) {
        let Some(l) = &self.layout else { return };
        let ok = |b: &&crate::layout::LBox| b.ifc.as_ref().is_some_and(|i| !i.no_lines()) && !b.flags.text_control;
        let a = l.boxes.iter().position(|b| ok(&b));
        let z = l.boxes.iter().rposition(|b| ok(&b));
        if let (Some(a), Some(z)) = (a, z) {
            self.selection = Some((Pos(a as BoxId, 0), Pos(z as BoxId, l.boxes[z].ifc.as_ref().unwrap().text.len())));
        }
    }
    /// Select the word or the whole block at a position.
    pub fn select_unit(&mut self, p: Pos, block: bool) {
        let Some(ifc) = self.layout.as_ref().and_then(|l| l.b(p.0).ifc.as_ref()) else { return };
        let t = &ifc.text;
        let (mut a, mut z) = (0, t.len());
        if !block {
            let at = p.1.min(t.len());
            let w = |c: char| c.is_alphanumeric() || c == '_';
            let cjk = |c: char| matches!(c as u32, 0x3040..=0x9fff | 0xac00..=0xd7a3);
            let c = t[at..].chars().next().unwrap_or(' ');
            if cjk(c) || !w(c) {
                (a, z) = (at, at + c.len_utf8().min(t.len() - at));
            } else {
                a = t[..at].char_indices().rev().take_while(|x| w(x.1) && !cjk(x.1)).last().map_or(at, |x| x.0);
                z = at + t[at..].char_indices().find(|x| !w(x.1) || cjk(x.1)).map_or(t.len() - at, |x| x.0);
            }
        }
        self.selection = Some((Pos(p.0, a), Pos(p.0, z)));
    }
    /// Every occurrence of `q`, ignoring case.
    pub fn find(&self, q: &str) -> Vec<(Pos, Pos)> {
        let q = q.to_lowercase();
        let mut out = vec![];
        let Some(l) = &self.layout else { return out };
        if q.is_empty() {
            return out;
        }
        for (i, b) in l.boxes.iter().enumerate() {
            let Some(ifc) = &b.ifc else { continue };
            if ifc.no_lines() {
                continue;
            }
            let low = ifc.text.to_lowercase();
            if low.len() != ifc.text.len() {
                // Case folding moved bytes: compare without folding.
                for (k, m) in ifc.text.match_indices(&*q) {
                    out.push((Pos(i as BoxId, k), Pos(i as BoxId, k + m.len())));
                }
                continue;
            }
            for (k, m) in low.match_indices(&*q) {
                out.push((Pos(i as BoxId, k), Pos(i as BoxId, k + m.len())));
            }
        }
        out
    }
    /// Scroll so that a range is comfortably visible.
    pub fn reveal(&mut self, a: Pos, z: Pos) -> bool {
        let Some(l) = &self.layout else { return false };
        let y = l.abs_pos(a.0).1;
        self.scroll_to(self.scroll.0, y - self.env.height / 3.0);
        if let Some(r) = self.range_rects(a, z).first().copied() {
            if r.y < 60.0 || r.bottom() > self.env.height - 60.0 {
                return self.scroll_to(self.scroll.0, self.scroll.1 + r.y - self.env.height / 3.0);
            }
        }
        true
    }
}
