//! Box generation: DOM + cascade -> box tree, with anonymous boxes, pseudo-elements, counters,
//! quotes and markers.
use super::inline::{IfcBuilder, Ifc};
use super::lists::{counter_text, suffix};
use super::*;
use crate::atom::{t, Atom};
use crate::css::selector::PseudoEl;
use crate::css::values::Len;
use crate::style::{hints, Styler};

pub struct Builder<'a, 's> {
    /// Element whose `::first-letter` is still to be placed.
    letter: Option<NodeId>,
    /// Elements of the top layer met so far, with their parents' styles.
    over: Vec<(NodeId, Rc<Style>)>,
    /// The next element is being put into the top layer.
    lift: bool,
    pub st: &'s mut Styler<'a>,
    pub env: &'a dyn LayoutEnv,
    boxes: Vec<LBox>,
    counters: Vec<(Atom, u32, i32)>,
    level: u32,
    quote_depth: i32,
    inline_cbs: Vec<(BoxId, NodeId)>,
    /// Text of form controls edited by the user, by node.
    pub values: &'a crate::atom::FxMap<NodeId, String>,
}

/// Content being collected for a block container.
struct Flow {
    id: BoxId,
    kids: Vec<BoxId>,
    inl: Option<IfcBuilder>,
    /// Open inline elements: style, node.
    open: Vec<(Rc<Style>, NodeId)>,
    /// Consecutive table-internal boxes awaiting an anonymous table.
    parts: Vec<BoxId>,
    /// Flex/grid container: children are items, text is wrapped.
    items: bool,
    /// Table, row group or row: whitespace is dropped.
    table: bool,
}

fn internal_table(d: Display) -> bool {
    use Display::*;
    matches!(d, RowGroup | HeaderGroup | FooterGroup | Row | Cell | Column | ColumnGroup | Caption)
}

pub fn kind_of(d: Display) -> Kind {
    use Display::*;
    match d {
        Flex | InlineFlex => Kind::Flex,
        Grid | InlineGrid => Kind::Grid,
        Table | InlineTable => Kind::Table,
        RowGroup | HeaderGroup | FooterGroup => Kind::RowGroup,
        Row => Kind::Row,
        Cell => Kind::Cell,
        Column => Kind::Column,
        ColumnGroup => Kind::ColumnGroup,
        Caption => Kind::Caption,
        _ => Kind::Block,
    }
}

pub fn build<'a>(st: &mut Styler<'a>, env: &'a dyn LayoutEnv, values: &'a crate::atom::FxMap<NodeId, String>, vw: f32, vh: f32) -> Layout {
    let doc = st.m.doc;
    let quirks = doc.quirks == Quirks::Yes;
    let mut b = Builder { st, env, boxes: vec![], counters: vec![], level: 0, quote_depth: 0, inline_cbs: vec![], values, letter: None, over: vec![], lift: false };
    let mut root = NO_BOX;
    if let Some(r) = doc.root_element() {
        let init = Rc::new(initial());
        let s = b.st.style_element(r, &init);
        b.st.units(&s);
        if s.bx.display != Display::None {
            let mut flow = Flow { id: NO_BOX, kids: vec![], inl: None, open: vec![], parts: vec![], items: false, table: false };
            b.element_with(r, s, &mut flow);
            if let Some(&k) = flow.kids.first() {
                root = k;
                b.boxes[k as usize].flags.root = true;
            }
        }
    }
    let mut boxes = b.boxes;
    boxes.shrink_to_fit();
    Layout { boxes, root, vw, vh, quirks, inline_cbs: b.inline_cbs, grid_areas: Default::default() }
}

impl<'a> Builder<'a, '_> {
    fn new_box(&mut self, node: NodeId, style: Rc<Style>, kind: Kind, parent: BoxId) -> BoxId {
        let mut b = LBox::new(node, style, kind, parent);
        b.flags.anon = node.is_none();
        let doc = self.st.m.doc;
        b.flags.body = doc.is_html(node, t::body) && doc.root_element() == Some(doc.node(node).parent);
        self.boxes.push(b);
        (self.boxes.len() - 1) as BoxId
    }

    // ---- counters ----

    fn enter(&mut self, s: &Style, node: NodeId) {
        let lvl = self.level;
        let mut list_reset = None;
        let mut li_value = None;
        let doc = self.st.m.doc;
        let li = Atom::new("list-item");
        if let Some(e) = doc.elem(node) {
            if e.is(t::ol) {
                let rev = e.attr(t::reversed).is_some();
                let start = e.attr(t::start).and_then(hints::int);
                let n = if rev { doc.children(node).filter(|&c| doc.is_html(c, t::li)).count() as i32 } else { 0 };
                list_reset = Some(match (start, rev) {
                    (Some(s), true) => s + 1,
                    (Some(s), false) => s - 1,
                    (None, true) => n + 1,
                    _ => 0,
                });
            }
            if e.is(t::li) {
                li_value = e.attr(t::value).and_then(hints::int);
            }
        }
        for (n, v) in s.ct.reset.iter() {
            let v = if *n == li { list_reset.unwrap_or(*v) } else { *v };
            self.counters.retain(|c| !(c.0 == *n && c.1 == lvl));
            self.counters.push((*n, lvl, v));
        }
        for (n, v) in s.ct.increment.iter() {
            self.counter_mut(*n, lvl, |c| c.saturating_add(*v));
        }
        let is_li = matches!(s.bx.display, Display::ListItem | Display::InlineListItem);
        if is_li && !s.ct.increment.iter().any(|c| c.0 == li) {
            let rev = node.is_some() && doc.elem(doc.node(node).parent).is_some_and(|e| e.is(t::ol) && e.attr(t::reversed).is_some());
            self.counter_mut(li, lvl, |c| c + if rev { -1 } else { 1 });
        }
        if let Some(v) = li_value {
            self.counter_mut(li, lvl, |_| v);
        }
        for (n, v) in s.ct.set.iter() {
            self.counter_mut(*n, lvl, |_| *v);
        }
    }
    fn counter_mut(&mut self, n: Atom, lvl: u32, f: impl Fn(i32) -> i32) {
        match self.counters.iter_mut().rfind(|c| c.0 == n) {
            Some(c) => c.2 = f(c.2),
            None => self.counters.push((n, lvl, f(0))),
        }
    }
    fn counter(&self, n: Atom) -> i32 {
        self.counters.iter().rfind(|c| c.0 == n).map_or(0, |c| c.2)
    }

    // ---- elements ----

    fn children(&mut self, node: NodeId, s: &Rc<Style>, flow: &mut Flow) {
        let doc = self.st.m.doc;
        self.level += 1;
        self.pseudo(node, PseudoEl::Before, s, flow);
        let closed_details = doc.is_html(node, t::details) && doc.attr(node, t::open).is_none();
        let first_summary = if closed_details { doc.children(node).find(|&c| doc.is_html(c, t::summary)) } else { None };
        for c in doc.children(node) {
            if closed_details && Some(c) != first_summary {
                continue;
            }
            match &doc.node(c).data {
                NodeData::Text(text) => self.text(text, c, s, flow),
                NodeData::Element(_) => self.element(c, s, flow),
                _ => {}
            }
        }
        self.pseudo(node, PseudoEl::After, s, flow);
        self.level -= 1;
        let lvl = self.level;
        self.counters.retain(|c| c.1 <= lvl);
    }

    fn element(&mut self, n: NodeId, parent: &Rc<Style>, flow: &mut Flow) {
        let doc = self.st.m.doc;
        if !doc.over.is_empty() && !std::mem::take(&mut self.lift) && doc.over.iter().any(|o| o.0 == n) && doc.root_element() != Some(n) {
            // The top layer comes last, outside of everything.
            self.over.push((n, parent.clone()));
            return;
        }
        let s = self.st.style_element(n, parent);
        if s.bx.display == Display::None {
            return;
        }
        self.element_with(n, s, flow);
    }

    fn element_with(&mut self, n: NodeId, s: Rc<Style>, flow: &mut Flow) {
        let doc = self.st.m.doc;
        let e = doc.elem(n).unwrap();
        self.enter(&s, n);
        let d = s.bx.display;
        if d == Display::Contents {
            if !is_replaced(e) {
                self.children(n, &s, flow);
            }
            return;
        }
        if e.is(t::br) {
            self.letter = None;
            self.inl(flow).br(&s);
            return;
        }
        if e.is(t::wbr) {
            self.inl(flow).wbr();
            return;
        }
        if let Some((rep, natural)) = self.replaced(n, e, &s) {
            let id = self.new_box(n, s, Kind::Replaced(rep), flow.id);
            self.boxes[id as usize].natural = natural;
            if self.boxes[id as usize].in_flow() {
                self.letter = None;
            }
            self.attach(id, flow);
            return;
        }
        let control = e.ns == Ns::Html && matches!(e.name, t::input | t::select | t::textarea | t::button);
        if d == Display::Inline && !control && s.bx.float == Float::None {
            self.close_parts(flow);
            self.inl(flow);
            flow.open.push((s.clone(), n));
            self.inl(flow).open(s.clone(), n, true);
            if e.is(t::img) {
                // Broken image: show the alternative text.
                self.text(e.attr(t::alt).unwrap_or(""), n, &s, flow);
            }
            self.children(n, &s, flow);
            flow.open.pop();
            self.inl(flow).close(true);
            return;
        }
        let kind = kind_of(d);
        let id = self.new_box(n, s.clone(), kind, flow.id);
        if e.ns == Ns::Html {
            let a = |a| e.attr(a).and_then(hints::int);
            match e.name {
                t::td | t::th => self.boxes[id as usize].spans = (a(t::colspan).unwrap_or(1).clamp(1, 1000) as u32, a(t::rowspan).unwrap_or(1).clamp(0, 65534) as u32),
                t::col | t::colgroup => self.boxes[id as usize].spans = (a(t::span).unwrap_or(1).clamp(1, 1000) as u32, 1),
                _ => {}
            }
        }
        if control {
            self.control(id, n, e, &s);
        } else {
            self.fill(id, n, &s);
        }
        self.attach(id, flow);
    }

    /// Generate the contents of box `id` from the children of `n`.
    fn fill(&mut self, id: BoxId, n: NodeId, s: &Rc<Style>) {
        let kind = self.boxes[id as usize].kind.clone();
        let mut flow = Flow {
            id,
            kids: vec![],
            inl: None,
            open: vec![],
            parts: vec![],
            items: matches!(kind, Kind::Flex | Kind::Grid),
            table: matches!(kind, Kind::Table | Kind::RowGroup | Kind::Row),
        };
        if matches!(s.bx.display, Display::ListItem | Display::InlineListItem) {
            self.marker(id, n, s, &mut flow);
        }
        // Which `::first-letter` the first text found belongs to.
        let outer = self.letter;
        let same_line = matches!(kind, Kind::Block) && matches!(s.bx.display, Display::Block | Display::ListItem) && s.bx.float == Float::None && !matches!(s.bx.position, Position::Absolute | Position::Fixed);
        let block = matches!(kind, Kind::Block | Kind::Cell | Kind::Caption);
        if block && self.st.stylist.has_pseudo(PseudoEl::FirstLetter) && self.st.has_first_letter(n) {
            self.letter = Some(n);
        } else if !same_line {
            self.letter = None;
        }
        if !matches!(kind, Kind::Column) {
            self.children(n, s, &mut flow);
        }
        while flow.id != NO_BOX && !self.over.is_empty() && self.st.m.doc.root_element() == Some(n) {
            let order = |n: NodeId| self.st.m.doc.over.iter().rposition(|o| o.0 == n);
            let i = (0..self.over.len()).min_by_key(|&i| order(self.over[i].0)).unwrap();
            let (n, parent) = self.over.remove(i);
            self.lift = true;
            let first = self.boxes.len();
            self.element(n, &parent, &mut flow);
            self.lift = false;
            if let Some(b) = self.boxes.get_mut(first).filter(|b| b.node == n) {
                b.flags.over = true;
            }
        }
        // Out-of-flow boxes leave the search as it was; so does an empty block.
        let floats = s.bx.float != Float::None || matches!(s.bx.position, Position::Absolute | Position::Fixed);
        self.letter = if floats || self.letter == Some(n) || same_line && self.letter.is_some() { outer } else { None };
        self.finish(flow, s);
    }

    fn finish(&mut self, mut flow: Flow, s: &Rc<Style>) {
        self.close_parts(&mut flow);
        let id = flow.id;
        let single = flow.kids.is_empty() && !flow.items && !flow.table;
        if let Some(inl) = flow.inl.take() {
            if single {
                let ifc = inl.finish(s, self.st.fonts);
                self.adopt(id, &ifc);
                if !ifc.items.is_empty() {
                    self.boxes[id as usize].ifc = Some(Box::new(ifc));
                }
            } else {
                self.flush_inline(inl, &mut flow);
            }
        }
        let kids = self.wrap_table_parts(id, std::mem::take(&mut flow.kids));
        for &k in &kids {
            self.boxes[k as usize].parent = id;
        }
        self.boxes[id as usize].kids = kids.into_boxed_slice().into_vec();
    }

    /// Boxes referenced from an inline formatting context are children of its block container.
    fn adopt(&mut self, id: BoxId, ifc: &Ifc) {
        for b in ifc.box_ids() {
            self.boxes[b as usize].parent = id;
        }
    }

    fn inl<'f>(&mut self, flow: &'f mut Flow) -> &'f mut IfcBuilder {
        if flow.inl.is_none() {
            let s = if flow.id == NO_BOX { Rc::new(initial()) } else { self.boxes[flow.id as usize].style.clone() };
            let mut b = IfcBuilder::new(s);
            // Continue the inline elements that a block split.
            for (s, n) in &flow.open {
                b.open(s.clone(), *n, false);
            }
            flow.inl = Some(b);
        }
        flow.inl.as_mut().unwrap()
    }

    /// Turn collected inline content into an anonymous block child.
    fn flush_inline(&mut self, inl: IfcBuilder, flow: &mut Flow) {
        let has = inl.has_content();
        if !has {
            // Only out-of-flow boxes and collapsible space: keep the former as block children.
            flow.kids.extend(inl.box_ids());
            return;
        }
        let ps = self.boxes[flow.id as usize].style.clone();
        let s = Styler::anonymous(&ps, Display::Block);
        let id = self.new_box(NodeId::NONE, s.clone(), Kind::Block, flow.id);
        let ifc = inl.finish(&s, self.st.fonts);
        self.adopt(id, &ifc);
        self.boxes[id as usize].ifc = Some(Box::new(ifc));
        flow.kids.push(id);
    }

    fn end_inline(&mut self, flow: &mut Flow) {
        if let Some(mut inl) = flow.inl.take() {
            for _ in 0..flow.open.len() {
                inl.close(false);
            }
            self.flush_inline(inl, flow);
        }
    }

    /// Add a finished box to its parent's content.
    fn attach(&mut self, id: BoxId, flow: &mut Flow) {
        let b = &self.boxes[id as usize];
        let d = b.style.bx.display;
        if internal_table(d) && b.in_flow() && !flow.table && !flow.items {
            flow.parts.push(id);
            return;
        }
        self.close_parts(flow);
        self.attach_plain(id, flow);
    }

    fn attach_plain(&mut self, id: BoxId, flow: &mut Flow) {
        if flow.items || flow.table {
            self.end_inline(flow);
            flow.kids.push(id);
            return;
        }
        let b = &self.boxes[id as usize];
        if !b.in_flow() {
            if b.is_abs() {
                if let Some((_, n)) = flow.open.iter().rev().find(|(s, _)| s.bx.position != Position::Static || !s.fx.transform.is_empty()) {
                    if b.style.bx.position == Position::Absolute {
                        self.inline_cbs.push((id, *n));
                        self.boxes[id as usize].flags.inline_cb = true;
                    }
                }
            }
            let b = &self.boxes[id as usize];
            let (float, abs) = (b.is_float(), b.is_abs());
            match &mut flow.inl {
                Some(inl) if float => inl.float(id),
                Some(inl) if abs => inl.abs(id),
                _ => flow.kids.push(id),
            }
            return;
        }
        let inline = b.style.bx.display.is_inline_level() || (matches!(b.kind, Kind::Replaced(_)) && b.style.bx.display == Display::Inline);
        if inline {
            self.boxes[id as usize].flags.atomic = true;
            self.inl(flow).atomic(id);
        } else {
            self.end_inline(flow);
            flow.kids.push(id);
        }
    }

    /// Wrap pending table-internal boxes in an anonymous table.
    fn close_parts(&mut self, flow: &mut Flow) {
        if flow.parts.is_empty() {
            return;
        }
        let parts = std::mem::take(&mut flow.parts);
        let ps = match flow.open.last() {
            Some(o) => o.0.clone(),
            None => self.boxes[flow.id as usize].style.clone(),
        };
        let inline = !flow.open.is_empty();
        let s = Styler::anonymous(&ps, if inline { Display::InlineTable } else { Display::Table });
        let id = self.new_box(NodeId::NONE, s, Kind::Table, flow.id);
        let kids = self.wrap_table_parts(id, parts);
        for &k in &kids {
            self.boxes[k as usize].parent = id;
        }
        self.boxes[id as usize].kids = kids;
        self.attach_plain(id, flow);
    }

    /// Insert missing row groups' rows and cells (CSS 2.1 §17.2.1).
    fn wrap_table_parts(&mut self, parent: BoxId, kids: Vec<BoxId>) -> Vec<BoxId> {
        let pk = self.boxes[parent as usize].kind.clone();
        let (proper, display, kind): (fn(&Kind) -> bool, _, _) = match pk {
            Kind::Table => (|k| matches!(k, Kind::RowGroup | Kind::Row | Kind::Caption | Kind::Column | Kind::ColumnGroup), Display::Row, Kind::Row),
            Kind::RowGroup => (|k| matches!(k, Kind::Row), Display::Row, Kind::Row),
            Kind::Row => (|k| matches!(k, Kind::Cell), Display::Cell, Kind::Cell),
            _ => return kids,
        };
        let mut out = vec![];
        let mut run: Vec<BoxId> = vec![];
        let flush = |me: &mut Self, run: &mut Vec<BoxId>, out: &mut Vec<BoxId>| {
            if run.is_empty() {
                return;
            }
            let ps = me.boxes[parent as usize].style.clone();
            let s = Styler::anonymous(&ps, display);
            let id = me.new_box(NodeId::NONE, s, kind.clone(), parent);
            let inner = std::mem::take(run);
            let inner = me.wrap_table_parts(id, inner);
            for &k in &inner {
                me.boxes[k as usize].parent = id;
            }
            me.boxes[id as usize].kids = inner;
            out.push(id);
        };
        for k in kids {
            let b = &self.boxes[k as usize];
            if b.is_abs() || (proper(&b.kind) && !b.is_float()) {
                flush(self, &mut run, &mut out);
                out.push(k);
            } else {
                run.push(k);
            }
        }
        flush(self, &mut run, &mut out);
        out
    }

    fn text(&mut self, text: &str, _n: NodeId, _s: &Rc<Style>, flow: &mut Flow) {
        let blank = text.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c'));
        if blank {
            let s = flow.open.last().map(|o| &o.0).unwrap_or(_s);
            let collapses = !matches!(s.text.ws_collapse, WsCollapse::Preserve | WsCollapse::BreakSpaces);
            if collapses && s.text.ws_collapse != WsCollapse::PreserveBreaks || flow.table || (flow.items && flow.inl.is_none()) {
                // Leading whitespace never creates a box.
                if !flow.parts.is_empty() || flow.inl.is_none() {
                    return;
                }
            }
        }
        self.close_parts(flow);
        self.put_text(text, _s, flow);
    }

    /// Add text, giving the first letter of a block its own `::first-letter` box.
    fn put_text(&mut self, text: &str, s: &Rc<Style>, flow: &mut Flow) {
        let Some(owner) = self.letter else { return self.inl(flow).text(text, s) };
        let body = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0c']);
        if body.is_empty() {
            return self.inl(flow).text(text, s);
        }
        use swash::text::{Category as C, Codepoint};
        let punct = |c: char| matches!(c.category(), C::OpenPunctuation | C::ClosePunctuation | C::InitialPunctuation | C::FinalPunctuation | C::OtherPunctuation);
        let mut end = body.len();
        let mut seen = false;
        for (i, c) in body.char_indices() {
            if seen && !punct(c) && !matches!(c.category(), C::NonspacingMark | C::SpacingMark | C::EnclosingMark) {
                end = i;
                break;
            }
            if !seen && !punct(c) {
                if c.is_whitespace() {
                    end = i;
                    break;
                }
                seen = true;
            }
        }
        self.letter = None;
        let Some(ls) = self.st.style_pseudo(owner, PseudoEl::FirstLetter, s) else { return self.inl(flow).text(text, s) };
        let lead = text.len() - body.len();
        self.inl(flow).text(&text[..lead], s);
        if ls.bx.float == Float::None {
            let inl = self.inl(flow);
            inl.open(ls.clone(), NodeId::NONE, true);
            inl.text(&body[..end], &ls);
            inl.close(true);
        } else {
            let mut fs = (*ls).clone();
            Rc::make_mut(&mut fs.bx).display = Display::Block;
            let fs = Rc::new(fs);
            let id = self.new_box(NodeId::NONE, fs.clone(), Kind::Block, flow.id);
            let mut b = IfcBuilder::new(fs.clone());
            b.text(&body[..end], &fs);
            self.boxes[id as usize].ifc = Some(Box::new(b.finish(&fs, self.st.fonts)));
            self.inl(flow);
            self.attach(id, flow);
        }
        self.inl(flow).text(&body[end..], s);
    }

    fn pseudo(&mut self, n: NodeId, p: PseudoEl, parent: &Rc<Style>, flow: &mut Flow) {
        if !self.st.stylist.has_pseudo(p) {
            return;
        }
        let Some(s) = self.st.style_pseudo(n, p, parent) else { return };
        let Content::Items(items) = s.ct.content.clone() else { return };
        if s.bx.display == Display::None {
            return;
        }
        self.enter(&s, NodeId::NONE);
        let d = s.bx.display;
        if d == Display::Contents {
            return self.generated(&items, n, &s, flow);
        }
        if d == Display::Inline && s.bx.float == Float::None {
            self.close_parts(flow);
            self.inl(flow);
            flow.open.push((s.clone(), NodeId::NONE));
            self.inl(flow).open(s.clone(), NodeId::NONE, true);
            self.generated(&items, n, &s, flow);
            flow.open.pop();
            self.inl(flow).close(true);
            return;
        }
        let kind = kind_of(d);
        let id = self.new_box(NodeId::NONE, s.clone(), kind.clone(), flow.id);
        self.boxes[id as usize].flags.pseudo = true;
        let mut inner = Flow {
            id,
            kids: vec![],
            inl: None,
            open: vec![],
            parts: vec![],
            items: matches!(kind, Kind::Flex | Kind::Grid),
            table: matches!(kind, Kind::Table | Kind::RowGroup | Kind::Row),
        };
        if matches!(d, Display::ListItem | Display::InlineListItem) {
            self.marker(id, NodeId::NONE, &s, &mut inner);
        }
        self.generated(&items, n, &s, &mut inner);
        self.finish(inner, &s);
        self.attach(id, flow);
    }

    fn quote(&mut self, s: &Style, open: bool, emit: bool) -> String {
        if !open {
            self.quote_depth = (self.quote_depth - 1).max(0);
        }
        let d = self.quote_depth as usize;
        if open {
            self.quote_depth += 1;
        }
        if !emit {
            return String::new();
        }
        match &s.text.quotes {
            Quotes::None => String::new(),
            Quotes::Auto => {
                let q = if d == 0 { ("\u{201c}", "\u{201d}") } else { ("\u{2018}", "\u{2019}") };
                (if open { q.0 } else { q.1 }).into()
            }
            Quotes::Pairs(v) => {
                let q = &v[d.min(v.len() - 1)];
                (if open { &q.0 } else { &q.1 }).to_string()
            }
        }
    }

    fn generated(&mut self, items: &[ContentItem], n: NodeId, s: &Rc<Style>, flow: &mut Flow) {
        for it in items {
            let text = match it {
                ContentItem::Str(t) => t.to_string(),
                ContentItem::Attr(a, fb) => self.st.m.doc.attr(n, *a).unwrap_or(fb).to_owned(),
                ContentItem::Counter(c, ty) => counter_text(self.counter(*c), ty),
                ContentItem::Counters(c, sep, ty) => {
                    let v: Vec<String> = self.counters.iter().filter(|x| x.0 == *c).map(|x| counter_text(x.2, ty)).collect();
                    if v.is_empty() {
                        counter_text(0, ty)
                    } else {
                        v.join(sep)
                    }
                }
                ContentItem::OpenQuote => self.quote(s, true, true),
                ContentItem::CloseQuote => self.quote(s, false, true),
                ContentItem::NoOpenQuote => self.quote(s, true, false),
                ContentItem::NoCloseQuote => self.quote(s, false, false),
                ContentItem::Image(im) => {
                    self.generated_image(im, s, flow);
                    continue;
                }
            };
            if !text.is_empty() {
                self.put_text(&text, s, flow);
            }
        }
    }
    fn generated_image(&mut self, im: &Image<Lp>, s: &Rc<Style>, flow: &mut Flow) {
        let Image::Url(u) = im else { return };
        if let ImageState::Ready(w, h, r) = self.env.image_size(u) {
            let st = Styler::anonymous(s, Display::Inline);
            let id = self.new_box(NodeId::NONE, st, Kind::Replaced(Rep::Image(u.clone())), flow.id);
            self.boxes[id as usize].natural = (w, h, r);
            self.attach(id, flow);
        } else {
            self.env.image_size(u);
        }
    }

    fn marker(&mut self, id: BoxId, n: NodeId, s: &Rc<Style>, flow: &mut Flow) {
        let ms = if n.is_some() { self.st.style_pseudo(n, PseudoEl::Marker, s) } else { None };
        let content = ms.as_ref().map(|m| m.ct.content.clone()).unwrap_or(Content::Normal);
        if content == Content::None {
            return;
        }
        let base = ms.unwrap_or_else(|| Styler::anonymous(s, Display::Inline));
        // Marker text does not wrap or inherit decoration-affecting text properties.
        let mk = |d: Display| {
            let mut m = (*base).clone();
            let tx = Rc::make_mut(&mut m.text);
            tx.ws_collapse = WsCollapse::Preserve;
            tx.wrap = TextWrap::Nowrap;
            tx.transform = TextTransform::None;
            tx.indent = Lp::ZERO;
            Rc::make_mut(&mut m.bx).display = d;
            Rc::new(m)
        };
        let inside = s.text.list_position == ListPosition::Inside || s.bx.display == Display::InlineListItem;
        let ty = s.text.list_type.clone();
        let image = match (&content, &s.text.list_image) {
            (Content::Normal, Image::Url(u)) => match self.env.image_size(u) {
                ImageState::Ready(w, h, r) => Some((u.clone(), (w, h, r))),
                _ => None,
            },
            _ => None,
        };
        let bullet = match (&content, &ty) {
            (Content::Normal, ListType::Kw(k @ (ListKw::Disc | ListKw::Circle | ListKw::Square | ListKw::DisclosureClosed | ListKw::DisclosureOpen))) => Some(*k),
            _ => None,
        };
        let li = Atom::new("list-item");
        if image.is_some() || bullet.is_some() {
            let ms = mk(Display::InlineBlock);
            let (rep, nat) = match (&image, bullet) {
                (Some((u, nat)), _) => (Rep::Image(u.clone()), *nat),
                (_, Some(k)) => {
                    let m = self.st.fonts.metrics(&ms.font);
                    let sz = ((m.ascent * 2.0 / 3.0 + 1.0) / 2.0).floor();
                    let sz = if matches!(k, ListKw::DisclosureClosed | ListKw::DisclosureOpen) { (m.ascent * 0.66).round() } else { sz };
                    (Rep::Bullet(k), (Some(sz), Some(sz), None))
                }
                _ => unreachable!(),
            };
            let mb = self.new_box(NodeId::NONE, ms, Kind::Replaced(rep), id);
            let b = &mut self.boxes[mb as usize];
            b.natural = nat;
            b.flags.atomic = true;
            b.flags.pseudo = true;
            if inside {
                self.inl(flow).atomic(mb);
            } else {
                self.boxes[id as usize].marker = mb;
            }
            return;
        }
        let (items, text);
        if let Content::Items(i) = &content {
            items = Some(i.clone());
            text = String::new();
        } else {
            items = None;
            if ty == ListType::Kw(ListKw::None) {
                return;
            }
            text = counter_text(self.counter(li), &ty) + suffix(&ty);
        }
        if inside {
            let ms = mk(Display::Inline);
            flow.open.push((ms.clone(), NodeId::NONE));
            self.inl(flow).open(ms.clone(), NodeId::NONE, true);
            match items {
                Some(i) => self.generated(&i, n, &ms, flow),
                None => self.inl(flow).text(&text, &ms),
            }
            flow.open.pop();
            self.inl(flow).close(true);
            return;
        }
        let ms = mk(Display::InlineBlock);
        let mb = self.new_box(NodeId::NONE, ms.clone(), Kind::Block, id);
        self.boxes[mb as usize].flags.atomic = true;
        self.boxes[mb as usize].flags.pseudo = true;
        let mut f = Flow { id: mb, kids: vec![], inl: None, open: vec![], parts: vec![], items: false, table: false };
        match items {
            Some(i) => self.generated(&i, n, &ms, &mut f),
            None => self.inl(&mut f).text(&text, &ms),
        }
        self.finish(f, &ms);
        self.boxes[id as usize].marker = mb;
    }

    // ---- replaced elements and form controls ----

    #[allow(clippy::type_complexity)]
    fn replaced(&mut self, n: NodeId, e: &Element, s: &Rc<Style>) -> Option<(Rep, (Option<f32>, Option<f32>, Option<f32>))> {
        let doc = self.st.m.doc;
        // `content: url()` on an element replaces it.
        if let Content::Items(v) = &s.ct.content {
            if let [ContentItem::Image(Image::Url(u))] = &v[..] {
                return match self.env.image_size(u) {
                    ImageState::Ready(w, h, r) => Some((Rep::Image(u.clone()), (w, h, r))),
                    _ => Some((Rep::Plain, (Some(0.0), Some(0.0), None))),
                };
            }
        }
        if e.ns == Ns::Svg && e.name == t::svg {
            let (w, h, r) = crate::svg::natural_size(e);
            let px = |s: &Size<Lp>| if let Size::Lp(l) = s { if l.has_pct() { None } else { Some(l.resolve(0.0)) } } else { None };
            let port = (px(&s.bx.width).or(w).unwrap_or(300.0), px(&s.bx.height).or(h).unwrap_or(150.0));
            return Some((Rep::Svg(Rc::new(crate::svg::build(self.st, n, s, Some(port)))), (w, h, r)));
        }
        if e.ns != Ns::Html {
            return None;
        }
        let px = |a| {
            e.attr(a).and_then(hints::dimension).and_then(|l| match l {
                Len::L(v, _) => Some(v),
                _ => None,
            })
        };
        Some(match e.name {
            t::img => {
                let src = crate::page::pick_image(doc, n, self.st.stylist.env.width);
                let state = match &src {
                    Some(u) => {
                        let u = with_base(self.base(), || resolve_url(u));
                        (self.env.image_size(&u), u)
                    }
                    None => (ImageState::Failed, "".into()),
                };
                match state.0 {
                    ImageState::Ready(w, h, r) => (Rep::Image(state.1), (w, h, r)),
                    ImageState::Pending => (Rep::Plain, (Some(0.0), Some(0.0), None)),
                    ImageState::Failed => {
                        let alt = e.attr(t::alt);
                        if alt.is_some_and(|a| !a.is_empty()) {
                            return None;
                        }
                        let sz = if alt.is_none() && src.is_some() { 16.0 } else { 0.0 };
                        (Rep::Plain, (Some(sz), Some(sz), None))
                    }
                }
            }
            t::input => match &*e.attr(t::type_).unwrap_or("").to_ascii_lowercase() {
                "checkbox" => (Rep::Checkbox(self.checked(n, e), e.attr(t::disabled).is_some()), (Some(13.0), Some(13.0), None)),
                "radio" => (Rep::Radio(self.checked(n, e), e.attr(t::disabled).is_some()), (Some(13.0), Some(13.0), None)),
                "range" => (Rep::Range(self.ratio(n, e, 0.5)), (Some(129.0), Some(16.0), None)),
                "color" => (Rep::Color(e.attr(t::value).and_then(crate::css::color::parse_legacy).unwrap_or(crate::css::color::Rgba::BLACK)), (Some(44.0), Some(21.0), None)),
                "image" => {
                    let u = with_base(self.base(), || resolve_url(e.attr(t::src).unwrap_or("")));
                    match self.env.image_size(&u) {
                        ImageState::Ready(w, h, r) => (Rep::Image(u), (w, h, r)),
                        _ => return None,
                    }
                }
                _ => return None,
            },
            t::canvas => {
                let (w, h) = (px(t::width).unwrap_or(300.0), px(t::height).unwrap_or(150.0));
                (Rep::Canvas(n), (Some(w), Some(h), Some(w / h.max(1.0))))
            }
            t::iframe => (Rep::Frame(n), (Some(300.0), Some(150.0), None)),
            t::video => {
                let size = self.env.video_size(n);
                let poster = e.attr(Atom::new("poster")).filter(|p| !p.trim().is_empty()).map(|p| with_base(self.base(), || resolve_url(p)));
                let nat = match (size, poster.as_ref().map(|p| self.env.image_size(p))) {
                    (Some((w, h)), _) | (None, Some(ImageState::Ready(Some(w), Some(h), _))) if w > 0.0 && h > 0.0 => (w, h),
                    _ => (300.0, 150.0),
                };
                (Rep::Video(n, poster), (Some(nat.0), Some(nat.1), Some(nat.0 / nat.1)))
            }
            t::audio => (Rep::Video(n, None), (Some(300.0), Some(54.0), None)),
            t::embed => (Rep::Plain, (Some(300.0), Some(150.0), None)),
            t::object => {
                let data = e.attr(t::data)?;
                let u = with_base(self.base(), || resolve_url(data));
                match self.env.image_size(&u) {
                    ImageState::Ready(w, h, r) => (Rep::Image(u), (w, h, r)),
                    ImageState::Pending => (Rep::Plain, (Some(0.0), Some(0.0), None)),
                    ImageState::Failed => return None,
                }
            }
            t::progress => (Rep::Progress(self.ratio(n, e, 0.0)), (None, None, None)),
            t::meter => (Rep::Meter(self.ratio(n, e, 0.0)), (None, None, None)),
            _ => return None,
        })
    }
    fn checked(&self, n: NodeId, e: &Element) -> bool {
        { let _ = e; self.st.m.doc.is_checked(n) }
    }
    /// Position of a value between `min` and `max`.
    fn ratio(&self, n: NodeId, e: &Element, d: f32) -> f32 {
        let f = |a| e.attr(a).and_then(|v| v.trim().parse::<f32>().ok());
        let hundred = e.name == t::input;
        let (lo, hi) = (f(t::min).unwrap_or(0.0), f(t::max).unwrap_or(if hundred { 100.0 } else { 1.0 }));
        let v = self.values.get(&n).and_then(|v| v.parse().ok()).or(f(t::value)).unwrap_or(lo + (hi - lo) * d);
        if hi > lo {
            ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
    fn base(&self) -> Option<url::Url> {
        self.st.base_url()
    }

    fn control(&mut self, id: BoxId, n: NodeId, e: &Element, s: &Rc<Style>) {
        let doc = self.st.m.doc;
        let m = self.st.fonts.metrics(&s.font);
        let avg = (m.zero_advance * 0.92).max(1.0);
        self.boxes[id as usize].flags.atomic = s.bx.display.is_inline_level();
        let simple = |me: &mut Self, text: &str, ts: &Rc<Style>| {
            let mut b = IfcBuilder::new(s.clone());
            if Rc::ptr_eq(ts, s) {
                b.text(text, s);
            } else {
                b.open(ts.clone(), NodeId::NONE, true);
                b.text(text, ts);
                b.close(true);
            }
            let ifc = b.finish(s, me.st.fonts);
            me.boxes[id as usize].ifc = Some(Box::new(ifc));
        };
        match e.name {
            t::button => {
                self.boxes[id as usize].flags.center = true;
                self.fill(id, n, s);
            }
            t::textarea => {
                let text = self.values.get(&n).cloned().unwrap_or_else(|| doc.text_content(n));
                let cols = e.attr(t::cols).and_then(hints::int).filter(|v| *v > 0).unwrap_or(20) as f32;
                let rows = e.attr(t::rows).and_then(hints::int).filter(|v| *v > 0).unwrap_or(2) as f32;
                let lh = crate::style::line_height_px(&s.font, &m);
                self.boxes[id as usize].natural = (Some(cols * m.zero_advance), Some(rows * lh), None);
                self.boxes[id as usize].flags.text_control = true;
                self.value_text(id, n, e, s, text);
            }
            t::select => {
                let opts: Vec<NodeId> = doc.descendants(n).filter(|&o| doc.is_html(o, t::option)).collect();
                let label = |o: NodeId| -> String {
                    let l = doc.attr(o, t::label).map(str::to_owned).unwrap_or_else(|| doc.text_content(o));
                    l.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
                };
                let f = self.st.fonts.id(&s.font);
                let widest = opts.iter().map(|&o| self.st.fonts.shape(f, &label(o), false).width).fold(0.0, f32::max);
                let lh = crate::style::line_height_px(&s.font, &m);
                let rows = e.attr(t::size).and_then(hints::int).unwrap_or(if e.attr(t::multiple).is_some() { 4 } else { 1 }).max(1);
                self.boxes[id as usize].natural = (Some(widest + 20.0), Some(lh * rows as f32), None);
                self.boxes[id as usize].flags.text_control = true;
                self.boxes[id as usize].flags.center = rows == 1;
                self.boxes[id as usize].flags.dropdown = rows == 1 && s.bx.appearance != Appearance::None;
                let text = if rows == 1 {
                    let v = self.values.get(&n);
                    let sel = v
                        .and_then(|v| opts.iter().find(|&&o| &option_value(doc, o) == v))
                        .or(opts.iter().rfind(|&&o| doc.attr(o, t::selected).is_some()))
                        .or(opts.first());
                    sel.map_or(String::new(), |&o| label(o))
                } else {
                    opts.iter().take(rows as usize).map(|&o| label(o)).collect::<Vec<_>>().join("\n")
                };
                simple(self, if text.is_empty() { "\u{200b}" } else { &text }, s);
            }
            _ => {
                let ty = e.attr(t::type_).unwrap_or("text").to_ascii_lowercase();
                let val = self.values.get(&n).cloned().or(e.attr(t::value).map(str::to_owned));
                match &*ty {
                    "submit" | "reset" | "button" => {
                        self.boxes[id as usize].flags.center = true;
                        let d = match &*ty {
                            "submit" => "Submit",
                            "reset" => "Reset",
                            _ => "",
                        };
                        let v = val.unwrap_or_else(|| d.into());
                        simple(self, if v.is_empty() { "\u{200b}" } else { &v }, s);
                    }
                    "file" => simple(self, "選擇檔案　未選擇任何檔案", s),
                    _ => {
                        let size = e.attr(t::size).and_then(hints::int).filter(|v| *v > 0).unwrap_or(20) as f32;
                        let lh = crate::style::line_height_px(&s.font, &m);
                        self.boxes[id as usize].natural = (Some((size * avg + s.font.size * 2.45).round().max(1.0)), Some(lh.round()), None);
                        self.boxes[id as usize].flags.text_control = true;
                        self.boxes[id as usize].flags.center = true;
                        let mut v = val.unwrap_or_default();
                        if ty == "password" {
                            v = "•".repeat(v.chars().count());
                        }
                        self.value_text(id, n, e, s, v);
                    }
                }
            }
        }
    }

    /// The editable text of a control, or its placeholder.
    fn value_text(&mut self, id: BoxId, n: NodeId, e: &Element, s: &Rc<Style>, text: String) {
        let mut pre = (**s).clone();
        {
            let tx = Rc::make_mut(&mut pre.text);
            let area = e.name == t::textarea;
            tx.ws_collapse = WsCollapse::Preserve;
            if !area {
                tx.wrap = TextWrap::Nowrap;
            }
        }
        let mut text = text;
        let mut ts = Rc::new(pre);
        if text.is_empty() {
            if let Some(p) = e.attr(t::placeholder).filter(|p| !p.is_empty()) {
                text = p.to_owned();
                let mut c = self.st.style_pseudo(n, PseudoEl::Placeholder, s).map(|s| (*s).clone()).unwrap_or_else(|| {
                    let mut c = (*ts).clone();
                    Rc::make_mut(&mut c.text).color = crate::css::color::Rgba::hex(0x757575);
                    c
                });
                let tx = Rc::make_mut(&mut c.text);
                tx.ws_collapse = WsCollapse::Preserve;
                tx.wrap = ts.text.wrap;
                ts = Rc::new(c);
            } else {
                text = "\u{200b}".into();
            }
        }
        let mut b = IfcBuilder::new(ts.clone());
        b.text(&text, &ts);
        let ifc = b.finish(&ts, self.st.fonts);
        self.boxes[id as usize].ifc = Some(Box::new(ifc));
    }
}

pub fn option_value(doc: &Document, o: NodeId) -> String {
    doc.attr(o, t::value).map(str::to_owned).unwrap_or_else(|| doc.text_content(o).split_ascii_whitespace().collect::<Vec<_>>().join(" "))
}

fn is_replaced(e: &Element) -> bool {
    e.ns == Ns::Html && matches!(e.name, t::img | t::input | t::canvas | t::video | t::iframe | t::audio | t::embed | t::object | t::select | t::textarea | t::button | t::br | t::wbr | t::progress | t::meter)
}
