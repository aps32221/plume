//! Arena DOM. A node is 48 bytes: five `u32` links plus a 24-byte payload.

use crate::atom::{t, Atom};
use crate::style::damage::*;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct NodeId(pub u32);
impl NodeId {
    pub const NONE: NodeId = NodeId(u32::MAX);
    pub const DOC: NodeId = NodeId(0);
    #[inline]
    pub fn is_none(self) -> bool {
        self.0 == u32::MAX
    }
    #[inline]
    pub fn is_some(self) -> bool {
        self.0 != u32::MAX
    }
    #[inline]
    pub fn opt(self) -> Option<NodeId> {
        if self.is_some() {
            Some(self)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
pub enum Ns {
    Html,
    Svg,
    MathMl,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum AttrNs {
    None,
    XLink,
    Xml,
    Xmlns,
}

#[derive(Clone, Debug)]
pub struct Attr {
    pub name: Atom,
    pub ns: AttrNs,
    pub value: Box<str>,
}

#[derive(Debug)]
pub struct Element {
    pub name: Atom,
    pub ns: Ns,
    pub attrs: Vec<Attr>,
    /// Cached `id` and `class` for selector matching.
    pub id: Atom,
    pub classes: Box<[Atom]>,
    /// For `<template>`: the content fragment.
    pub template: NodeId,
}
impl Element {
    #[inline]
    pub fn attr(&self, name: Atom) -> Option<&str> {
        self.attrs.iter().find(|a| a.name == name).map(|a| &*a.value)
    }
    pub fn is(&self, name: Atom) -> bool {
        self.ns == Ns::Html && self.name == name
    }
}

#[derive(Debug)]
pub struct Doctype {
    pub name: String,
    pub public: Option<String>,
    pub system: Option<String>,
}

#[derive(Debug)]
pub enum NodeData {
    Document,
    Fragment,
    Doctype(Box<Doctype>),
    Text(String),
    Comment(Box<str>),
    Pi(Box<(String, String)>),
    Element(Box<Element>),
}

#[derive(Debug)]
pub struct Node {
    pub parent: NodeId,
    pub prev: NodeId,
    pub next: NodeId,
    pub first: NodeId,
    pub last: NodeId,
    pub data: NodeData,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Quirks {
    #[default]
    No,
    Limited,
    Yes,
}

pub struct Document {
    pub nodes: Vec<Node>,
    /// Released slots.
    free: Vec<NodeId>,
    pub quirks: Quirks,
    /// Scripts run on this document, so `<noscript>` is not shown.
    pub scripting: bool,
    /// Checkedness changed by the user or by script.
    pub checked: crate::atom::FxMap<NodeId, bool>,
    /// Bumped by every mutation, so callers can tell when to restyle.
    pub version: u32,
    /// Holds, or has held, an `<iframe>`.
    pub framed: bool,
    /// Likewise for `<video>` and `<audio>`.
    pub playing: bool,
    /// The top layer: elements shown above everything else, last on top.
    pub over: Vec<(NodeId, Over)>,
    /// What changed since the document was last styled, judged by what the style sheets look at.
    pub damage: Damage,
    pub reach: Option<Rc<Reach>>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Over {
    Modal,
    Popover,
    Full,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    pub fn new() -> Self {
        let mut d = Document { nodes: Vec::new(), free: Vec::new(), quirks: Quirks::No, scripting: false, checked: Default::default(), version: 0, framed: false, playing: false, over: vec![], damage: Damage::default(), reach: None };
        d.create(NodeData::Document);
        d
    }
    #[inline]
    /// Make sure that ids below `n` name something, for script that still holds nodes of a replaced document.
    pub fn pad(&mut self, n: usize) {
        while self.nodes.len() < n {
            let e = NodeId::NONE;
            self.nodes.push(Node { parent: e, prev: e, next: e, first: e, last: e, data: NodeData::Fragment });
        }
    }
    pub fn create(&mut self, data: NodeData) -> NodeId {
        let n = NodeId::NONE;
        let node = Node { parent: n, prev: n, next: n, first: n, last: n, data };
        if let Some(id) = self.free.pop() {
            self.nodes[id.0 as usize] = node;
            return id;
        }
        self.nodes.push(node);
        NodeId(self.nodes.len() as u32 - 1)
    }
    /// The top of the tree `id` is in. Template contents count as part of their template.
    pub fn top(&self, id: NodeId) -> NodeId {
        self.ancestors(id).last().unwrap_or(id)
    }
    /// Release a detached tree. Nothing may refer to its nodes afterwards.
    pub fn free_tree(&mut self, id: NodeId) -> Vec<NodeId> {
        let mut v = vec![id];
        let mut i = 0;
        while i < v.len() {
            let n = v[i];
            v.extend(self.children(n));
            if let Some(t) = self.elem(n).and_then(|e| e.template.opt()) {
                v.push(t);
            }
            i += 1;
        }
        for n in &v {
            let x = NodeId::NONE;
            *self.node_mut(*n) = Node { parent: x, prev: x, next: x, first: x, last: x, data: NodeData::Fragment };
        }
        self.free.extend(&v);
        self.over.retain(|o| !v.contains(&o.0));
        v
    }
    /// Move the children of `root` in another document into a new fragment here.
    pub fn adopt(&mut self, mut from: Document, root: NodeId) -> NodeId {
        let frag = self.create(NodeData::Fragment);
        let mut todo = vec![(root, frag)];
        while let Some((src, dst)) = todo.pop() {
            let kids: Vec<NodeId> = from.children(src).collect();
            for k in kids {
                let mut data = std::mem::replace(&mut from.node_mut(k).data, NodeData::Fragment);
                if let NodeData::Element(e) = &mut data {
                    if let Some(t) = e.template.opt() {
                        e.template = self.create(NodeData::Fragment);
                        todo.push((t, e.template));
                    }
                }
                let n = self.create(data);
                self.append(dst, n);
                todo.push((k, n));
            }
        }
        frag
    }
    pub fn clone_node(&mut self, id: NodeId, deep: bool) -> NodeId {
        let copy = |d: &mut Document, n: NodeId| -> (NodeId, Option<(NodeId, NodeId)>) {
            let data = match &d.node(n).data {
                NodeData::Text(s) => NodeData::Text(s.clone()),
                NodeData::Comment(s) => NodeData::Comment(s.clone()),
                NodeData::Pi(p) => NodeData::Pi(p.clone()),
                NodeData::Doctype(t) => NodeData::Doctype(Box::new(Doctype { name: t.name.clone(), public: t.public.clone(), system: t.system.clone() })),
                NodeData::Element(e) => {
                    let (name, ns, attrs, t) = (e.name, e.ns, e.attrs.clone(), e.template);
                    let c = d.create_element(name, ns, attrs);
                    let ct = d.elem(c).unwrap().template;
                    return (c, t.opt().zip(ct.opt()));
                }
                _ => NodeData::Fragment,
            };
            (d.create(data), None)
        };
        let (top, t) = copy(self, id);
        let mut todo = vec![];
        if deep {
            todo.push((id, top));
            todo.extend(t);
        }
        while let Some((src, dst)) = todo.pop() {
            let kids: Vec<NodeId> = self.children(src).collect();
            for k in kids {
                let (n, t) = copy(self, k);
                self.append(dst, n);
                todo.push((k, n));
                todo.extend(t);
            }
        }
        top
    }
    /// Put an element into the top layer.
    pub fn raise(&mut self, n: NodeId, k: Over) {
        self.over.retain(|o| *o != (n, k));
        self.over.push((n, k));
        self.hurt(n, ALL | BUILD | HAS);
    }
    pub fn lower(&mut self, n: NodeId, k: Over) {
        if let Some(i) = self.over.iter().position(|o| *o == (n, k)) {
            self.over.remove(i);
            self.hurt(n, ALL | BUILD | HAS);
        }
    }
    /// Whether a node is in the document.
    pub fn live(&self, mut n: NodeId) -> bool {
        while n != NodeId::DOC {
            match self.nodes.get(n.0 as usize) {
                Some(x) => n = x.parent,
                None => return false,
            }
        }
        true
    }
    /// Something changed that nobody can say more about.
    pub fn touch(&mut self) {
        self.version += 1;
        self.damage.all = true;
    }
    pub fn touch_sheets(&mut self) {
        self.version += 1;
        self.damage.sheets = true;
    }
    /// A change at `n` with the given consequences.
    pub fn hurt(&mut self, n: NodeId, bits: u16) {
        self.version += 1;
        if !self.damage.all && self.live(n) {
            self.damage.add(n, bits);
        }
    }
    fn makes_sheets(e: &Element) -> bool {
        matches!(e.name, t::style | t::link | t::base)
    }
    /// An attribute is about to change; `None` removes it.
    fn attr_changes(&mut self, id: NodeId, name: Atom, new: Option<&str>) {
        self.version += 1;
        if self.damage.all || !self.live(id) {
            return;
        }
        let Some(e) = self.elem(id) else { return };
        let sheets = Self::makes_sheets(e);
        let bits = match &self.reach {
            Some(r) => r.attr_bits(e, name, new),
            None => ALL,
        };
        if sheets {
            self.damage.sheets = true;
            self.damage.all |= self.is_html(id, t::base);
        }
        self.damage.add(id, bits);
    }
    /// `id` was put into `parent`, or is about to leave it.
    fn kid_changes(&mut self, parent: NodeId, id: NodeId) {
        if self.damage.all || !self.live(parent) {
            return;
        }
        let mut bits = match self.node(id).data {
            NodeData::Element(_) => KIDS,
            NodeData::Text(_) => TEXT,
            NodeData::Comment(_) | NodeData::Pi(_) => return,
            _ => KIDS | TEXT,
        };
        let (mut sheets, mut base) = (self.is_html(parent, t::style), false);
        for e in std::iter::once(id).chain(self.descendants(id)).filter_map(|n| self.elem(n)) {
            sheets |= Self::makes_sheets(e);
            base |= e.is(t::base);
        }
        if self.reach.as_ref().is_some_and(|r| r.has_in(self, id)) {
            bits |= HAS;
        }
        self.damage.sheets |= sheets;
        self.damage.all |= base || self.reach.is_none();
        self.damage.add(parent, bits);
    }
    /// Checkedness changed without the attribute changing.
    pub fn checked_changes(&mut self, n: NodeId) {
        self.attr_changes(n, t::checked, None);
    }
    /// The text of `n` changed.
    pub fn text_changes(&mut self, n: NodeId) {
        self.version += 1;
        if let Some(p) = self.node(n).parent.opt().filter(|_| matches!(self.node(n).data, NodeData::Text(_))) {
            self.kid_changes(p, n);
        }
    }
    pub fn is_over(&self, n: NodeId, k: Over) -> bool {
        self.over.contains(&(n, k))
    }
    pub fn full(&self) -> Option<NodeId> {
        self.over.iter().rfind(|o| o.1 == Over::Full).map(|o| o.0)
    }
    pub fn create_element(&mut self, name: Atom, ns: Ns, attrs: Vec<Attr>) -> NodeId {
        let mut e = Element { name, ns, attrs, id: t::empty, classes: Box::new([]), template: NodeId::NONE };
        refresh_cached(&mut e);
        self.framed |= name == t::iframe;
        self.playing |= name == t::video || name == t::audio;
        if name == t::template && ns == Ns::Html {
            e.template = self.create(NodeData::Fragment);
        }
        self.create(NodeData::Element(Box::new(e)))
    }
    #[inline]
    pub fn node(&self, id: NodeId) -> &Node {
        static NOWHERE: Node = Node { parent: NodeId::NONE, prev: NodeId::NONE, next: NodeId::NONE, first: NodeId::NONE, last: NodeId::NONE, data: NodeData::Fragment };
        self.nodes.get(id.0 as usize).unwrap_or(&NOWHERE)
    }
    /// A neighbour of a node; none for an id that names no node.
    #[inline]
    pub fn link(&self, id: NodeId, f: impl Fn(&Node) -> NodeId) -> NodeId {
        self.nodes.get(id.0 as usize).map_or(NodeId::NONE, f)
    }
    #[inline]
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.0 as usize]
    }
    #[inline]
    pub fn elem(&self, id: NodeId) -> Option<&Element> {
        match self.nodes.get(id.0 as usize).map(|n| &n.data) {
            Some(NodeData::Element(e)) => Some(e),
            _ => None,
        }
    }
    pub fn elem_mut(&mut self, id: NodeId) -> Option<&mut Element> {
        match self.nodes.get_mut(id.0 as usize).map(|n| &mut n.data) {
            Some(NodeData::Element(e)) => Some(e),
            _ => None,
        }
    }
    pub fn text(&self, id: NodeId) -> Option<&str> {
        match &self.node(id).data {
            NodeData::Text(s) => Some(s),
            _ => None,
        }
    }
    pub fn is_checked(&self, id: NodeId) -> bool {
        self.checked.get(&id).copied().unwrap_or_else(|| self.attr(id, t::checked).is_some())
    }
    pub fn is_html(&self, id: NodeId, name: Atom) -> bool {
        self.elem(id).is_some_and(|e| e.is(name))
    }
    pub fn attr(&self, id: NodeId, name: Atom) -> Option<&str> {
        self.elem(id)?.attr(name)
    }
    pub fn set_attr(&mut self, id: NodeId, name: Atom, value: &str) {
        self.attr_changes(id, name, Some(value));
        if let Some(e) = self.elem_mut(id) {
            match e.attrs.iter_mut().find(|a| a.name == name) {
                Some(a) => a.value = value.into(),
                None => e.attrs.push(Attr { name, ns: AttrNs::None, value: value.into() }),
            }
            refresh_cached(e);
        }
    }
    pub fn remove_attr(&mut self, id: NodeId, name: Atom) {
        self.attr_changes(id, name, None);
        if let Some(e) = self.elem_mut(id) {
            e.attrs.retain(|a| a.name != name);
            refresh_cached(e);
        }
    }

    pub fn detach(&mut self, id: NodeId) {
        self.version += 1;
        let Node { parent, prev, next, .. } = *self.node(id);
        if parent.is_none() {
            return;
        }
        self.kid_changes(parent, id);
        if prev.is_some() {
            self.node_mut(prev).next = next;
        } else {
            self.node_mut(parent).first = next;
        }
        if next.is_some() {
            self.node_mut(next).prev = prev;
        } else {
            self.node_mut(parent).last = prev;
        }
        let n = self.node_mut(id);
        n.parent = NodeId::NONE;
        n.prev = NodeId::NONE;
        n.next = NodeId::NONE;
    }
    /// Insert `id` under `parent`, before `before` (or at the end when `NONE`).
    pub fn insert_before(&mut self, parent: NodeId, id: NodeId, before: NodeId) {
        if self.node(id).parent.is_some() {
            self.detach(id);
        }
        self.version += 1;
        let prev = if before.is_some() { self.node(before).prev } else { self.node(parent).last };
        {
            let n = self.node_mut(id);
            n.parent = parent;
            n.prev = prev;
            n.next = before;
        }
        if prev.is_some() {
            self.node_mut(prev).next = id;
        } else {
            self.node_mut(parent).first = id;
        }
        if before.is_some() {
            self.node_mut(before).prev = id;
        } else {
            self.node_mut(parent).last = id;
        }
        self.kid_changes(parent, id);
        // It may have been styled in another place.
        if !self.damage.all && matches!(self.node(id).data, NodeData::Element(_)) && self.live(parent) {
            self.damage.add(id, SUB);
        }
    }
    pub fn append(&mut self, parent: NodeId, id: NodeId) {
        self.insert_before(parent, id, NodeId::NONE)
    }
    pub fn insert_text(&mut self, parent: NodeId, before: NodeId, text: String) {
        let prev = if before.is_some() { self.node(before).prev } else { self.node(parent).last };
        if prev.is_some() {
            if let NodeData::Text(s) = &mut self.node_mut(prev).data {
                s.push_str(&text);
                self.text_changes(prev);
                return;
            }
        }
        let id = self.create(NodeData::Text(text));
        self.insert_before(parent, id, before);
    }
    pub fn remove_children(&mut self, id: NodeId) {
        while let Some(c) = self.node(id).first.opt() {
            self.detach(c);
        }
    }
    pub fn children(&self, id: NodeId) -> Children<'_> {
        Children { doc: self, cur: self.link(id, |n| n.first) }
    }
    /// Pre-order traversal of the descendants of `root` (excluding it).
    pub fn descendants(&self, root: NodeId) -> Descendants<'_> {
        Descendants { doc: self, root, cur: self.link(root, |n| n.first) }
    }
    pub fn text_content(&self, id: NodeId) -> String {
        let mut out = String::new();
        if let Some(s) = self.text(id) {
            out.push_str(s);
        }
        for n in self.descendants(id) {
            if let Some(s) = self.text(n) {
                out.push_str(s);
            }
        }
        out
    }
    pub fn root_element(&self) -> Option<NodeId> {
        self.children(NodeId::DOC).find(|&c| self.elem(c).is_some())
    }
    pub fn body(&self) -> Option<NodeId> {
        let r = self.root_element()?;
        self.children(r).find(|&c| self.is_html(c, t::body) || self.is_html(c, t::frameset))
    }
    pub fn title(&self) -> Option<String> {
        let id = self.descendants(NodeId::DOC).find(|&n| self.is_html(n, t::title))?;
        let s = self.text_content(id);
        let s = s.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        (!s.is_empty()).then_some(s)
    }
    pub fn element_by_id(&self, id: &str) -> Option<NodeId> {
        let a = Atom::get(id)?;
        if a.is_empty() {
            return None;
        }
        self.descendants(NodeId::DOC).find(|&n| self.elem(n).is_some_and(|e| e.id == a))
    }
    pub fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let mut cur = self.node(id).parent;
        std::iter::from_fn(move || {
            let c = cur.opt()?;
            cur = self.node(c).parent;
            Some(c)
        })
    }
    pub fn heap_bytes(&self) -> usize {
        let mut n = self.nodes.capacity() * std::mem::size_of::<Node>();
        for x in &self.nodes {
            n += match &x.data {
                NodeData::Text(s) => s.capacity(),
                NodeData::Comment(s) => s.len(),
                NodeData::Element(e) => {
                    std::mem::size_of::<Element>()
                        + e.attrs.capacity() * std::mem::size_of::<Attr>()
                        + e.attrs.iter().map(|a| a.value.len()).sum::<usize>()
                        + e.classes.len() * 4
                }
                _ => 0,
            };
        }
        n
    }
}

fn refresh_cached(e: &mut Element) {
    e.id = e.attr(t::id).map_or(t::empty, Atom::new);
    e.classes = match e.attr(t::class) {
        Some(c) => c.split_ascii_whitespace().map(Atom::new).collect(),
        None => Box::new([]),
    };
}

pub struct Children<'a> {
    doc: &'a Document,
    cur: NodeId,
}
impl Iterator for Children<'_> {
    type Item = NodeId;
    fn next(&mut self) -> Option<NodeId> {
        let c = self.cur.opt()?;
        self.cur = self.doc.node(c).next;
        Some(c)
    }
}
pub struct Descendants<'a> {
    doc: &'a Document,
    root: NodeId,
    cur: NodeId,
}
impl Iterator for Descendants<'_> {
    type Item = NodeId;
    fn next(&mut self) -> Option<NodeId> {
        let c = self.cur.opt()?;
        let n = self.doc.node(c);
        self.cur = if n.first.is_some() {
            n.first
        } else {
            let mut x = c;
            loop {
                let n = self.doc.node(x);
                if n.next.is_some() {
                    break n.next;
                }
                x = n.parent;
                if x == self.root || x.is_none() {
                    break NodeId::NONE;
                }
            }
        };
        Some(c)
    }
}
