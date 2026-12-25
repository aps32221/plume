//! Tree construction (§13.2.6 of the HTML standard).

use super::svg_names::{SVG_ATTRS, SVG_TAGS};
use super::tokenizer::*;
use crate::atom::{t, Atom};
use crate::dom::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Initial,
    BeforeHtml,
    BeforeHead,
    InHead,
    InHeadNoscript,
    AfterHead,
    InBody,
    Text,
    InTable,
    InTableText,
    InCaption,
    InColumnGroup,
    InTableBody,
    InRow,
    InCell,
    InTemplate,
    AfterBody,
    InFrameset,
    AfterFrameset,
    AfterAfterBody,
    AfterAfterFrameset,
}

enum Active {
    Marker,
    Elem(NodeId),
}

/// Why [`Parser::run`] returned.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Step {
    /// A `<script>` element was just closed; the caller may execute it before resuming.
    Script(NodeId),
    Done,
}

pub struct Parser {
    pub tok: Tokenizer,
    pub doc: Document,
    mode: Mode,
    orig: Mode,
    open: Vec<NodeId>,
    active: Vec<Active>,
    template_modes: Vec<Mode>,
    head: NodeId,
    form: NodeId,
    context: NodeId,
    frameset_ok: bool,
    foster: bool,
    skip_lf: bool,
    pending_table: String,
    scripting: bool,
    script_done: Option<NodeId>,
    done: bool,
}

/// Parse a whole document without running scripts.
pub fn parse(input: String, scripting: bool) -> Document {
    let mut p = Parser::new(input, scripting);
    while p.run() != Step::Done {}
    p.finish()
}

/// Parse `input` as the children of an element like `context`. Returns the document and the node
/// whose children are the result.
pub fn parse_fragment(input: String, name: Atom, ns: Ns, attrs: Vec<Attr>, quirks: Quirks, scripting: bool) -> (Document, NodeId) {
    let mut p = Parser::new(input, scripting);
    p.doc.quirks = quirks;
    let ctx = p.doc.create_element(name, ns, attrs);
    p.context = ctx;
    if ns == Ns::Html {
        p.tok.state = match name {
            t::title | t::textarea => State::Rcdata,
            t::style | t::xmp | t::iframe | t::noembed | t::noframes => State::Rawtext,
            t::script => State::Script,
            t::noscript if scripting => State::Rawtext,
            t::plaintext => State::Plaintext,
            _ => State::Data,
        };
    }
    let root = p.doc.create_element(t::html, Ns::Html, vec![]);
    p.doc.append(NodeId::DOC, root);
    p.open.push(root);
    if ns == Ns::Html && name == t::template {
        p.template_modes.push(Mode::InTemplate);
    }
    p.reset_mode();
    if ns == Ns::Html && name == t::form {
        p.form = ctx;
    }
    while p.run() != Step::Done {}
    (p.finish(), root)
}

fn is_ws(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0c' | '\r' | ' ')
}

fn heading(n: Atom) -> bool {
    matches!(n, t::h1 | t::h2 | t::h3 | t::h4 | t::h5 | t::h6)
}

fn special(e: &Element) -> bool {
    match e.ns {
        Ns::Other => false,
        Ns::Html => matches!(
            e.name,
            t::address | t::applet | t::area | t::article | t::aside | t::base | t::basefont | t::bgsound | t::blockquote
                | t::body | t::br | t::button | t::caption | t::center | t::col | t::colgroup | t::dd | t::details | t::dir
                | t::div | t::dl | t::dt | t::embed | t::fieldset | t::figcaption | t::figure | t::footer | t::form
                | t::frame | t::frameset | t::h1 | t::h2 | t::h3 | t::h4 | t::h5 | t::h6 | t::head | t::header | t::hgroup
                | t::hr | t::html | t::iframe | t::img | t::input | t::keygen | t::li | t::link | t::listing | t::main
                | t::marquee | t::menu | t::meta | t::nav | t::noembed | t::noframes | t::noscript | t::object | t::ol
                | t::p | t::param | t::plaintext | t::pre | t::script | t::search | t::section | t::select | t::source
                | t::style | t::summary | t::table | t::tbody | t::td | t::template | t::textarea | t::tfoot | t::th
                | t::thead | t::title | t::tr | t::track | t::ul | t::wbr | t::xmp
        ),
        Ns::MathMl => matches!(e.name, t::mi | t::mo | t::mn | t::ms | t::mtext | t::annotation_xml),
        Ns::Svg => matches!(e.name, t::foreignObject | t::desc | t::title),
    }
}

fn default_scope(e: &Element) -> bool {
    match e.ns {
        Ns::Html => matches!(
            e.name,
            t::applet | t::caption | t::html | t::table | t::td | t::th | t::marquee | t::object | t::select | t::template
        ),
        _ => special(e),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Default,
    List,
    Button,
    Table,
}

impl Parser {
    pub fn new(input: String, scripting: bool) -> Self {
        let mut doc = Document::new();
        doc.scripting = scripting;
        doc.nodes.reserve(input.len() / 32);
        Parser {
            tok: Tokenizer::new(input),
            doc,
            mode: Mode::Initial,
            orig: Mode::Initial,
            open: vec![],
            active: vec![],
            template_modes: vec![],
            head: NodeId::NONE,
            form: NodeId::NONE,
            context: NodeId::NONE,
            frameset_ok: true,
            foster: false,
            skip_lf: false,
            pending_table: String::new(),
            scripting,
            script_done: None,
            done: false,
        }
    }

    pub fn finish(mut self) -> Document {
        if Atom::get("selectedcontent").is_some() {
            mirror_selected_content(&mut self.doc);
        }
        self.doc.nodes.shrink_to_fit();
        for n in &mut self.doc.nodes {
            if let NodeData::Text(s) = &mut n.data {
                s.shrink_to_fit();
            }
        }
        self.doc
    }

    /// `document.write`: insert markup at the current parse position.
    pub fn insert_input(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        self.tok.input.insert_str(self.tok.pos, &s);
    }

    pub fn run(&mut self) -> Step {
        while !self.done {
            self.tok.allow_cdata = self.adjusted().and_then(|n| self.doc.elem(n)).is_some_and(|e| e.ns != Ns::Html);
            let tok = self.tok.next_token();
            self.dispatch(tok);
            if let Some(s) = self.script_done.take() {
                return Step::Script(s);
            }
        }
        Step::Done
    }

    // ---- stack helpers ----

    fn cur(&self) -> NodeId {
        self.open.last().copied().unwrap_or(NodeId::NONE)
    }
    fn e(&self, id: NodeId) -> &Element {
        self.doc.elem(id).expect("stack holds elements")
    }
    fn cur_is(&self, n: Atom) -> bool {
        self.doc.is_html(self.cur(), n)
    }
    fn cur_in(&self, names: &[Atom]) -> bool {
        self.doc.elem(self.cur()).is_some_and(|e| e.ns == Ns::Html && names.contains(&e.name))
    }
    fn adjusted(&self) -> Option<NodeId> {
        if self.open.len() == 1 && self.context.is_some() {
            return Some(self.context);
        }
        self.open.last().copied()
    }
    fn in_scope_by(&self, scope: Scope, f: impl Fn(NodeId, &Element) -> bool) -> bool {
        for &n in self.open.iter().rev() {
            let e = self.e(n);
            if f(n, e) {
                return true;
            }
            let stop = match scope {
                Scope::Table => e.ns == Ns::Html && matches!(e.name, t::html | t::table | t::template),
                Scope::List => default_scope(e) || e.is(t::ol) || e.is(t::ul),
                Scope::Button => default_scope(e) || e.is(t::button),
                Scope::Default => default_scope(e),
            };
            if stop {
                return false;
            }
        }
        false
    }
    fn in_scope(&self, n: Atom) -> bool {
        self.in_scope_by(Scope::Default, |_, e| e.is(n))
    }
    fn in_table_scope(&self, n: Atom) -> bool {
        self.in_scope_by(Scope::Table, |_, e| e.is(n))
    }
    fn pop_until(&mut self, n: Atom) {
        while let Some(x) = self.open.pop() {
            if self.doc.is_html(x, n) {
                break;
            }
        }
    }
    fn pop_until_in(&mut self, names: &[Atom]) {
        while let Some(x) = self.open.pop() {
            if self.doc.elem(x).is_some_and(|e| e.ns == Ns::Html && names.contains(&e.name)) {
                break;
            }
        }
    }
    fn clear_to(&mut self, names: &[Atom]) {
        while !self.cur_in(names) && !self.cur_in(&[t::html, t::template]) {
            self.open.pop();
        }
    }
    fn implied(&mut self, except: Atom) {
        while let Some(e) = self.doc.elem(self.cur()) {
            let implied = e.ns == Ns::Html
                && matches!(e.name, t::dd | t::dt | t::li | t::optgroup | t::option | t::p | t::rb | t::rp | t::rt | t::rtc);
            if !implied || e.name == except {
                break;
            }
            self.open.pop();
        }
    }
    fn implied_thoroughly(&mut self) {
        while self.cur_in(&[
            t::caption, t::colgroup, t::dd, t::dt, t::li, t::optgroup, t::option, t::p, t::rb, t::rp, t::rt, t::rtc, t::tbody,
            t::td, t::tfoot, t::th, t::thead, t::tr,
        ]) {
            self.open.pop();
        }
    }
    fn close_p(&mut self) {
        self.implied(t::p);
        self.pop_until(t::p);
    }
    fn close_p_if_open(&mut self) {
        if self.in_scope_by(Scope::Button, |_, e| e.is(t::p)) {
            self.close_p();
        }
    }
    fn has_template(&self) -> bool {
        self.open.iter().any(|&n| self.doc.is_html(n, t::template))
    }

    fn in_template_contents(&self) -> bool {
        self.has_template() || self.doc.is_html(self.context, t::template)
    }

    // ---- insertion ----

    fn place(&self, target: NodeId) -> (NodeId, NodeId) {
        let none = NodeId::NONE;
        let te = self.doc.elem(target);
        if self.foster
            && te.is_some_and(|e| e.ns == Ns::Html && matches!(e.name, t::table | t::tbody | t::tfoot | t::thead | t::tr))
        {
            let last = |n| self.open.iter().rposition(|&x| self.doc.is_html(x, n));
            let (tpl, tab) = (last(t::template), last(t::table));
            if let Some(tp) = tpl.filter(|&tp| tab.is_none_or(|tb| tp > tb)) {
                return (self.e(self.open[tp]).template, none);
            }
            let Some(tb) = tab else { return (self.open[0], none) };
            let table = self.open[tb];
            let parent = self.doc.node(table).parent;
            if parent.is_some() {
                return (parent, table);
            }
            return (self.inside(self.open[tb - 1]), none);
        }
        (self.inside(target), none)
    }
    fn inside(&self, n: NodeId) -> NodeId {
        match self.doc.elem(n) {
            Some(e) if e.template.is_some() => e.template,
            _ => n,
        }
    }
    fn insert_node(&mut self, id: NodeId) {
        let (p, b) = if self.open.is_empty() { (NodeId::DOC, NodeId::NONE) } else { self.place(self.cur()) };
        self.doc.insert_before(p, id, b);
    }
    fn insert_el(&mut self, name: Atom, ns: Ns, attrs: Vec<Attr>) -> NodeId {
        let id = self.doc.create_element(name, ns, attrs);
        self.insert_node(id);
        self.open.push(id);
        id
    }
    fn insert(&mut self, tag: Tag) -> NodeId {
        self.insert_el(tag.name, Ns::Html, tag.attrs)
    }
    fn insert_void(&mut self, tag: Tag) {
        self.insert(tag);
        self.open.pop();
    }
    fn insert_text(&mut self, s: String) {
        if s.is_empty() {
            return;
        }
        let (p, b) = self.place(self.cur());
        if p == NodeId::DOC {
            return;
        }
        self.doc.insert_text(p, b, s);
    }
    fn comment(&mut self, tok: Token, parent: Option<NodeId>) {
        let data = match tok {
            Token::Comment(s) => NodeData::Comment(s.into_boxed_str()),
            Token::Pi(a, b) => NodeData::Pi(Box::new((a, b))),
            _ => return,
        };
        let id = self.doc.create(data);
        match parent {
            Some(p) => self.doc.append(p, id),
            None => self.insert_node(id),
        }
    }

    // ---- active formatting elements ----

    fn push_active(&mut self, id: NodeId) {
        let mut same = 0;
        let mut first = None;
        for (i, a) in self.active.iter().enumerate().rev() {
            let Active::Elem(x) = a else { break };
            let (a, b) = (self.e(*x), self.e(id));
            if a.name == b.name
                && a.ns == b.ns
                && a.attrs.len() == b.attrs.len()
                && a.attrs.iter().all(|p| b.attr(p.name) == Some(&*p.value))
            {
                same += 1;
                first = Some(i);
            }
        }
        if same >= 3 {
            self.active.remove(first.unwrap());
        }
        self.active.push(Active::Elem(id));
    }
    fn active_pos(&self, id: NodeId) -> Option<usize> {
        self.active.iter().rposition(|a| matches!(a, Active::Elem(x) if *x == id))
    }
    fn clear_active(&mut self) {
        while let Some(a) = self.active.pop() {
            if matches!(a, Active::Marker) {
                break;
            }
        }
    }
    fn clone_el(&mut self, id: NodeId) -> NodeId {
        let (name, attrs) = {
            let e = self.e(id);
            (e.name, e.attrs.clone())
        };
        self.doc.create_element(name, Ns::Html, attrs)
    }
    fn reconstruct(&mut self) {
        let done = |s: &Self, i: usize| match &s.active[i] {
            Active::Marker => true,
            Active::Elem(x) => s.open.contains(x),
        };
        let n = self.active.len();
        if n == 0 || done(self, n - 1) {
            return;
        }
        let mut i = n - 1;
        while i > 0 && !done(self, i - 1) {
            i -= 1;
        }
        for i in i..n {
            let Active::Elem(old) = self.active[i] else { continue };
            let new = self.clone_el(old);
            self.insert_node(new);
            self.open.push(new);
            self.active[i] = Active::Elem(new);
        }
    }

    fn adoption(&mut self, subject: Atom) {
        if self.cur_is(subject) && self.active_pos(self.cur()).is_none() {
            self.open.pop();
            return;
        }
        for _ in 0..8 {
            let mut fmt = None;
            for (i, a) in self.active.iter().enumerate().rev() {
                match a {
                    Active::Marker => break,
                    Active::Elem(x) if self.e(*x).name == subject => {
                        fmt = Some((i, *x));
                        break;
                    }
                    _ => {}
                }
            }
            let Some((ai, fe)) = fmt else { return self.any_other_end(subject) };
            let Some(oi) = self.open.iter().rposition(|&x| x == fe) else {
                self.active.remove(ai);
                return;
            };
            if !self.in_scope_by(Scope::Default, |n, _| n == fe) {
                return;
            }
            let Some(fb_i) = (oi + 1..self.open.len()).find(|&i| special(self.e(self.open[i]))) else {
                self.open.truncate(oi);
                self.active.remove(ai);
                return;
            };
            let fb = self.open[fb_i];
            let common = self.open[oi - 1];
            let mut bookmark = ai;
            let mut last = fb;
            let mut i = fb_i;
            let mut inner = 0;
            loop {
                inner += 1;
                i -= 1;
                let node = self.open[i];
                if node == fe {
                    break;
                }
                let mut ap = self.active_pos(node);
                if inner > 3 {
                    if let Some(p) = ap {
                        self.active.remove(p);
                        if p < bookmark {
                            bookmark -= 1;
                        }
                        ap = None;
                    }
                }
                let Some(ap) = ap else {
                    self.open.remove(i);
                    continue;
                };
                let new = self.clone_el(node);
                self.active[ap] = Active::Elem(new);
                self.open[i] = new;
                if last == fb {
                    bookmark = ap + 1;
                }
                self.doc.append(new, last);
                last = new;
            }
            self.doc.detach(last);
            let (p, b) = self.place(common);
            self.doc.insert_before(p, last, b);
            let new = self.clone_el(fe);
            while let Some(c) = self.doc.node(fb).first.opt() {
                self.doc.append(new, c);
            }
            self.doc.append(fb, new);
            let old = self.active_pos(fe).unwrap();
            self.active.remove(old);
            if old < bookmark {
                bookmark -= 1;
            }
            self.active.insert(bookmark.min(self.active.len()), Active::Elem(new));
            self.open.retain(|&x| x != fe);
            let fbp = self.open.iter().position(|&x| x == fb).unwrap();
            self.open.insert(fbp + 1, new);
        }
    }

    fn any_other_end(&mut self, name: Atom) {
        for i in (0..self.open.len()).rev() {
            let e = self.e(self.open[i]);
            if e.is(name) {
                self.implied(name);
                self.open.truncate(i);
                return;
            }
            if special(e) {
                return;
            }
        }
    }

    fn reset_mode(&mut self) {
        for i in (0..self.open.len()).rev() {
            let last = i == 0;
            let node = if last && self.context.is_some() { self.context } else { self.open[i] };
            let e = self.e(node);
            if e.ns == Ns::Html {
                let m = match e.name {
                    t::td | t::th if !last => Mode::InCell,
                    t::tr => Mode::InRow,
                    t::tbody | t::thead | t::tfoot => Mode::InTableBody,
                    t::caption => Mode::InCaption,
                    t::colgroup => Mode::InColumnGroup,
                    t::table => Mode::InTable,
                    t::template => *self.template_modes.last().unwrap_or(&Mode::InTemplate),
                    t::head if !last => Mode::InHead,
                    t::body => Mode::InBody,
                    t::frameset => Mode::InFrameset,
                    t::html if self.head.is_none() => Mode::BeforeHead,
                    t::html => Mode::AfterHead,
                    _ if last => Mode::InBody,
                    _ => continue,
                };
                self.mode = m;
                return;
            }
            if last {
                self.mode = Mode::InBody;
            }
        }
    }

    // ---- dispatch ----

    fn dispatch(&mut self, tok: Token) {
        let mut tok = tok;
        if std::mem::take(&mut self.skip_lf) {
            if let Token::Text(s) = &mut tok {
                if s.starts_with('\n') {
                    s.remove(0);
                    if s.is_empty() {
                        return;
                    }
                }
            }
        }
        let foreign = match self.adjusted().map(|n| self.e(n)) {
            None => false,
            Some(e) if e.ns == Ns::Html => false,
            Some(e) => {
                let mathml_text = e.ns == Ns::MathMl && matches!(e.name, t::mi | t::mo | t::mn | t::ms | t::mtext);
                let html_ip = html_integration(e);
                match &tok {
                    Token::Eof => false,
                    Token::Start(g) => {
                        !(html_ip
                            || (mathml_text && !matches!(g.name, t::mglyph | t::malignmark))
                            || (e.ns == Ns::MathMl && e.name == t::annotation_xml && g.name == t::svg))
                    }
                    Token::Text(_) => !(html_ip || mathml_text),
                    _ => true,
                }
            }
        };
        if foreign {
            self.foreign(tok)
        } else {
            self.process(self.mode, tok)
        }
    }

    fn reprocess(&mut self, tok: Token) {
        self.process(self.mode, tok)
    }

    fn process(&mut self, mode: Mode, tok: Token) {
        match mode {
            Mode::Initial => self.initial(tok),
            Mode::BeforeHtml => self.before_html(tok),
            Mode::BeforeHead => self.before_head(tok),
            Mode::InHead => self.in_head(tok),
            Mode::InHeadNoscript => self.in_head_noscript(tok),
            Mode::AfterHead => self.after_head(tok),
            Mode::InBody => self.in_body(tok),
            Mode::Text => self.text(tok),
            Mode::InTable => self.in_table(tok),
            Mode::InTableText => self.in_table_text(tok),
            Mode::InCaption => self.in_caption(tok),
            Mode::InColumnGroup => self.in_column_group(tok),
            Mode::InTableBody => self.in_table_body(tok),
            Mode::InRow => self.in_row(tok),
            Mode::InCell => self.in_cell(tok),
            Mode::InTemplate => self.in_template(tok),
            Mode::AfterBody => self.after_body(tok),
            Mode::InFrameset => self.in_frameset(tok),
            Mode::AfterFrameset => self.after_frameset(tok),
            Mode::AfterAfterBody => self.after_after_body(tok),
            Mode::AfterAfterFrameset => self.after_after_frameset(tok),
        }
    }

    /// Strip leading whitespace from a text token; `None` when nothing else is left.
    fn strip_ws(tok: Token) -> (String, Option<Token>) {
        match tok {
            Token::Text(s) => {
                let n = s.find(|c| !is_ws(c)).unwrap_or(s.len());
                if n == 0 {
                    return (String::new(), Some(Token::Text(s)));
                }
                let rest = s[n..].to_owned();
                let mut ws = s;
                ws.truncate(n);
                (ws, (!rest.is_empty()).then_some(Token::Text(rest)))
            }
            t => (String::new(), Some(t)),
        }
    }

    fn initial(&mut self, tok: Token) {
        let (_, Some(tok)) = Self::strip_ws(tok) else { return };
        match tok {
            Token::Comment(_) | Token::Pi(..) => self.comment(tok, Some(NodeId::DOC)),
            Token::Doctype(d) => {
                self.doc.quirks = quirks_for(&d);
                let id = self.doc.create(NodeData::Doctype(Box::new(Doctype {
                    name: d.name.unwrap_or_default(),
                    public: d.public,
                    system: d.system,
                })));
                self.doc.append(NodeId::DOC, id);
                self.mode = Mode::BeforeHtml;
            }
            tok => {
                self.doc.quirks = Quirks::Yes;
                self.mode = Mode::BeforeHtml;
                self.reprocess(tok)
            }
        }
    }

    fn before_html(&mut self, tok: Token) {
        let (_, Some(tok)) = Self::strip_ws(tok) else { return };
        match tok {
            Token::Doctype(_) => {}
            Token::Comment(_) | Token::Pi(..) => self.comment(tok, Some(NodeId::DOC)),
            Token::Start(g) if g.name == t::html => {
                self.insert(g);
                self.mode = Mode::BeforeHead;
            }
            Token::End(g) if !matches!(g.name, t::head | t::body | t::html | t::br) => {}
            tok => {
                self.insert_el(t::html, Ns::Html, vec![]);
                self.mode = Mode::BeforeHead;
                self.reprocess(tok)
            }
        }
    }

    fn before_head(&mut self, tok: Token) {
        let (_, Some(tok)) = Self::strip_ws(tok) else { return };
        match tok {
            Token::Doctype(_) => {}
            Token::Comment(_) | Token::Pi(..) => self.comment(tok, None),
            Token::Start(ref g) if g.name == t::html => self.in_body(tok),
            Token::Start(g) if g.name == t::head => {
                self.head = self.insert(g);
                self.mode = Mode::InHead;
            }
            Token::End(g) if !matches!(g.name, t::head | t::body | t::html | t::br) => {}
            tok => {
                self.head = self.insert_el(t::head, Ns::Html, vec![]);
                self.mode = Mode::InHead;
                self.reprocess(tok)
            }
        }
    }

    fn raw(&mut self, tag: Tag, st: State) {
        self.insert(tag);
        self.tok.state = st;
        self.orig = self.mode;
        self.mode = Mode::Text;
    }

    fn in_head(&mut self, tok: Token) {
        let (ws, tok) = Self::strip_ws(tok);
        self.insert_text(ws);
        let Some(tok) = tok else { return };
        match tok {
            Token::Doctype(_) => {}
            Token::Comment(_) | Token::Pi(..) => self.comment(tok, None),
            Token::Start(g) => match g.name {
                t::html => self.in_body(Token::Start(g)),
                t::base | t::basefont | t::bgsound | t::link | t::meta => self.insert_void(g),
                t::title => self.raw(g, State::Rcdata),
                t::noscript if !self.scripting => {
                    self.insert(g);
                    self.mode = Mode::InHeadNoscript;
                }
                t::noscript | t::noframes | t::style => self.raw(g, State::Rawtext),
                t::script => self.raw(g, State::Script),
                t::template => {
                    self.insert(g);
                    self.active.push(Active::Marker);
                    self.frameset_ok = false;
                    self.mode = Mode::InTemplate;
                    self.template_modes.push(Mode::InTemplate);
                }
                t::head => {}
                _ => self.in_head_other(Token::Start(g)),
            },
            Token::End(g) => match g.name {
                t::head => {
                    self.open.pop();
                    self.mode = Mode::AfterHead;
                }
                t::template => {
                    if self.has_template() {
                        self.implied_thoroughly();
                        self.pop_until(t::template);
                        self.clear_active();
                        self.template_modes.pop();
                        self.reset_mode();
                    }
                }
                t::body | t::html | t::br => self.in_head_other(Token::End(g)),
                _ => {}
            },
            tok => self.in_head_other(tok),
        }
    }
    fn in_head_other(&mut self, tok: Token) {
        self.open.pop();
        self.mode = Mode::AfterHead;
        self.reprocess(tok)
    }

    fn in_head_noscript(&mut self, tok: Token) {
        match &tok {
            Token::Doctype(_) => return,
            Token::Comment(_) | Token::Pi(..) => return self.in_head(tok),
            Token::Text(s) if s.chars().all(is_ws) => return self.in_head(tok),
            Token::Start(g) => match g.name {
                t::html => return self.in_body(tok),
                t::basefont | t::bgsound | t::link | t::meta | t::noframes | t::style => return self.in_head(tok),
                t::head | t::noscript => return,
                _ => {}
            },
            Token::End(g) => match g.name {
                t::noscript => {
                    self.open.pop();
                    self.mode = Mode::InHead;
                    return;
                }
                t::br => {}
                _ => return,
            },
            _ => {}
        }
        self.open.pop();
        self.mode = Mode::InHead;
        self.reprocess(tok)
    }

    fn after_head(&mut self, tok: Token) {
        let (ws, tok) = Self::strip_ws(tok);
        self.insert_text(ws);
        let Some(tok) = tok else { return };
        match tok {
            Token::Doctype(_) => return,
            Token::Comment(_) | Token::Pi(..) => return self.comment(tok, None),
            Token::Start(ref g) => match g.name {
                t::html => return self.in_body(tok),
                t::body => {
                    let Token::Start(g) = tok else { unreachable!() };
                    self.insert(g);
                    self.frameset_ok = false;
                    self.mode = Mode::InBody;
                    return;
                }
                t::frameset => {
                    let Token::Start(g) = tok else { unreachable!() };
                    self.insert(g);
                    self.mode = Mode::InFrameset;
                    return;
                }
                t::base | t::basefont | t::bgsound | t::link | t::meta | t::noframes | t::script | t::style | t::template
                | t::title => {
                    let head = self.head;
                    self.open.push(head);
                    self.in_head(tok);
                    self.open.retain(|&x| x != head);
                    return;
                }
                t::head => return,
                _ => {}
            },
            Token::End(ref g) => match g.name {
                t::template => return self.in_head(tok),
                t::body | t::html | t::br => {}
                _ => return,
            },
            _ => {}
        }
        self.insert_el(t::body, Ns::Html, vec![]);
        self.frameset_ok = true;
        self.mode = Mode::InBody;
        self.reprocess(tok)
    }

    fn body_text(&mut self, mut s: String) {
        if s.contains('\0') {
            s = s.replace('\0', "");
        }
        if s.is_empty() {
            return;
        }
        self.reconstruct();
        if self.frameset_ok && s.chars().any(|c| !is_ws(c)) {
            self.frameset_ok = false;
        }
        self.insert_text(s);
    }

    fn in_body(&mut self, tok: Token) {
        match tok {
            Token::Text(s) => self.body_text(s),
            Token::Comment(_) | Token::Pi(..) => self.comment(tok, None),
            Token::Doctype(_) => {}
            Token::Start(g) => self.body_start(g),
            Token::End(g) => self.body_end(g),
            Token::Eof => {
                if !self.template_modes.is_empty() {
                    return self.in_template(Token::Eof);
                }
                self.done = true;
            }
        }
    }

    fn merge_attrs(&mut self, id: NodeId, attrs: Vec<Attr>) {
        for a in attrs {
            if self.doc.attr(id, a.name).is_none() {
                self.doc.set_attr(id, a.name, &a.value);
            }
        }
    }

    fn body_start(&mut self, mut g: Tag) {
        match g.name {
            t::html => {
                if !self.has_template() {
                    self.merge_attrs(self.open[0], g.attrs);
                }
            }
            t::base | t::basefont | t::bgsound | t::link | t::meta | t::noframes | t::script | t::style | t::template | t::title => {
                self.in_head(Token::Start(g))
            }
            t::body => {
                if let Some(&b) = self.open.get(1) {
                    if self.doc.is_html(b, t::body) && !self.has_template() {
                        self.frameset_ok = false;
                        self.merge_attrs(b, g.attrs);
                    }
                }
            }
            t::frameset => {
                if let Some(&b) = self.open.get(1) {
                    if self.doc.is_html(b, t::body) && self.frameset_ok {
                        self.doc.detach(b);
                        self.open.truncate(1);
                        self.insert(g);
                        self.mode = Mode::InFrameset;
                    }
                }
            }
            t::address | t::article | t::aside | t::blockquote | t::center | t::details | t::dialog | t::dir | t::div | t::dl
            | t::fieldset | t::figcaption | t::figure | t::footer | t::header | t::hgroup | t::main | t::menu | t::nav | t::ol
            | t::p | t::search | t::section | t::summary | t::ul => {
                self.close_p_if_open();
                self.insert(g);
            }
            n if heading(n) => {
                self.close_p_if_open();
                if self.doc.elem(self.cur()).is_some_and(|e| e.ns == Ns::Html && heading(e.name)) {
                    self.open.pop();
                }
                self.insert(g);
            }
            t::pre | t::listing => {
                self.close_p_if_open();
                self.insert(g);
                self.skip_lf = true;
                self.frameset_ok = false;
            }
            t::form => {
                let tpl = self.in_template_contents();
                if self.form.is_some() && !tpl {
                    return;
                }
                self.close_p_if_open();
                let id = self.insert(g);
                if !tpl {
                    self.form = id;
                }
            }
            t::li | t::dd | t::dt => {
                self.frameset_ok = false;
                for i in (0..self.open.len()).rev() {
                    let e = self.e(self.open[i]);
                    let hit = if g.name == t::li { e.is(t::li) } else { e.is(t::dd) || e.is(t::dt) };
                    if hit {
                        let n = e.name;
                        self.implied(n);
                        self.pop_until(n);
                        break;
                    }
                    if special(e) && !(e.is(t::address) || e.is(t::div) || e.is(t::p)) {
                        break;
                    }
                }
                self.close_p_if_open();
                self.insert(g);
            }
            t::plaintext => {
                self.close_p_if_open();
                self.insert(g);
                self.tok.state = State::Plaintext;
            }
            t::button => {
                if self.in_scope(t::button) {
                    self.implied(t::empty);
                    self.pop_until(t::button);
                }
                self.reconstruct();
                self.insert(g);
                self.frameset_ok = false;
            }
            t::a => {
                let mut found = None;
                for a in self.active.iter().rev() {
                    match a {
                        Active::Marker => break,
                        Active::Elem(x) if self.e(*x).name == t::a => {
                            found = Some(*x);
                            break;
                        }
                        _ => {}
                    }
                }
                if let Some(x) = found {
                    self.adoption(t::a);
                    if let Some(p) = self.active_pos(x) {
                        self.active.remove(p);
                    }
                    self.open.retain(|&y| y != x);
                }
                self.reconstruct();
                let id = self.insert(g);
                self.push_active(id);
            }
            t::b | t::big | t::code | t::em | t::font | t::i | t::s | t::small | t::strike | t::strong | t::tt | t::u => {
                self.reconstruct();
                let id = self.insert(g);
                self.push_active(id);
            }
            t::nobr => {
                self.reconstruct();
                if self.in_scope(t::nobr) {
                    self.adoption(t::nobr);
                    self.reconstruct();
                }
                let id = self.insert(g);
                self.push_active(id);
            }
            t::applet | t::marquee | t::object => {
                self.reconstruct();
                self.insert(g);
                self.active.push(Active::Marker);
                self.frameset_ok = false;
            }
            t::table => {
                if self.doc.quirks != Quirks::Yes {
                    self.close_p_if_open();
                }
                self.insert(g);
                self.frameset_ok = false;
                self.mode = Mode::InTable;
            }
            t::area | t::br | t::embed | t::img | t::keygen | t::wbr => {
                self.reconstruct();
                self.insert_void(g);
                self.frameset_ok = false;
            }
            t::input => {
                if self.doc.is_html(self.context, t::select) {
                    return;
                }
                if self.in_scope(t::select) {
                    self.pop_until(t::select);
                }
                self.reconstruct();
                let hidden = g.attrs.iter().any(|a| a.name == t::type_ && a.value.eq_ignore_ascii_case("hidden"));
                self.insert_void(g);
                if !hidden {
                    self.frameset_ok = false;
                }
            }
            t::param | t::source | t::track => self.insert_void(g),
            t::hr => {
                self.close_p_if_open();
                if self.in_scope(t::select) {
                    self.implied(t::empty);
                }
                self.insert_void(g);
                self.frameset_ok = false;
            }
            t::image => {
                g.name = t::img;
                self.reprocess_start(g)
            }
            t::textarea => {
                self.raw(g, State::Rcdata);
                self.skip_lf = true;
                self.frameset_ok = false;
            }
            t::xmp => {
                self.close_p_if_open();
                self.reconstruct();
                self.frameset_ok = false;
                self.raw(g, State::Rawtext);
            }
            t::iframe => {
                self.frameset_ok = false;
                self.raw(g, State::Rawtext);
            }
            t::noembed => self.raw(g, State::Rawtext),
            t::noscript if self.scripting => self.raw(g, State::Rawtext),
            t::select => {
                if self.doc.is_html(self.context, t::select) {
                    return;
                }
                if self.in_scope(t::select) {
                    self.pop_until(t::select);
                    return;
                }
                self.reconstruct();
                self.insert(g);
                self.frameset_ok = false;
            }
            t::option => {
                if self.in_scope(t::select) {
                    self.implied(t::optgroup);
                } else if self.cur_is(t::option) {
                    self.open.pop();
                }
                self.reconstruct();
                self.insert(g);
            }
            t::optgroup => {
                if self.in_scope(t::select) {
                    self.implied(t::empty);
                } else if self.cur_is(t::option) {
                    self.open.pop();
                }
                self.reconstruct();
                self.insert(g);
            }
            t::rb | t::rtc => {
                if self.in_scope(t::ruby) {
                    self.implied(t::empty);
                }
                self.insert(g);
            }
            t::rp | t::rt => {
                if self.in_scope(t::ruby) {
                    self.implied(t::rtc);
                }
                self.insert(g);
            }
            t::math | t::svg => {
                self.reconstruct();
                let ns = if g.name == t::svg { Ns::Svg } else { Ns::MathMl };
                self.insert_foreign(g, ns);
            }
            t::caption | t::col | t::colgroup | t::frame | t::head | t::tbody | t::td | t::tfoot | t::th | t::thead | t::tr => {}
            _ => {
                self.reconstruct();
                self.insert(g);
            }
        }
    }
    fn reprocess_start(&mut self, g: Tag) {
        self.reprocess(Token::Start(g))
    }

    fn insert_foreign(&mut self, mut g: Tag, ns: Ns) {
        for a in &mut g.attrs {
            let s = a.name.as_str();
            match ns {
                Ns::Svg => {
                    if let Ok(i) = SVG_ATTRS.binary_search_by_key(&s, |x| x.0) {
                        a.name = Atom::new(SVG_ATTRS[i].1);
                    }
                }
                Ns::MathMl if s == "definitionurl" => a.name = Atom::new("definitionURL"),
                _ => {}
            }
            a.ns = match s {
                "xlink:actuate" | "xlink:arcrole" | "xlink:href" | "xlink:role" | "xlink:show" | "xlink:title" | "xlink:type" => {
                    AttrNs::XLink
                }
                "xml:lang" | "xml:space" => AttrNs::Xml,
                "xmlns" | "xmlns:xlink" => AttrNs::Xmlns,
                _ => AttrNs::None,
            };
        }
        self.insert_el(g.name, ns, g.attrs);
        if g.self_closing {
            self.open.pop();
        }
    }

    fn body_end(&mut self, g: Tag) {
        let n = g.name;
        match n {
            t::template => self.in_head(Token::End(g)),
            t::body | t::html => {
                if self.in_scope(t::body) {
                    self.mode = Mode::AfterBody;
                    if n == t::html {
                        self.reprocess(Token::End(g));
                    }
                }
            }
            t::address | t::article | t::aside | t::blockquote | t::button | t::center | t::details | t::dialog | t::dir | t::div
            | t::dl | t::fieldset | t::figcaption | t::figure | t::footer | t::header | t::hgroup | t::listing | t::main
            | t::menu | t::nav | t::ol | t::pre | t::search | t::section | t::select | t::summary | t::ul => {
                if self.in_scope(n) {
                    self.implied(t::empty);
                    self.pop_until(n);
                }
            }
            t::form => {
                if !self.in_template_contents() {
                    let node = std::mem::replace(&mut self.form, NodeId::NONE);
                    if node.is_none() || !self.in_scope_by(Scope::Default, |x, _| x == node) {
                        return;
                    }
                    self.implied(t::empty);
                    self.open.retain(|&x| x != node);
                } else if self.in_scope(t::form) {
                    self.implied(t::empty);
                    self.pop_until(t::form);
                }
            }
            t::p => {
                if !self.in_scope_by(Scope::Button, |_, e| e.is(t::p)) {
                    self.insert_el(t::p, Ns::Html, vec![]);
                }
                self.close_p();
            }
            t::li => {
                if self.in_scope_by(Scope::List, |_, e| e.is(t::li)) {
                    self.implied(t::li);
                    self.pop_until(t::li);
                }
            }
            t::dd | t::dt => {
                if self.in_scope(n) {
                    self.implied(n);
                    self.pop_until(n);
                }
            }
            n if heading(n) => {
                if self.in_scope_by(Scope::Default, |_, e| e.ns == Ns::Html && heading(e.name)) {
                    self.implied(t::empty);
                    self.pop_until_in(&[t::h1, t::h2, t::h3, t::h4, t::h5, t::h6]);
                }
            }
            t::a | t::b | t::big | t::code | t::em | t::font | t::i | t::nobr | t::s | t::small | t::strike | t::strong | t::tt
            | t::u => self.adoption(n),
            t::applet | t::marquee | t::object => {
                if self.in_scope(n) {
                    self.implied(t::empty);
                    self.pop_until(n);
                    self.clear_active();
                }
            }
            t::br => {
                self.reconstruct();
                self.insert_el(t::br, Ns::Html, vec![]);
                self.open.pop();
                self.frameset_ok = false;
            }
            _ => self.any_other_end(n),
        }
    }

    fn text(&mut self, tok: Token) {
        match tok {
            Token::Text(s) => self.insert_text(s),
            Token::Eof => {
                self.open.pop();
                self.mode = self.orig;
                self.reprocess(Token::Eof)
            }
            Token::End(g) => {
                let n = self.open.pop();
                self.mode = self.orig;
                if g.name == t::script {
                    self.script_done = n;
                }
            }
            _ => {}
        }
    }

    fn in_table(&mut self, tok: Token) {
        match tok {
            Token::Text(_) if self.cur_in(&[t::table, t::tbody, t::template, t::tfoot, t::thead, t::tr]) => {
                self.pending_table.clear();
                self.orig = self.mode;
                self.mode = Mode::InTableText;
                self.in_table_text(tok)
            }
            Token::Comment(_) | Token::Pi(..) => self.comment(tok, None),
            Token::Doctype(_) => {}
            Token::Start(g) => match g.name {
                t::caption => {
                    self.clear_to(&[t::table]);
                    self.active.push(Active::Marker);
                    self.insert(g);
                    self.mode = Mode::InCaption;
                }
                t::colgroup => {
                    self.clear_to(&[t::table]);
                    self.insert(g);
                    self.mode = Mode::InColumnGroup;
                }
                t::col => {
                    self.clear_to(&[t::table]);
                    self.insert_el(t::colgroup, Ns::Html, vec![]);
                    self.mode = Mode::InColumnGroup;
                    self.reprocess_start(g)
                }
                t::tbody | t::tfoot | t::thead => {
                    self.clear_to(&[t::table]);
                    self.insert(g);
                    self.mode = Mode::InTableBody;
                }
                t::td | t::th | t::tr => {
                    self.clear_to(&[t::table]);
                    self.insert_el(t::tbody, Ns::Html, vec![]);
                    self.mode = Mode::InTableBody;
                    self.reprocess_start(g)
                }
                t::table => {
                    if self.in_table_scope(t::table) {
                        self.pop_until(t::table);
                        self.reset_mode();
                        self.reprocess_start(g)
                    }
                }
                t::style | t::script | t::template => self.in_head(Token::Start(g)),
                t::input if g.attrs.iter().any(|a| a.name == t::type_ && a.value.eq_ignore_ascii_case("hidden")) => {
                    self.insert_void(g)
                }
                t::form => {
                    if self.in_template_contents() {
                        self.insert_void(g);
                    } else if self.form.is_none() {
                        self.form = self.insert(g);
                        self.open.pop();
                    }
                }
                _ => self.foster_body(Token::Start(g)),
            },
            Token::End(g) => match g.name {
                t::table => {
                    if self.in_table_scope(t::table) {
                        self.pop_until(t::table);
                        self.reset_mode();
                    }
                }
                t::body | t::caption | t::col | t::colgroup | t::html | t::tbody | t::td | t::tfoot | t::th | t::thead | t::tr => {}
                t::template => self.in_head(Token::End(g)),
                _ => self.foster_body(Token::End(g)),
            },
            Token::Eof => self.in_body(tok),
            tok => self.foster_body(tok),
        }
    }
    fn foster_body(&mut self, tok: Token) {
        self.foster = true;
        self.in_body(tok);
        self.foster = false;
    }
    fn in_table_text(&mut self, tok: Token) {
        if let Token::Text(s) = &tok {
            self.pending_table.extend(s.chars().filter(|&c| c != '\0'));
            return;
        }
        let s = std::mem::take(&mut self.pending_table);
        self.mode = self.orig;
        if s.chars().any(|c| !is_ws(c)) {
            self.foster_body(Token::Text(s));
        } else {
            self.insert_text(s);
        }
        self.reprocess(tok)
    }

    fn in_caption(&mut self, tok: Token) {
        let close = match &tok {
            Token::Start(g) => {
                matches!(g.name, t::caption | t::col | t::colgroup | t::tbody | t::td | t::tfoot | t::th | t::thead | t::tr)
            }
            Token::End(g) => match g.name {
                t::caption | t::table => true,
                t::body | t::col | t::colgroup | t::html | t::tbody | t::td | t::tfoot | t::th | t::thead | t::tr => return,
                _ => false,
            },
            _ => false,
        };
        if !close {
            return self.in_body(tok);
        }
        if !self.in_table_scope(t::caption) {
            return;
        }
        self.implied(t::empty);
        self.pop_until(t::caption);
        self.clear_active();
        self.mode = Mode::InTable;
        if !matches!(&tok, Token::End(g) if g.name == t::caption) {
            self.reprocess(tok);
        }
    }

    fn in_column_group(&mut self, tok: Token) {
        let (ws, tok) = Self::strip_ws(tok);
        self.insert_text(ws);
        let Some(tok) = tok else { return };
        match tok {
            Token::Comment(_) | Token::Pi(..) => return self.comment(tok, None),
            Token::Doctype(_) => return,
            Token::Start(ref g) => match g.name {
                t::html => return self.in_body(tok),
                t::col => {
                    let Token::Start(g) = tok else { unreachable!() };
                    return self.insert_void(g);
                }
                t::template => return self.in_head(tok),
                _ => {}
            },
            Token::End(ref g) => match g.name {
                t::colgroup => {
                    if self.cur_is(t::colgroup) {
                        self.open.pop();
                        self.mode = Mode::InTable;
                    }
                    return;
                }
                t::col => return,
                t::template => return self.in_head(tok),
                _ => {}
            },
            Token::Eof => return self.in_body(tok),
            _ => {}
        }
        if self.cur_is(t::colgroup) {
            self.open.pop();
            self.mode = Mode::InTable;
            self.reprocess(tok)
        }
    }

    fn in_table_body(&mut self, tok: Token) {
        const CTX: [Atom; 3] = [t::tbody, t::tfoot, t::thead];
        match &tok {
            Token::Start(g) => match g.name {
                t::tr => {
                    self.clear_to(&CTX);
                    let Token::Start(g) = tok else { unreachable!() };
                    self.insert(g);
                    self.mode = Mode::InRow;
                    return;
                }
                t::th | t::td => {
                    self.clear_to(&CTX);
                    self.insert_el(t::tr, Ns::Html, vec![]);
                    self.mode = Mode::InRow;
                    return self.reprocess(tok);
                }
                t::caption | t::col | t::colgroup | t::tbody | t::tfoot | t::thead => {}
                _ => return self.in_table(tok),
            },
            Token::End(g) => match g.name {
                t::tbody | t::tfoot | t::thead => {
                    if self.in_table_scope(g.name) {
                        self.clear_to(&CTX);
                        self.open.pop();
                        self.mode = Mode::InTable;
                    }
                    return;
                }
                t::table => {}
                t::body | t::caption | t::col | t::colgroup | t::html | t::td | t::th | t::tr => return,
                _ => return self.in_table(tok),
            },
            _ => return self.in_table(tok),
        }
        if CTX.iter().any(|&n| self.in_table_scope(n)) {
            self.clear_to(&CTX);
            self.open.pop();
            self.mode = Mode::InTable;
            self.reprocess(tok)
        }
    }

    fn in_row(&mut self, tok: Token) {
        let mut again = true;
        match &tok {
            Token::Start(g) => match g.name {
                t::th | t::td => {
                    self.clear_to(&[t::tr]);
                    let Token::Start(g) = tok else { unreachable!() };
                    self.insert(g);
                    self.mode = Mode::InCell;
                    self.active.push(Active::Marker);
                    return;
                }
                t::caption | t::col | t::colgroup | t::tbody | t::tfoot | t::thead | t::tr => {}
                _ => return self.in_table(tok),
            },
            Token::End(g) => match g.name {
                t::tr => again = false,
                t::table => {}
                t::tbody | t::tfoot | t::thead => {
                    if !self.in_table_scope(g.name) {
                        return;
                    }
                }
                t::body | t::caption | t::col | t::colgroup | t::html | t::td | t::th => return,
                _ => return self.in_table(tok),
            },
            _ => return self.in_table(tok),
        }
        if self.in_table_scope(t::tr) {
            self.clear_to(&[t::tr]);
            self.open.pop();
            self.mode = Mode::InTableBody;
            if again {
                self.reprocess(tok)
            }
        }
    }

    fn close_cell(&mut self) {
        self.implied(t::empty);
        self.pop_until_in(&[t::td, t::th]);
        self.clear_active();
        self.mode = Mode::InRow;
    }
    fn in_cell(&mut self, tok: Token) {
        match &tok {
            Token::Start(g) => {
                if matches!(g.name, t::caption | t::col | t::colgroup | t::tbody | t::td | t::tfoot | t::th | t::thead | t::tr) {
                    if self.in_table_scope(t::td) || self.in_table_scope(t::th) {
                        self.close_cell();
                        self.reprocess(tok);
                    }
                    return;
                }
            }
            Token::End(g) => match g.name {
                t::td | t::th => {
                    if self.in_table_scope(g.name) {
                        self.implied(t::empty);
                        self.pop_until(g.name);
                        self.clear_active();
                        self.mode = Mode::InRow;
                    }
                    return;
                }
                t::body | t::caption | t::col | t::colgroup | t::html => return,
                t::table | t::tbody | t::tfoot | t::thead | t::tr => {
                    if self.in_table_scope(g.name) {
                        self.close_cell();
                        self.reprocess(tok);
                    }
                    return;
                }
                _ => {}
            },
            _ => {}
        }
        self.in_body(tok)
    }

    fn in_template(&mut self, tok: Token) {
        let next = match &tok {
            Token::Text(_) | Token::Comment(_) | Token::Pi(..) | Token::Doctype(_) => return self.in_body(tok),
            Token::Start(g) => match g.name {
                t::base | t::basefont | t::bgsound | t::link | t::meta | t::noframes | t::script | t::style | t::template
                | t::title => return self.in_head(tok),
                t::caption | t::colgroup | t::tbody | t::tfoot | t::thead => Mode::InTable,
                t::col => Mode::InColumnGroup,
                t::tr => Mode::InTableBody,
                t::td | t::th => Mode::InRow,
                _ => Mode::InBody,
            },
            Token::End(g) => {
                if g.name == t::template {
                    self.in_head(tok)
                }
                return;
            }
            Token::Eof => {
                if !self.has_template() {
                    self.done = true;
                    return;
                }
                self.pop_until(t::template);
                self.clear_active();
                self.template_modes.pop();
                self.reset_mode();
                return self.reprocess(tok);
            }
        };
        self.template_modes.pop();
        self.template_modes.push(next);
        self.mode = next;
        self.reprocess(tok)
    }

    fn after_body(&mut self, tok: Token) {
        match &tok {
            Token::Text(s) => {
                let n = s.find(|c| !is_ws(c)).unwrap_or(s.len());
                if n == s.len() {
                    return self.in_body(tok);
                }
            }
            Token::Comment(_) | Token::Pi(..) => return self.comment(tok, Some(self.open[0])),
            Token::Doctype(_) => return,
            Token::Start(g) if g.name == t::html => return self.in_body(tok),
            Token::End(g) if g.name == t::html => {
                if self.context.is_none() {
                    self.mode = Mode::AfterAfterBody;
                }
                return;
            }
            Token::Eof => {
                self.done = true;
                return;
            }
            _ => {}
        }
        self.mode = Mode::InBody;
        self.reprocess(tok)
    }

    fn frameset_ws(&mut self, tok: &Token) -> bool {
        if let Token::Text(s) = tok {
            self.insert_text(s.chars().filter(|&c| is_ws(c)).collect());
            return true;
        }
        false
    }
    fn in_frameset(&mut self, tok: Token) {
        if self.frameset_ws(&tok) {
            return;
        }
        match tok {
            Token::Comment(_) | Token::Pi(..) => self.comment(tok, None),
            Token::Start(g) => match g.name {
                t::html => self.in_body(Token::Start(g)),
                t::frameset => {
                    self.insert(g);
                }
                t::frame => self.insert_void(g),
                t::noframes => self.in_head(Token::Start(g)),
                _ => {}
            },
            Token::End(g) if g.name == t::frameset && self.open.len() > 1 => {
                self.open.pop();
                if self.context.is_none() && !self.cur_is(t::frameset) {
                    self.mode = Mode::AfterFrameset;
                }
            }
            Token::Eof => self.done = true,
            _ => {}
        }
    }
    fn after_frameset(&mut self, tok: Token) {
        if self.frameset_ws(&tok) {
            return;
        }
        match tok {
            Token::Comment(_) | Token::Pi(..) => self.comment(tok, None),
            Token::Start(g) if g.name == t::html => self.in_body(Token::Start(g)),
            Token::Start(g) if g.name == t::noframes => self.in_head(Token::Start(g)),
            Token::End(g) if g.name == t::html => self.mode = Mode::AfterAfterFrameset,
            Token::Eof => self.done = true,
            _ => {}
        }
    }
    fn after_after_body(&mut self, tok: Token) {
        match &tok {
            Token::Comment(_) | Token::Pi(..) => return self.comment(tok, Some(NodeId::DOC)),
            Token::Doctype(_) => return self.in_body(tok),
            Token::Text(s) if s.chars().all(is_ws) => return self.in_body(tok),
            Token::Start(g) if g.name == t::html => return self.in_body(tok),
            Token::Eof => {
                self.done = true;
                return;
            }
            _ => {}
        }
        self.mode = Mode::InBody;
        self.reprocess(tok)
    }
    fn after_after_frameset(&mut self, tok: Token) {
        match tok {
            Token::Comment(_) | Token::Pi(..) => self.comment(tok, Some(NodeId::DOC)),
            Token::Text(s) => {
                let ws: String = s.chars().filter(|&c| is_ws(c)).collect();
                if !ws.is_empty() {
                    self.in_body(Token::Text(ws));
                }
            }
            Token::Start(g) if g.name == t::html => self.in_body(Token::Start(g)),
            Token::Start(g) if g.name == t::noframes => self.in_head(Token::Start(g)),
            Token::Eof => self.done = true,
            _ => {}
        }
    }

    // ---- foreign content ----

    fn foreign(&mut self, tok: Token) {
        match tok {
            Token::Text(mut s) => {
                // NUL becomes U+FFFD but, unlike a literal U+FFFD, leaves frameset-ok alone.
                if s.chars().any(|c| !is_ws(c) && c != '\0') {
                    self.frameset_ok = false;
                }
                if s.contains('\0') {
                    s = s.replace('\0', "\u{fffd}");
                }
                self.insert_text(s);
            }
            Token::Comment(_) | Token::Pi(..) => self.comment(tok, None),
            Token::Doctype(_) => {}
            Token::Start(mut g) => {
                let breakout = matches!(
                    g.name,
                    t::b | t::big | t::blockquote | t::body | t::br | t::center | t::code | t::dd | t::div | t::dl | t::dt | t::em
                        | t::embed | t::h1 | t::h2 | t::h3 | t::h4 | t::h5 | t::h6 | t::head | t::hr | t::i | t::img | t::li
                        | t::listing | t::menu | t::meta | t::nobr | t::ol | t::p | t::pre | t::ruby | t::s | t::small | t::span
                        | t::strong | t::strike | t::sub | t::sup | t::table | t::tt | t::u | t::ul | t::var
                ) || (g.name == t::font && g.attrs.iter().any(|a| matches!(a.name, t::color | t::face | t::size)));
                if breakout {
                    return self.breakout(Token::Start(g));
                }
                let ns = self.adjusted().map_or(Ns::Html, |n| self.e(n).ns);
                if ns == Ns::Svg {
                    if let Ok(i) = SVG_TAGS.binary_search_by_key(&g.name.as_str(), |x| x.0) {
                        g.name = Atom::new(SVG_TAGS[i].1);
                    }
                }
                self.insert_foreign(g, ns);
            }
            Token::End(g) if matches!(g.name, t::br | t::p) => self.breakout(Token::End(g)),
            Token::End(g) => {
                let mut i = self.open.len() - 1;
                loop {
                    if i == 0 {
                        return;
                    }
                    let e = self.e(self.open[i]);
                    if e.ns != Ns::Html && e.name.as_str().eq_ignore_ascii_case(g.name.as_str()) {
                        self.open.truncate(i);
                        return;
                    }
                    i -= 1;
                    if self.e(self.open[i]).ns == Ns::Html {
                        return self.process(self.mode, Token::End(g));
                    }
                }
            }
            Token::Eof => self.process(self.mode, Token::Eof),
        }
    }
    fn breakout(&mut self, tok: Token) {
        while self.open.len() > 1 {
            let e = self.e(self.cur());
            if e.ns == Ns::Html || html_integration(e) || (e.ns == Ns::MathMl && matches!(e.name, t::mi | t::mo | t::mn | t::ms | t::mtext)) {
                break;
            }
            self.open.pop();
        }
        self.process(self.mode, tok)
    }
}

/// `<selectedcontent>` inside a `<select>` shows a copy of the selected option's children.
fn mirror_selected_content(doc: &mut Document) {
    let targets: Vec<NodeId> = doc.descendants(NodeId::DOC).filter(|&n| doc.is_html(n, t::selectedcontent)).collect();
    for sc in targets {
        let Some(select) = doc.ancestors(sc).find(|&a| doc.is_html(a, t::select)) else { continue };
        if doc.attr(select, t::multiple).is_some() {
            continue;
        }
        let options: Vec<NodeId> = doc.descendants(select).filter(|&n| doc.is_html(n, t::option)).collect();
        let chosen = options
            .iter()
            .rfind(|&&o| doc.attr(o, t::selected).is_some())
            .or(options.iter().find(|&&o| doc.attr(o, t::disabled).is_none()));
        let Some(&opt) = chosen else { continue };
        if doc.ancestors(sc).any(|a| a == opt) {
            continue;
        }
        doc.remove_children(sc);
        clone_children(doc, opt, sc);
    }
}

fn clone_children(doc: &mut Document, from: NodeId, to: NodeId) {
    let kids: Vec<NodeId> = doc.children(from).collect();
    for k in kids {
        let copy = match &doc.node(k).data {
            NodeData::Text(s) => {
                let s = s.clone();
                doc.create(NodeData::Text(s))
            }
            NodeData::Comment(s) => {
                let s = s.clone();
                doc.create(NodeData::Comment(s))
            }
            NodeData::Element(e) => {
                let (n, ns, a) = (e.name, e.ns, e.attrs.clone());
                doc.create_element(n, ns, a)
            }
            _ => continue,
        };
        doc.append(to, copy);
        clone_children(doc, k, copy);
    }
}

fn html_integration(e: &Element) -> bool {
    match e.ns {
        Ns::Svg => matches!(e.name, t::foreignObject | t::desc | t::title),
        Ns::Other => false,
        Ns::MathMl => {
            e.name == t::annotation_xml
                && e.attr(t::encoding).is_some_and(|v| {
                    v.eq_ignore_ascii_case("text/html") || v.eq_ignore_ascii_case("application/xhtml+xml")
                })
        }
        Ns::Html => false,
    }
}

fn quirks_for(d: &DoctypeTok) -> Quirks {
    let public = d.public.as_deref().unwrap_or("").to_ascii_lowercase();
    let system = d.system.as_deref().unwrap_or("").to_ascii_lowercase();
    const PREFIX: &[&str] = &[
        "+//silmaril//dtd html pro v0r11 19970101//", "-//as//dtd html 3.0 aswedit + extensions//",
        "-//advasoft ltd//dtd html 3.0 aswedit + extensions//", "-//ietf//dtd html 2.0 level 1//",
        "-//ietf//dtd html 2.0 level 2//", "-//ietf//dtd html 2.0 strict level 1//", "-//ietf//dtd html 2.0 strict level 2//",
        "-//ietf//dtd html 2.0 strict//", "-//ietf//dtd html 2.0//", "-//ietf//dtd html 2.1e//", "-//ietf//dtd html 3.0//",
        "-//ietf//dtd html 3.2 final//", "-//ietf//dtd html 3.2//", "-//ietf//dtd html 3//", "-//ietf//dtd html level 0//",
        "-//ietf//dtd html level 1//", "-//ietf//dtd html level 2//", "-//ietf//dtd html level 3//",
        "-//ietf//dtd html strict level 0//", "-//ietf//dtd html strict level 1//", "-//ietf//dtd html strict level 2//",
        "-//ietf//dtd html strict level 3//", "-//ietf//dtd html strict//", "-//ietf//dtd html//",
        "-//metrius//dtd metrius presentational//", "-//microsoft//dtd internet explorer 2.0 html strict//",
        "-//microsoft//dtd internet explorer 2.0 html//", "-//microsoft//dtd internet explorer 2.0 tables//",
        "-//microsoft//dtd internet explorer 3.0 html strict//", "-//microsoft//dtd internet explorer 3.0 html//",
        "-//microsoft//dtd internet explorer 3.0 tables//", "-//netscape comm. corp.//dtd html//",
        "-//netscape comm. corp.//dtd strict html//", "-//o'reilly and associates//dtd html 2.0//",
        "-//o'reilly and associates//dtd html extended 1.0//", "-//o'reilly and associates//dtd html extended relaxed 1.0//",
        "-//sq//dtd html 2.0 hotmetal + extensions//", "-//softquad software//dtd hotmetal pro 6.0::19990601::extensions to html 4.0//",
        "-//softquad//dtd hotmetal pro 4.0::19971010::extensions to html 4.0//", "-//spyglass//dtd html 2.0 extended//",
        "-//sun microsystems corp.//dtd hotjava html//", "-//sun microsystems corp.//dtd hotjava strict html//",
        "-//w3c//dtd html 3 1995-03-24//", "-//w3c//dtd html 3.2 draft//", "-//w3c//dtd html 3.2 final//", "-//w3c//dtd html 3.2//",
        "-//w3c//dtd html 3.2s draft//", "-//w3c//dtd html 4.0 frameset//", "-//w3c//dtd html 4.0 transitional//",
        "-//w3c//dtd html experimental 19960712//", "-//w3c//dtd html experimental 970421//", "-//w3c//dtd w3 html//",
        "-//w3o//dtd w3 html 3.0//", "-//webtechs//dtd mozilla html 2.0//", "-//webtechs//dtd mozilla html//",
    ];
    let html4 = ["-//w3c//dtd html 4.01 frameset//", "-//w3c//dtd html 4.01 transitional//"];
    let xhtml = ["-//w3c//dtd xhtml 1.0 frameset//", "-//w3c//dtd xhtml 1.0 transitional//"];
    if d.force_quirks
        || d.name.as_deref() != Some("html")
        || matches!(&*public, "-//w3o//dtd w3 html strict 3.0//en//" | "-/w3c/dtd html 4.0 transitional/en" | "html")
        || system == "http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd"
        || PREFIX.iter().any(|p| public.starts_with(p))
        || (d.system.is_none() && html4.iter().any(|p| public.starts_with(p)))
    {
        return Quirks::Yes;
    }
    if xhtml.iter().any(|p| public.starts_with(p)) || html4.iter().any(|p| public.starts_with(p)) {
        return Quirks::Limited;
    }
    Quirks::No
}
