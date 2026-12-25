//! Arena DOM. A node is 48 bytes: five `u32` links plus a 24-byte payload.

use crate::atom::{t, Atom};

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
    pub quirks: Quirks,
    /// Bumped by every mutation, so callers can tell when to restyle.
    pub version: u32,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    pub fn new() -> Self {
        let mut d = Document { nodes: Vec::new(), quirks: Quirks::No, version: 0 };
        d.create(NodeData::Document);
        d
    }
    #[inline]
    pub fn create(&mut self, data: NodeData) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        let n = NodeId::NONE;
        self.nodes.push(Node { parent: n, prev: n, next: n, first: n, last: n, data });
        id
    }
    pub fn create_element(&mut self, name: Atom, ns: Ns, attrs: Vec<Attr>) -> NodeId {
        let mut e = Element { name, ns, attrs, id: t::empty, classes: Box::new([]), template: NodeId::NONE };
        refresh_cached(&mut e);
        if name == t::template && ns == Ns::Html {
            e.template = self.create(NodeData::Fragment);
        }
        self.create(NodeData::Element(Box::new(e)))
    }
    #[inline]
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0 as usize]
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
    pub fn is_html(&self, id: NodeId, name: Atom) -> bool {
        self.elem(id).is_some_and(|e| e.is(name))
    }
    pub fn attr(&self, id: NodeId, name: Atom) -> Option<&str> {
        self.elem(id)?.attr(name)
    }
    pub fn set_attr(&mut self, id: NodeId, name: Atom, value: &str) {
        self.version += 1;
        if let Some(e) = self.elem_mut(id) {
            match e.attrs.iter_mut().find(|a| a.name == name) {
                Some(a) => a.value = value.into(),
                None => e.attrs.push(Attr { name, ns: AttrNs::None, value: value.into() }),
            }
            refresh_cached(e);
        }
    }
    pub fn remove_attr(&mut self, id: NodeId, name: Atom) {
        self.version += 1;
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
    }
    pub fn append(&mut self, parent: NodeId, id: NodeId) {
        self.insert_before(parent, id, NodeId::NONE)
    }
    pub fn insert_text(&mut self, parent: NodeId, before: NodeId, text: String) {
        let prev = if before.is_some() { self.node(before).prev } else { self.node(parent).last };
        if prev.is_some() {
            if let NodeData::Text(s) = &mut self.node_mut(prev).data {
                s.push_str(&text);
                self.version += 1;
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
        Children { doc: self, cur: self.node(id).first }
    }
    /// Pre-order traversal of the descendants of `root` (excluding it).
    pub fn descendants(&self, root: NodeId) -> Descendants<'_> {
        Descendants { doc: self, root, cur: self.node(root).first }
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
