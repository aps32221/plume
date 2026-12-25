//! What a change to the document can do to styles, and the styles kept from one layout to the next.
use super::RuleRef;
use crate::atom::{t, Atom, FxMap, FxSet};
use crate::css::props::*;
use crate::css::sheet::DeclBlock;
use crate::css::selector::*;
use crate::dom::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Whose style may change: the element itself, what is inside it, its following siblings with what is
/// inside them, everything inside its parent.
pub const SELF: u16 = 1;
pub const SUB: u16 = 2;
pub const SIB: u16 = 4;
pub const ALL: u16 = 8;
/// Something a `:has()` argument mentions changed at or below the element.
pub const HAS: u16 = 16;
/// Boxes must be built again even when no style changes.
pub const BUILD: u16 = 32;
/// Child elements, or text, were added or removed.
pub const KIDS: u16 = 64;
pub const TEXT: u16 = 128;

/// Changes to a document since it was last styled.
pub struct Damage {
    pub all: bool,
    /// A style sheet may have come, gone or changed.
    pub sheets: bool,
    pub list: Vec<(NodeId, u16)>,
}
impl Default for Damage {
    fn default() -> Self {
        Damage { all: true, sheets: true, list: vec![] }
    }
}
impl Damage {
    pub fn none() -> Self {
        Damage { all: false, sheets: false, list: vec![] }
    }
    pub fn add(&mut self, n: NodeId, bits: u16) {
        if bits == 0 || self.all {
            return;
        }
        match self.list.last_mut() {
            Some(l) if l.0 == n => l.1 |= bits,
            _ => self.list.push((n, bits)),
        }
        if self.list.len() > 5000 {
            self.all = true;
            self.list = vec![];
        }
    }
}

/// How far a class, an id or an attribute reaches in the active style sheets.
#[derive(Default)]
pub struct Reach {
    class: FxMap<Atom, u16>,
    id: FxMap<Atom, u16>,
    attr: FxMap<Atom, u16>,
    /// Mentioned within `:has()`: 0 tags, 1 ids, 2 classes, 3 attributes.
    has: FxSet<(u8, Atom)>,
    /// Some `:has()` depends on elements it does not name; on siblings; on the pointer or focus.
    has_any: bool,
    has_sib: bool,
    has_state: bool,
    /// Some `:has()` may look at elements above the one it is asked of, as in `:has(:is(.a .b))`.
    has_up: bool,
    /// Attributes shown through `content: attr()`; any of them may be.
    shown: FxSet<Atom>,
    show_any: bool,
}

fn via(c: Comb) -> u16 {
    match c {
        Comb::Descendant | Comb::Child => SUB,
        Comb::Next | Comb::Later => SIB,
    }
}

impl Reach {
    pub(super) fn of(rules: &[RuleRef]) -> Reach {
        let mut r = Reach::default();
        for x in rules {
            r.selector(x.sel(), SELF, false);
        }
        let mut seen: FxSet<*const DeclBlock> = Default::default();
        for x in rules.iter().filter(|x| seen.insert(Rc::as_ptr(&x.decls))) {
            for d in x.decls.normal.iter().chain(x.decls.important.iter()) {
                match d {
                    Decl::ContentP(Content::Items(v)) => r.shown.extend(v.iter().filter_map(|i| if let ContentItem::Attr(n, _) = i { Some(*n) } else { None })),
                    Decl::Var(v) => r.show_any |= v.raw.contains("attr("),
                    Decl::Custom(_, Ok(v)) => r.show_any |= v.contains("attr("),
                    _ => {}
                }
            }
        }
        r
    }
    fn selector(&mut self, s: &Selector, role: u16, has: bool) {
        for (i, (comb, comps)) in s.parts.iter().enumerate() {
            let role = if i == 0 { role } else { via(*comb) };
            self.has_sib |= has && i > 0 && via(*comb) == SIB;
            for c in comps {
                self.comp(c, role, has);
            }
        }
    }
    fn attr(&mut self, l: &[Atom], role: u16, has: bool) {
        for a in l {
            if has {
                self.has.insert((3, *a));
            } else {
                *self.attr.entry(*a).or_default() |= role;
            }
        }
    }
    fn comp(&mut self, c: &Comp, role: u16, has: bool) {
        match c {
            Comp::Universal => self.has_any |= has,
            Comp::Tag(l, o) if has => {
                self.has.insert((0, *l));
                self.has.insert((0, *o));
            }
            Comp::Tag(..) => {}
            Comp::Id(a) if has => drop(self.has.insert((1, *a))),
            Comp::Class(a) if has => drop(self.has.insert((2, *a))),
            Comp::Id(a) => *self.id.entry(*a).or_default() |= role,
            Comp::Class(a) => *self.class.entry(*a).or_default() |= role,
            Comp::Attr { name, lower, .. } => self.attr(&[*name, *lower], role, has),
            Comp::Is(l) | Comp::Where(l) => {
                self.has_up |= has && l.iter().any(|s| s.parts.len() > 1);
                l.iter().for_each(|s| self.selector(s, role, has));
            }
            Comp::Not(l) => {
                self.has_any |= has;
                self.has_up |= has && l.iter().any(|s| s.parts.len() > 1);
                l.iter().for_each(|s| self.selector(s, role, has));
            }
            Comp::Has(l) => {
                for (comb, s) in l.iter() {
                    self.has_sib |= via(*comb) == SIB;
                    self.selector(s, SELF, true);
                }
            }
            Comp::Nth { of, .. } => {
                self.has_any |= has;
                if let Some(l) = of {
                    self.has_up |= has;
                    l.iter().for_each(|s| self.selector(s, ALL, has));
                }
            }
            Comp::Lang(_) => self.attr(&[t::lang, Atom::new("xml:lang")], role | SUB, has),
            Comp::Dir(_) => self.attr(&[t::dir], role | SUB, has),
            Comp::Pc(p) => match p {
                Pc::Link => self.attr(&[t::href, t::xlink_href], role, has),
                Pc::Checked => self.attr(&[t::type_, t::checked, t::selected], role, has),
                Pc::Default => self.attr(&[t::checked, t::selected], role, has),
                Pc::Disabled | Pc::Enabled => self.attr(&[t::disabled], role | SUB, has),
                Pc::Required | Pc::Optional => self.attr(&[t::required], role, has),
                Pc::ReadOnly | Pc::ReadWrite => self.attr(&[t::readonly, t::disabled, t::contenteditable, t::type_], role, has),
                Pc::PlaceholderShown => self.attr(&[t::placeholder, t::type_, t::value], role, has),
                Pc::Indeterminate => self.attr(&[t::value], role, has),
                Pc::Open => self.attr(&[t::open], role, has),
                Pc::Hover | Pc::Active | Pc::FocusWithin => self.has_state |= has,
                Pc::Focus | Pc::FocusVisible => {
                    self.has_state |= has;
                    self.attr(&[t::type_], role, has);
                }
                Pc::Visited | Pc::Never | Pc::Defined => {}
                Pc::Scope | Pc::Root | Pc::Empty | Pc::FirstChild | Pc::LastChild | Pc::OnlyChild | Pc::FirstOfType | Pc::LastOfType | Pc::OnlyOfType | Pc::Target | Pc::Over(_) => self.has_any |= has,
            },
        }
    }
    /// What setting an attribute does; `new` is `None` when it is removed.
    pub fn attr_bits(&self, e: &Element, name: Atom, new: Option<&str>) -> u16 {
        let mut b = self.attr.get(&name).copied().unwrap_or(0);
        let mut has = self.has.contains(&(3, name));
        if name == t::class {
            let new: Vec<Atom> = new.unwrap_or("").split_ascii_whitespace().map(Atom::new).collect();
            for c in e.classes.iter().filter(|c| !new.contains(c)).chain(new.iter().filter(|c| !e.classes.contains(c))) {
                b |= self.class.get(c).copied().unwrap_or(0);
                has |= self.has.contains(&(2, *c));
            }
        } else if name == t::id {
            for c in [e.id, new.map_or(t::empty, Atom::new)] {
                b |= self.id.get(&c).copied().unwrap_or(0);
                has |= self.has.contains(&(1, c));
            }
            b |= BUILD;
        } else {
            let s = name.as_str();
            let inert = (s.starts_with("aria-") || s.starts_with("data-") || s.starts_with("on") || s.starts_with("js") || matches!(s, "role" | "title" | "tabindex")) && !self.show_any && !self.shown.contains(&name);
            if !inert {
                b |= SELF | BUILD;
                // Cells look at their table's attributes, links at the body's.
                if e.ns == Ns::Html && matches!(e.name, t::table | t::tr | t::tbody | t::thead | t::tfoot | t::colgroup | t::body | t::fieldset | t::optgroup | t::select | t::details) {
                    b |= SUB;
                }
            }
        }
        if has {
            b |= HAS;
        }
        if b != 0 {
            b |= BUILD;
        }
        b
    }
    /// Whether adding or removing `n` and what is in it can matter to a `:has()`.
    pub fn has_in(&self, doc: &Document, n: NodeId) -> bool {
        // Between two elements, any other one matters to `+`.
        if self.has_any || self.has_sib {
            return true;
        }
        if self.has.is_empty() {
            return false;
        }
        std::iter::once(n).chain(doc.descendants(n)).filter_map(|x| doc.elem(x)).any(|e| {
            let h = |k, a| self.has.contains(&(k, a));
            h(0, e.name) || h(1, e.id) || e.classes.iter().any(|c| h(2, *c)) || e.attrs.iter().any(|a| h(3, a.name))
        })
    }
}

/// Which elements were asked, while matching, about things that can change without their attributes
/// changing, and whose style depended on the answer.
#[derive(Default)]
pub struct Track {
    /// By parent: the order of its child elements.
    pub order: FxMap<NodeId, u16>,
    pub empty: FxMap<NodeId, u16>,
    pub has: FxMap<NodeId, u16>,
    pub pointer: FxMap<NodeId, u16>,
    pub focus: FxMap<NodeId, u16>,
}
pub struct Tracker {
    pub t: RefCell<Track>,
    /// Whose style the current question is about, seen from the element asked.
    pub role: Cell<u16>,
}
impl Tracker {
    pub fn new(t: Track) -> Tracker {
        Tracker { t: RefCell::new(t), role: Cell::new(SELF) }
    }
    pub fn note(&self, f: impl Fn(&mut Track) -> &mut FxMap<NodeId, u16>, n: NodeId) {
        let r = self.role.get();
        // Nothing is noted inside `:has()`.
        if r != 0 {
            *f(&mut self.t.borrow_mut()).entry(n).or_default() |= r;
        }
    }
    pub fn with<T>(&self, role: u16, f: impl FnOnce() -> T) -> T {
        let old = self.role.replace(if self.role.get() == 0 { 0 } else { role });
        let r = f();
        self.role.set(old);
        r
    }
}

pub struct Entry {
    /// Rules that match, in cascade order.
    pub matched: Box<[u32]>,
    pub hints: Option<Rc<DeclBlock>>,
    pub inline: Option<Rc<DeclBlock>>,
    pub nosy: bool,
    /// The part of the parent the style was made from; `parent` keeps the addresses in it alive.
    pub from: [usize; 5],
    pub parent: Rc<Style>,
    /// `None` when no rule matches a pseudo-element.
    pub style: Option<Rc<Style>>,
    pub seen: u32,
}

/// Styles of the last layout.
#[derive(Default)]
pub struct Memo {
    pub on: bool,
    pub map: FxMap<NodeId, Entry>,
    pub pseudo: FxMap<NodeId, Vec<(PseudoEl, Entry)>>,
    pub track: Track,
    pub now: u32,
    pub root: (f32, f32),
    /// The elements under the pointer, being pressed, and with the focus, each from the inside out.
    lit: [Vec<NodeId>; 3],
}
impl Memo {
    pub fn clear(&mut self) {
        self.map.clear();
        self.pseudo.clear();
        self.track = Track::default();
    }
    /// Forget what the last layout did not use.
    pub fn sweep(&mut self) {
        let now = self.now;
        self.map.retain(|_, e| e.seen == now);
        let map = &self.map;
        self.pseudo.retain(|n, _| map.contains_key(n));
        for t in [&mut self.track.order, &mut self.track.empty, &mut self.track.has, &mut self.track.pointer, &mut self.track.focus] {
            if t.len() > 2 * map.len() + 100 {
                t.retain(|n, _| map.contains_key(n));
            }
        }
    }
    fn drop(&mut self, n: NodeId) -> bool {
        self.pseudo.remove(&n);
        self.map.remove(&n).is_some()
    }
    fn drop_all(&mut self, doc: &Document, n: NodeId) -> bool {
        let mut hit = false;
        for d in doc.descendants(n) {
            hit |= self.drop(d);
        }
        hit
    }
    /// Forget the styles that `bits` at `n` reaches. Returns whether there were any.
    fn reach(&mut self, doc: &Document, n: NodeId, bits: u16) -> bool {
        let p = doc.node(n).parent;
        if bits & ALL != 0 {
            let up = if p.is_some() { p } else { n };
            return self.drop(n) | self.drop_all(doc, up);
        }
        let mut hit = false;
        if bits & (SELF | SUB) != 0 {
            hit |= self.drop(n);
        }
        if bits & SUB != 0 {
            hit |= self.drop_all(doc, n);
        }
        if bits & SIB != 0 {
            let mut c = doc.node(n).next;
            while let Some(x) = c.opt() {
                hit |= self.drop(x) | self.drop_all(doc, x);
                c = doc.node(x).next;
            }
        }
        hit
    }
    /// Take in changes to the document. Returns whether it has to be laid out again.
    pub fn apply(&mut self, doc: &Document, reach: &Reach, list: &[(NodeId, u16)]) -> bool {
        if !self.on {
            return list.iter().any(|d| d.1 != 0);
        }
        let mut need = false;
        for &(n, bits) in list {
            if !doc.live(n) {
                continue;
            }
            need |= self.reach(doc, n, bits);
            if bits & KIDS != 0 {
                if let Some(&r) = self.track.order.get(&n) {
                    for c in doc.children(n) {
                        need |= if r == SELF { self.drop(c) } else { self.drop(c) | self.drop_all(doc, c) };
                    }
                }
            }
            if bits & (KIDS | TEXT) != 0 {
                if let Some(&r) = self.track.empty.get(&n) {
                    need |= self.reach(doc, n, r);
                }
            }
            if bits & HAS != 0 && reach.has_up {
                let l: Vec<(NodeId, u16)> = self.track.has.iter().map(|(n, r)| (*n, *r)).collect();
                for (s, r) in l {
                    need |= doc.live(s) && self.reach(doc, s, r);
                }
            } else if bits & HAS != 0 && !self.track.has.is_empty() {
                if bits & KIDS != 0 && reach.has_sib {
                    let l: Vec<(NodeId, u16)> = doc.children(n).filter_map(|s| self.track.has.get(&s).map(|r| (s, *r))).collect();
                    for (s, r) in l {
                        need |= self.reach(doc, s, r);
                    }
                }
                let up: Vec<NodeId> = std::iter::once(n).chain(doc.ancestors(n)).collect();
                for a in up {
                    if let Some(&r) = self.track.has.get(&a) {
                        need |= self.reach(doc, a, r);
                    }
                    if reach.has_sib {
                        let l: Vec<(NodeId, u16)> = doc.children(doc.node(a).parent).filter_map(|s| self.track.has.get(&s).map(|r| (s, *r))).collect();
                        for (s, r) in l {
                            need |= self.reach(doc, s, r);
                        }
                    }
                }
            }
            need = need || bits & (BUILD | KIDS | TEXT) != 0 && !self.hidden(doc, n);
        }
        need
    }
    /// Inside something that is not displayed. SVG is excepted: hidden pieces of it may be used elsewhere.
    fn hidden(&self, doc: &Document, n: NodeId) -> bool {
        for a in std::iter::once(n).chain(doc.ancestors(n)) {
            if doc.elem(a).is_some_and(|e| e.ns == Ns::Svg) {
                return false;
            }
            if let Some(e) = self.map.get(&a) {
                return e.style.as_ref().is_some_and(|s| s.bx.display == Display::None) && !doc.descendants(a).any(|d| doc.elem(d).is_some_and(|e| e.ns == Ns::Svg));
            }
        }
        false
    }
    /// Compare the pointer and the focus with what the styles were made for. Returns whether one can depend on it.
    pub fn moved(&mut self, doc: &Document, reach: &Reach, now: &Interaction) -> bool {
        let chain = |n: Option<NodeId>| -> Vec<NodeId> { n.into_iter().flat_map(|n| std::iter::once(n).chain(doc.ancestors(n))).collect() };
        let new = [chain(now.hover), chain(now.active), chain(now.focus)];
        if new == self.lit {
            return false;
        }
        let mut diffs: [FxSet<NodeId>; 2] = Default::default();
        for (i, (a, b)) in self.lit.iter().zip(&new).enumerate() {
            let diff = &mut diffs[i / 2];
            diff.extend(a.iter().filter(|x| !b.contains(x)).chain(b.iter().filter(|x| !a.contains(x))));
            // `:focus` is about the innermost element only.
            if a.first() != b.first() {
                diff.extend(a.first().into_iter().chain(b.first()));
            }
        }
        self.lit = new;
        let mut l: Vec<(NodeId, u16)> = vec![];
        for (d, t) in diffs.iter().zip([&self.track.pointer, &self.track.focus]) {
            l.extend(d.iter().filter_map(|n| t.get(n).map(|r| (*n, *r))));
        }
        if reach.has_state {
            l.extend(self.track.has.iter().map(|(n, r)| (*n, *r)));
        }
        let mut hit = false;
        for (n, r) in l {
            hit |= self.reach(doc, n, r);
        }
        hit
    }
}
