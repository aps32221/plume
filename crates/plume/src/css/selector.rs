//! Selectors level 4: parsing, specificity and matching.
use super::token::{tokenize, Tok, P};
use crate::atom::{t, Atom, FxMap};
use crate::dom::*;
use crate::style::damage::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Comb {
    Descendant,
    Child,
    Next,
    Later,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum PseudoEl {
    Before,
    After,
    Marker,
    FirstLine,
    FirstLetter,
    Placeholder,
    Selection,
    Backdrop,
    /// Accepted for compatibility; never matches.
    Unknown,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttrOp {
    Exists,
    Eq,
    Includes,
    Dash,
    Prefix,
    Suffix,
    Substr,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pc {
    Scope,
    Root,
    Empty,
    FirstChild,
    LastChild,
    OnlyChild,
    FirstOfType,
    LastOfType,
    OnlyOfType,
    Link,
    Visited,
    Hover,
    Active,
    Focus,
    FocusVisible,
    FocusWithin,
    Target,
    Checked,
    Default,
    Disabled,
    Enabled,
    Required,
    Optional,
    ReadOnly,
    ReadWrite,
    PlaceholderShown,
    Indeterminate,
    Defined,
    Open,
    Over(Over),
    Never,
}
#[derive(Clone, Debug)]
pub enum Comp {
    Universal,
    /// lowercase name (for HTML elements), name as written
    Tag(Atom, Atom),
    Id(Atom),
    Class(Atom),
    Attr { name: Atom, lower: Atom, op: AttrOp, value: Box<str>, ci: Option<bool> },
    Pc(Pc),
    Is(Rc<[Selector]>),
    Where(Rc<[Selector]>),
    Not(Rc<[Selector]>),
    Has(Rc<[(Comb, Selector)]>),
    Nth { a: i32, b: i32, last: bool, of_type: bool, of: Option<Rc<[Selector]>> },
    Lang(Rc<[Box<str>]>),
    Dir(bool),
}
#[derive(Clone, Debug)]
pub struct Selector {
    /// Compounds from right to left, each with the combinator that joins it to the one on its right.
    pub parts: Vec<(Comb, Vec<Comp>)>,
    pub pseudo: Option<PseudoEl>,
    pub spec: u32,
}

const ID: u32 = 1 << 20;
const CLASS: u32 = 1 << 10;

/// Parent selectors for `&` in nested rules.
pub type Nest = Option<Rc<[Selector]>>;

/// Parse a selector list; `None` if any selector is invalid.
pub fn parse_list(p: &mut P, nest: &Nest) -> Option<Vec<Selector>> {
    p.split_commas().into_iter().map(|mut q| parse_complex(&mut q, nest, false).map(|x| x.1)).collect()
}
fn parse_forgiving(p: &mut P, nest: &Nest) -> Vec<Selector> {
    p.split_commas().into_iter().filter_map(|mut q| parse_complex(&mut q, nest, false).map(|x| x.1)).filter(|s| s.pseudo.is_none()).collect()
}
pub fn parse_str(s: &str) -> Option<Vec<Selector>> {
    let toks = tokenize(s);
    parse_list(&mut P::new(&toks, s), &None)
}

fn combinator(p: &mut P) -> Option<Comb> {
    let had_ws = p.raw_peek() == Some(&Tok::Ws);
    let c = match p.peek()? {
        Tok::Delim('>') => Comb::Child,
        Tok::Delim('+') => Comb::Next,
        Tok::Delim('~') => Comb::Later,
        _ if had_ws => return Some(Comb::Descendant),
        _ => return None,
    };
    p.i += 1;
    p.skip_ws();
    Some(c)
}

/// One complex selector. With `relative`, a leading combinator is returned (for `:has()`).
fn parse_complex(p: &mut P, nest: &Nest, relative: bool) -> Option<(Comb, Selector)> {
    p.skip_ws();
    let mut lead = Comb::Descendant;
    let mut explicit_lead = false;
    if matches!(p.raw_peek(), Some(Tok::Delim('>' | '+' | '~'))) {
        if !relative && nest.is_none() {
            return None;
        }
        lead = combinator(p)?;
        explicit_lead = true;
    }
    let mut parts: Vec<(Comb, Vec<Comp>)> = vec![];
    let mut pseudo = None;
    let mut has_nest = false;
    let mut spec = 0;
    loop {
        let comps = parse_compound(p, nest, &mut pseudo, &mut has_nest, &mut spec)?;
        parts.push((Comb::Descendant, comps));
        if p.clone().done() {
            break;
        }
        if pseudo.is_some() {
            return None;
        }
        let c = combinator(p)?;
        parts.last_mut().unwrap().0 = c; // joins this compound to the next one on the right
    }
    if let (Some(n), false, false) = (nest, relative, has_nest && !explicit_lead) {
        parts.insert(0, (lead, vec![Comp::Is(n.clone())]));
        spec += n.iter().map(|s| s.spec).max().unwrap_or(0);
    }
    // Reverse so that index 0 is the subject; each entry keeps the combinator to its right neighbour.
    parts.reverse();
    Some((lead, Selector { parts, pseudo, spec }))
}

fn parse_compound(p: &mut P, nest: &Nest, pseudo: &mut Option<PseudoEl>, has_nest: &mut bool, spec: &mut u32) -> Option<Vec<Comp>> {
    let mut out = vec![];
    // Type selector, optionally with a namespace prefix (`*|a`, `|a`).
    match p.raw_peek()? {
        Tok::Ident(s) => {
            p.i += 1;
            if p.raw_peek() == Some(&Tok::Delim('|')) && !matches!(p.t.get(p.i + 1).map(|t| &t.t), Some(Tok::Delim('='))) {
                return None; // undeclared namespace prefix
            }
            out.push(Comp::Tag(Atom::new(&s.to_ascii_lowercase()), Atom::new(s)));
            *spec += 1;
        }
        Tok::Delim(c @ ('*' | '|')) => {
            p.i += 1;
            let ns = *c == '|' || (p.raw_peek() == Some(&Tok::Delim('|')) && {
                p.i += 1;
                true
            });
            if ns {
                match p.raw_next()? {
                    Tok::Ident(s) => {
                        out.push(Comp::Tag(Atom::new(&s.to_ascii_lowercase()), Atom::new(s)));
                        *spec += 1;
                    }
                    Tok::Delim('*') => out.push(Comp::Universal),
                    _ => return None,
                }
            } else {
                out.push(Comp::Universal);
            }
        }
        _ => {}
    }
    loop {
        match p.raw_peek() {
            Some(Tok::Hash(s, true)) => {
                p.i += 1;
                out.push(Comp::Id(Atom::new(s)));
                *spec += ID;
            }
            Some(Tok::Delim('.')) => {
                p.i += 1;
                let Some(Tok::Ident(s)) = p.raw_next() else { return None };
                out.push(Comp::Class(Atom::new(s)));
                *spec += CLASS;
            }
            Some(Tok::Delim('&')) => {
                p.i += 1;
                *has_nest = true;
                match nest {
                    Some(n) => {
                        *spec += n.iter().map(|s| s.spec).max().unwrap_or(0);
                        out.push(Comp::Is(n.clone()));
                    }
                    None => out.push(Comp::Pc(Pc::Root)),
                }
            }
            Some(Tok::OpenSq) => {
                p.i += 1;
                let mut b = p.block();
                out.push(parse_attr(&mut b)?);
                *spec += CLASS;
            }
            Some(Tok::Colon) => {
                p.i += 1;
                if p.raw_peek() == Some(&Tok::Colon) {
                    p.i += 1;
                    let name = match p.raw_next()? {
                        Tok::Ident(s) => s.to_ascii_lowercase(),
                        Tok::Function(s) => {
                            p.block();
                            s.to_ascii_lowercase()
                        }
                        _ => return None,
                    };
                    *pseudo = Some(pseudo_el(&name)?);
                    *spec += 1;
                    // Only user-action pseudo-classes may follow.
                    while p.raw_peek() == Some(&Tok::Colon) {
                        p.i += 1;
                        let Some(Tok::Ident(s)) = p.raw_next() else { return None };
                        out.push(Comp::Pc(simple_pc(&s.to_ascii_lowercase())?));
                        *spec += CLASS;
                    }
                    return Some(if out.is_empty() { vec![Comp::Universal] } else { out });
                }
                match p.raw_next()? {
                    Tok::Ident(s) => {
                        let l = s.to_ascii_lowercase();
                        if matches!(&*l, "before" | "after" | "first-line" | "first-letter") {
                            *pseudo = pseudo_el(&l);
                            *spec += 1;
                            return Some(if out.is_empty() { vec![Comp::Universal] } else { out });
                        }
                        if l == "scope" {
                            out.push(Comp::Pc(Pc::Scope));
                        } else {
                            out.push(Comp::Pc(simple_pc(&l)?));
                        }
                        *spec += CLASS;
                    }
                    Tok::Function(s) => {
                        let l = s.to_ascii_lowercase();
                        let mut a = p.block();
                        out.push(func_pc(&l, &mut a, nest, spec, has_nest)?);
                    }
                    _ => return None,
                }
            }
            _ => break,
        }
    }
    (!out.is_empty()).then_some(out)
}

fn pseudo_el(n: &str) -> Option<PseudoEl> {
    Some(match n {
        "before" => PseudoEl::Before,
        "after" => PseudoEl::After,
        "marker" => PseudoEl::Marker,
        "first-line" => PseudoEl::FirstLine,
        "first-letter" => PseudoEl::FirstLetter,
        "placeholder" | "-webkit-input-placeholder" => PseudoEl::Placeholder,
        "selection" => PseudoEl::Selection,
        "backdrop" => PseudoEl::Backdrop,
        "file-selector-button" | "details-content" | "cue" | "slotted" | "part" | "highlight" | "view-transition" | "spelling-error"
        | "grammar-error" | "target-text" | "scroll-marker" | "scroll-marker-group" | "picker" | "picker-icon" | "checkmark" | "column" => PseudoEl::Unknown,
        n if n.starts_with("-webkit-") => PseudoEl::Unknown,
        _ => return None,
    })
}
fn simple_pc(n: &str) -> Option<Pc> {
    Some(match n {
        "root" => Pc::Root,
        "empty" => Pc::Empty,
        "first-child" => Pc::FirstChild,
        "last-child" => Pc::LastChild,
        "only-child" => Pc::OnlyChild,
        "first-of-type" => Pc::FirstOfType,
        "last-of-type" => Pc::LastOfType,
        "only-of-type" => Pc::OnlyOfType,
        "link" | "any-link" | "-webkit-any-link" => Pc::Link,
        "visited" => Pc::Visited,
        "hover" => Pc::Hover,
        "active" => Pc::Active,
        "focus" => Pc::Focus,
        "focus-visible" | "-moz-focusring" => Pc::FocusVisible,
        "focus-within" => Pc::FocusWithin,
        "target" => Pc::Target,
        "checked" => Pc::Checked,
        "default" => Pc::Default,
        "disabled" => Pc::Disabled,
        "enabled" => Pc::Enabled,
        "required" => Pc::Required,
        "optional" => Pc::Optional,
        "read-only" => Pc::ReadOnly,
        "read-write" => Pc::ReadWrite,
        "placeholder-shown" => Pc::PlaceholderShown,
        "indeterminate" => Pc::Indeterminate,
        "defined" => Pc::Defined,
        "open" => Pc::Open,
        "fullscreen" | "-webkit-full-screen" => Pc::Over(Over::Full),
        "modal" => Pc::Over(Over::Modal),
        "popover-open" => Pc::Over(Over::Popover),
        "autofill" | "-webkit-autofill" | "valid" | "invalid" | "user-valid" | "user-invalid" | "in-range" | "out-of-range" | "target-within" | "playing" | "paused" | "picture-in-picture" | "past" | "future" | "current"
        | "local-link" | "blank" | "seeking" | "buffering" | "stalled" | "muted" | "volume-locked" | "host" => Pc::Never,
        _ => return None,
    })
}

fn func_pc(name: &str, a: &mut P, nest: &Nest, spec: &mut u32, has_nest: &mut bool) -> Option<Comp> {
    let max = |v: &[Selector]| v.iter().map(|s| s.spec).max().unwrap_or(0);
    if nest.is_some() && a.t.iter().any(|t| t.t == Tok::Delim('&')) {
        *has_nest = true;
    }
    // `&` inside an argument refers to the parent rule, but arguments are not implicitly nested.
    let inner = |a: &mut P, forgiving: bool| -> Option<Vec<Selector>> {
        let uses = a.t.iter().any(|t| t.t == Tok::Delim('&'));
        if !uses {
            return if forgiving { Some(parse_forgiving(a, &None)) } else { parse_list(a, &None) };
        }
        a.split_commas().into_iter().map(|mut q| parse_complex(&mut q, nest, true).map(|x| x.1)).collect()
    };
    Some(match name {
        "is" | "-webkit-any" | "-moz-any" | "matches" => {
            let l = inner(a, true)?;
            *spec += max(&l);
            Comp::Is(l.into())
        }
        "where" => Comp::Where(inner(a, true)?.into()),
        "not" => {
            let l = inner(a, false)?;
            if l.iter().any(|s| s.pseudo.is_some()) {
                return None;
            }
            *spec += max(&l);
            Comp::Not(l.into())
        }
        "has" => {
            let l: Vec<_> = a.split_commas().into_iter().map(|mut q| parse_complex(&mut q, &None, true)).collect::<Option<_>>()?;
            if l.iter().any(|s| s.1.pseudo.is_some()) {
                return None;
            }
            *spec += l.iter().map(|s| s.1.spec).max().unwrap_or(0);
            Comp::Has(l.into())
        }
        "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
            let (x, b) = parse_nth(a)?;
            let of_type = name.ends_with("of-type");
            let mut of = None;
            if !of_type && a.kw("of") {
                let l = parse_list(a, nest)?;
                *spec += max(&l);
                of = Some(l.into());
            } else if !a.done() {
                return None;
            }
            *spec += CLASS;
            Comp::Nth { a: x, b, last: name.contains("last"), of_type, of }
        }
        "lang" => {
            let mut v: Vec<Box<str>> = vec![];
            for mut q in a.split_commas() {
                match q.next()? {
                    Tok::Ident(s) | Tok::Str(s) => v.push((&**s).into()),
                    _ => return None,
                }
            }
            *spec += CLASS;
            Comp::Lang(v.into())
        }
        "dir" => {
            *spec += CLASS;
            Comp::Dir(a.ident()?.eq_ignore_ascii_case("rtl"))
        }
        "host" | "host-context" | "state" | "current" => {
            *spec += CLASS;
            Comp::Pc(Pc::Never)
        }
        _ => return None,
    })
}

/// `An+B`
pub fn parse_nth(p: &mut P) -> Option<(i32, i32)> {
    p.skip_ws();
    let text_start = p.i;
    // Work on the source text: the token boundaries of An+B are irregular.
    let mut end = p.i;
    while end < p.t.len() && !matches!(&p.t[end].t, Tok::Ident(s) if s.eq_ignore_ascii_case("of")) {
        end += 1;
    }
    let s: &str = if end > text_start { &p.src[p.t[text_start].start as usize..p.t[end - 1].end as usize] } else { return None };
    let low = s.trim().to_ascii_lowercase();
    let r = match &*low {
        "odd" => Some((2, 1)),
        "even" => Some((2, 0)),
        l => {
            if let Some(n) = l.find('n') {
                let a = match &l[..n] {
                    "" | "+" => 1,
                    "-" => -1,
                    x => {
                        if !x.trim_start_matches(['+', '-']).bytes().all(|c| c.is_ascii_digit()) {
                            return None;
                        }
                        x.parse().ok()?
                    }
                };
                let rest = l[n + 1..].trim();
                if rest.is_empty() {
                    Some((a, 0))
                } else {
                    let sign = rest.chars().next()?;
                    let num = rest[1..].trim();
                    if !matches!(sign, '+' | '-') || num.is_empty() || !num.bytes().all(|c| c.is_ascii_digit()) {
                        return None;
                    }
                    let b: i32 = num.parse().ok()?;
                    Some((a, if sign == '-' { -b } else { b }))
                }
            } else {
                let digits = l.strip_prefix(['+', '-']).unwrap_or(l);
                if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                Some((0, l.parse().ok()?))
            }
        }
    };
    p.i = end;
    r
}

fn parse_attr(p: &mut P) -> Option<Comp> {
    if p.peek() == Some(&Tok::Delim('*')) && matches!(p.t.get(p.i + 1).map(|t| &t.t), Some(Tok::Delim('|'))) {
        p.i += 2;
    } else {
        p.delim('|');
    }
    let name = p.ident()?;
    let (n, lower) = (Atom::new(name), Atom::new(&name.to_ascii_lowercase()));
    let mk = |op, value: &str, ci| Some(Comp::Attr { name: n, lower, op, value: value.into(), ci });
    let op = match p.next() {
        None => return mk(AttrOp::Exists, "", None),
        Some(Tok::Delim('=')) => AttrOp::Eq,
        Some(Tok::Delim(c)) => {
            let op = match c {
                '~' => AttrOp::Includes,
                '|' => AttrOp::Dash,
                '^' => AttrOp::Prefix,
                '$' => AttrOp::Suffix,
                '*' => AttrOp::Substr,
                _ => return None,
            };
            if p.raw_next() != Some(&Tok::Delim('=')) {
                return None;
            }
            op
        }
        _ => return None,
    };
    let v = match p.next()? {
        Tok::Ident(s) | Tok::Str(s) => s.to_string(),
        _ => return None,
    };
    let ci = if p.kw("i") {
        Some(true)
    } else if p.kw("s") {
        Some(false)
    } else {
        None
    };
    if !p.done() {
        return None;
    }
    mk(op, &v, ci)
}

/// Dynamic state used by user-action pseudo-classes.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Interaction {
    pub hover: Option<NodeId>,
    pub active: Option<NodeId>,
    pub focus: Option<NodeId>,
    pub target: Option<NodeId>,
}

pub struct MatchCtx<'a> {
    pub doc: &'a Document,
    pub state: Interaction,
    /// What `:scope` stands for; the root element when unset.
    pub scope: Option<NodeId>,
    /// (index, count) among element siblings, filled a parent at a time.
    nth: RefCell<FxMap<(NodeId, bool), (u32, u32)>>,
    /// What is found on an element and above it, for elements with children; and the last one asked.
    above: RefCell<FxMap<NodeId, Bloom>>,
    last: std::cell::Cell<(NodeId, Bloom)>,
    /// Notes what the answers depended on.
    pub track: Option<Tracker>,
}

/// A set of tags, ids and classes that may answer "in there" wrongly but never "not in there".
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Bloom([u64; 4]);
impl Bloom {
    fn add(&mut self, kind: u32, a: Atom) {
        use std::hash::BuildHasher;
        let h = crate::atom::BuildFx::default().hash_one((kind, a));
        self.0[(h >> 62) as usize] |= 1 << (h >> 56 & 63);
    }
    pub fn is_empty(&self) -> bool {
        self.0 == [0; 4]
    }
    pub fn has(&self, o: &Bloom) -> bool {
        (0..4).all(|i| o.0[i] & !self.0[i] == 0)
    }
    /// What the ancestors of anything that matches `s` must have.
    pub fn needed(s: &Selector) -> Bloom {
        let mut b = Bloom::default();
        for (comb, comps) in s.parts.iter().skip(1) {
            if !matches!(comb, Comb::Child | Comb::Descendant) {
                continue;
            }
            for c in comps {
                match c {
                    Comp::Tag(l, o) if l == o => b.add(0, *l),
                    Comp::Id(a) => b.add(1, *a),
                    Comp::Class(a) => b.add(2, *a),
                    _ => {}
                }
            }
        }
        b
    }
}

fn is_or_contains(doc: &Document, anc: NodeId, node: Option<NodeId>) -> bool {
    node.is_some_and(|n| n == anc || doc.ancestors(n).any(|a| a == anc))
}

impl<'a> MatchCtx<'a> {
    pub fn new(doc: &'a Document, state: Interaction) -> Self {
        MatchCtx { doc, state, scope: None, nth: Default::default(), above: Default::default(), last: std::cell::Cell::new((NodeId::NONE, Bloom::default())), track: None }
    }
    /// What is found on the ancestors of `n`.
    pub fn up(&self, n: NodeId) -> Bloom {
        self.parent_el(n).map_or_else(Bloom::default, |p| self.chain(p))
    }
    fn chain(&self, n: NodeId) -> Bloom {
        let (at, b) = self.last.get();
        if at == n {
            return b;
        }
        let known = self.above.borrow().get(&n).copied();
        let b = known.unwrap_or_else(|| {
            let mut path = vec![n];
            let mut b = Bloom::default();
            while let Some(p) = self.parent_el(*path.last().unwrap()) {
                if let Some(k) = self.above.borrow().get(&p) {
                    b = *k;
                    break;
                }
                path.push(p);
            }
            for x in path.into_iter().rev() {
                let e = self.doc.elem(x).unwrap();
                b.add(0, e.name);
                if !e.id.is_empty() {
                    b.add(1, e.id);
                }
                for c in e.classes.iter() {
                    b.add(2, *c);
                }
                self.above.borrow_mut().insert(x, b);
            }
            b
        });
        self.last.set((n, b));
        b
    }
    fn note(&self, f: impl Fn(&mut Track) -> &mut FxMap<NodeId, u16>, n: NodeId) {
        if let Some(t) = &self.track {
            t.note(f, n);
        }
    }
    fn role<T>(&self, role: u16, f: impl FnOnce() -> T) -> T {
        match &self.track {
            Some(t) => t.with(role, f),
            None => f(),
        }
    }
    fn prev_el(&self, n: NodeId) -> Option<NodeId> {
        self.note(|t| &mut t.order, self.doc.node(n).parent);
        let mut c = self.doc.node(n).prev;
        while let Some(x) = c.opt() {
            if self.doc.elem(x).is_some() {
                return Some(x);
            }
            c = self.doc.node(x).prev;
        }
        None
    }
    fn next_el(&self, n: NodeId) -> Option<NodeId> {
        self.note(|t| &mut t.order, self.doc.node(n).parent);
        let mut c = self.doc.node(n).next;
        while let Some(x) = c.opt() {
            if self.doc.elem(x).is_some() {
                return Some(x);
            }
            c = self.doc.node(x).next;
        }
        None
    }
    fn parent_el(&self, n: NodeId) -> Option<NodeId> {
        self.doc.node(n).parent.opt().filter(|&p| self.doc.elem(p).is_some())
    }

    /// 1-based index and sibling count; `of_type` counts same-type siblings only.
    fn index(&self, n: NodeId, of_type: bool) -> (u32, u32) {
        self.note(|t| &mut t.order, self.doc.node(n).parent);
        if let Some(&v) = self.nth.borrow().get(&(n, of_type)) {
            return v;
        }
        let parent = self.doc.node(n).parent;
        if parent.is_none() {
            return (1, 1);
        }
        let mut counts: FxMap<(Atom, Ns), u32> = FxMap::default();
        let mut v = vec![];
        for c in self.doc.children(parent) {
            if let Some(e) = self.doc.elem(c) {
                let k = if of_type { (e.name, e.ns) } else { (t::empty, Ns::Html) };
                let i = counts.entry(k).or_insert(0);
                *i += 1;
                v.push((c, k, *i));
            }
        }
        let mut m = self.nth.borrow_mut();
        for (c, k, i) in v {
            m.insert((c, of_type), (i, counts[&k]));
        }
        m[&(n, of_type)]
    }

    pub fn matches(&self, s: &Selector, n: NodeId) -> bool {
        self.compound(&s.parts[0].1, n) && self.rest(&s.parts, 1, n)
    }
    pub fn matches_any(&self, l: &[Selector], n: NodeId) -> bool {
        l.iter().any(|s| s.pseudo.is_none() && self.matches(s, n))
    }

    fn rest(&self, parts: &[(Comb, Vec<Comp>)], i: usize, n: NodeId) -> bool {
        let Some((comb, comps)) = parts.get(i) else { return true };
        match comb {
            Comb::Child => self.parent_el(n).is_some_and(|p| self.role(SUB, || self.compound(comps, p) && self.rest(parts, i + 1, p))),
            Comb::Next => self.prev_el(n).is_some_and(|p| self.role(SIB, || self.compound(comps, p) && self.rest(parts, i + 1, p))),
            Comb::Descendant => self.role(SUB, || {
                let mut c = self.parent_el(n);
                while let Some(p) = c {
                    if self.compound(comps, p) && self.rest(parts, i + 1, p) {
                        return true;
                    }
                    c = self.parent_el(p);
                }
                false
            }),
            Comb::Later => {
                let first = self.prev_el(n);
                self.role(SIB, || {
                let mut c = first;
                while let Some(p) = c {
                    if self.compound(comps, p) && self.rest(parts, i + 1, p) {
                        return true;
                    }
                    c = self.prev_el(p);
                }
                false
                })
            }
        }
    }

    fn compound(&self, comps: &[Comp], n: NodeId) -> bool {
        let Some(e) = self.doc.elem(n) else { return false };
        comps.iter().all(|c| self.comp(c, n, e))
    }

    fn comp(&self, c: &Comp, n: NodeId, e: &Element) -> bool {
        match c {
            Comp::Universal => true,
            Comp::Tag(l, o) => e.name == if e.ns == Ns::Html { *l } else { *o },
            Comp::Id(a) => e.id == *a,
            Comp::Class(a) => e.classes.contains(a),
            Comp::Attr { name, lower, op, value, ci } => {
                let key = if e.ns == Ns::Html { *lower } else { *name };
                let Some(v) = e.attr(key) else { return false };
                let ci = ci.unwrap_or_else(|| e.ns == Ns::Html && html_ci_attr(key));
                attr_match(*op, v, value, ci)
            }
            Comp::Is(l) | Comp::Where(l) => self.matches_any(l, n),
            Comp::Not(l) => !self.matches_any(l, n),
            Comp::Has(l) => {
                self.note(|t| &mut t.has, n);
                self.role(0, || l.iter().any(|(comb, s)| self.has(*comb, s, n)))
            }
            Comp::Nth { a, b, last, of_type, of } => {
                let i = if let Some(of) = of {
                    self.note(|t| &mut t.order, self.doc.node(n).parent);
                    let i = self.role(ALL, || {
                    if !self.matches_any(of, n) {
                        return None;
                    }
                    let mut i = 1;
                    let mut c = if *last { self.next_el(n) } else { self.prev_el(n) };
                    while let Some(x) = c {
                        i += self.matches_any(of, x) as i32;
                        c = if *last { self.next_el(x) } else { self.prev_el(x) };
                    }
                    Some(i)
                    });
                    let Some(i) = i else { return false };
                    i
                } else {
                    let (i, cnt) = self.index(n, *of_type);
                    (if *last { cnt + 1 - i } else { i }) as i32
                };
                let d = i - b;
                if *a == 0 {
                    d == 0
                } else {
                    d % a == 0 && d / a >= 0
                }
            }
            Comp::Lang(langs) => {
                let l = std::iter::once(n)
                    .chain(self.doc.ancestors(n))
                    .find_map(|a| self.doc.elem(a).and_then(|e| e.attr(t::lang).or(e.attr(Atom::new("xml:lang")))));
                l.is_some_and(|l| !l.is_empty() && langs.iter().any(|w| lang_match(w, l)))
            }
            Comp::Dir(rtl) => {
                let d = std::iter::once(n).chain(self.doc.ancestors(n)).find_map(|a| self.doc.attr(a, t::dir));
                d.is_some_and(|d| d.eq_ignore_ascii_case("rtl")) == *rtl
            }
            Comp::Pc(pc) => self.pc(*pc, n, e),
        }
    }

    fn has(&self, comb: Comb, s: &Selector, scope: NodeId) -> bool {
        // Candidate subjects, then check that the leftmost compound hangs off `scope`.
        let depth_rest = |x: NodeId| self.compound(&s.parts[0].1, x) && self.rest_rel(&s.parts, 1, x, comb, scope);
        match comb {
            Comb::Descendant | Comb::Child => self.doc.descendants(scope).any(depth_rest),
            Comb::Next | Comb::Later => {
                let mut c = self.next_el(scope);
                while let Some(x) = c {
                    if depth_rest(x) || (s.parts.len() > 1 && self.doc.descendants(x).any(depth_rest)) {
                        return true;
                    }
                    c = self.next_el(x);
                }
                false
            }
        }
    }
    fn rest_rel(&self, parts: &[(Comb, Vec<Comp>)], i: usize, n: NodeId, lead: Comb, scope: NodeId) -> bool {
        if i == parts.len() {
            return match lead {
                Comb::Child => self.parent_el(n) == Some(scope),
                Comb::Descendant => self.doc.ancestors(n).any(|a| a == scope),
                Comb::Next => self.prev_el(n) == Some(scope),
                Comb::Later => {
                    let mut c = self.prev_el(n);
                    while let Some(x) = c {
                        if x == scope {
                            return true;
                        }
                        c = self.prev_el(x);
                    }
                    false
                }
            };
        }
        let (comb, comps) = &parts[i];
        let step = |x: NodeId| match comb {
            Comb::Child | Comb::Descendant => self.parent_el(x),
            _ => self.prev_el(x),
        };
        let mut c = step(n);
        while let Some(x) = c {
            if self.compound(comps, x) && self.rest_rel(parts, i + 1, x, lead, scope) {
                return true;
            }
            if matches!(comb, Comb::Child | Comb::Next) {
                return false;
            }
            c = step(x);
        }
        false
    }

    fn pc(&self, pc: Pc, n: NodeId, e: &Element) -> bool {
        let has = |a| e.attr(a).is_some();
        let form_ctl = || {
            e.ns == Ns::Html
                && matches!(e.name, t::input | t::button | t::select | t::textarea | t::option | t::optgroup | t::fieldset)
        };
        let is_text_input = || {
            e.is(t::textarea)
                || (e.is(t::input)
                    && !matches!(
                        e.attr(t::type_).unwrap_or("text").to_ascii_lowercase().as_str(),
                        "checkbox" | "radio" | "submit" | "button" | "reset" | "image" | "file" | "hidden" | "range" | "color"
                    ))
        };
        match pc {
            Pc::Hover | Pc::Active => self.note(|t| &mut t.pointer, n),
            Pc::FocusVisible if !is_text_input() => {}
            Pc::Focus | Pc::FocusVisible | Pc::FocusWithin => self.note(|t| &mut t.focus, n),
            Pc::Empty => self.note(|t| &mut t.empty, n),
            _ => {}
        }
        match pc {
            Pc::Root => self.parent_el(n).is_none(),
            Pc::Scope => self.scope.map_or_else(|| self.parent_el(n).is_none(), |s| s == n),
            Pc::Empty => self.doc.children(n).all(|c| match &self.doc.node(c).data {
                NodeData::Text(s) => s.is_empty(),
                NodeData::Element(_) => false,
                _ => true,
            }),
            Pc::FirstChild => self.prev_el(n).is_none(),
            Pc::LastChild => self.next_el(n).is_none(),
            Pc::OnlyChild => self.prev_el(n).is_none() && self.next_el(n).is_none(),
            Pc::FirstOfType => self.index(n, true).0 == 1,
            Pc::LastOfType => {
                let (i, c) = self.index(n, true);
                i == c
            }
            Pc::OnlyOfType => self.index(n, true).1 == 1,
            Pc::Link => matches!(e.name, t::a | t::area) && (has(t::href) || has(t::xlink_href)),
            Pc::Visited | Pc::Never => false,
            Pc::Hover => is_or_contains(self.doc, n, self.state.hover),
            Pc::Active => is_or_contains(self.doc, n, self.state.active),
            Pc::Focus => self.state.focus == Some(n),
            Pc::FocusVisible => self.state.focus == Some(n) && is_text_input(),
            Pc::FocusWithin => is_or_contains(self.doc, n, self.state.focus),
            Pc::Target => self.state.target == Some(n),
            Pc::Checked => (e.is(t::input) && e.attr(t::type_).is_some_and(|v| v.eq_ignore_ascii_case("checkbox") || v.eq_ignore_ascii_case("radio")) && self.doc.is_checked(n)) || (e.is(t::option) && has(t::selected)),
            Pc::Default => has(t::checked) || has(t::selected),
            Pc::Disabled => form_ctl() && self.disabled(n, e),
            Pc::Enabled => form_ctl() && !self.disabled(n, e),
            Pc::Required => matches!(e.name, t::input | t::select | t::textarea) && has(t::required),
            Pc::Optional => matches!(e.name, t::input | t::select | t::textarea) && !has(t::required),
            Pc::ReadWrite | Pc::ReadOnly => {
                let rw = (is_text_input() && !has(t::readonly) && !has(t::disabled))
                    || e.attr(t::contenteditable).is_some_and(|v| !v.eq_ignore_ascii_case("false"));
                rw == (pc == Pc::ReadWrite)
            }
            Pc::PlaceholderShown => is_text_input() && has(t::placeholder) && e.attr(t::value).unwrap_or("").is_empty(),
            Pc::Indeterminate => e.is(t::progress) && !has(t::value),
            Pc::Defined => !(e.ns == Ns::Html && e.name.as_str().contains('-')),
            Pc::Over(k) => self.doc.is_over(n, k),
            Pc::Open => matches!(e.name, t::details | t::dialog) && has(t::open),
        }
    }
    fn disabled(&self, n: NodeId, e: &Element) -> bool {
        if e.attr(t::disabled).is_some() {
            return true;
        }
        if e.is(t::option) {
            return self.doc.elem(self.doc.node(n).parent).is_some_and(|p| p.is(t::optgroup) && p.attr(t::disabled).is_some());
        }
        let mut child = n;
        for a in self.doc.ancestors(n) {
            if self.doc.is_html(a, t::fieldset) && self.doc.attr(a, t::disabled).is_some() {
                self.role(SUB, || self.note(|t| &mut t.order, a));
                let first_legend = self.doc.children(a).find(|&c| self.doc.is_html(c, t::legend));
                if first_legend != Some(child) {
                    return true;
                }
            }
            child = a;
        }
        false
    }
}

fn lang_match(want: &str, have: &str) -> bool {
    let (w, h) = (want.to_ascii_lowercase(), have.to_ascii_lowercase());
    if let Some(rest) = w.strip_prefix("*-") {
        return h.split('-').skip(1).any(|p| p == rest);
    }
    w == "*" || h == w || (h.starts_with(&w) && h.as_bytes().get(w.len()) == Some(&b'-'))
}

fn attr_match(op: AttrOp, v: &str, want: &str, ci: bool) -> bool {
    if ci && !matches!(op, AttrOp::Exists) {
        return attr_match(op, &v.to_ascii_lowercase(), &want.to_ascii_lowercase(), false);
    }
    match op {
        AttrOp::Exists => true,
        AttrOp::Eq => v == want,
        AttrOp::Includes => !want.is_empty() && v.split_ascii_whitespace().any(|w| w == want),
        AttrOp::Dash => v == want || (v.starts_with(want) && v.as_bytes().get(want.len()) == Some(&b'-')),
        AttrOp::Prefix => !want.is_empty() && v.starts_with(want),
        AttrOp::Suffix => !want.is_empty() && v.ends_with(want),
        AttrOp::Substr => !want.is_empty() && v.contains(want),
    }
}

/// Attributes whose values HTML compares case-insensitively in selectors.
fn html_ci_attr(a: Atom) -> bool {
    matches!(
        a,
        t::align | t::alink | t::bgcolor | t::charset | t::checked | t::clear | t::color | t::compact | t::defer | t::dir | t::disabled
            | t::face | t::frame | t::http_equiv | t::lang | t::link | t::media | t::method | t::multiple | t::noshade | t::nowrap
            | t::readonly | t::rel | t::rules | t::selected | t::target | t::text | t::type_ | t::valign | t::vlink
    )
}
