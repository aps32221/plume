//! The native functions behind the script prelude (`H.*`).
use crate::*;
use plume::css::selector::{parse_str, MatchCtx, Selector};
use plume::css::token::{tokenize, P};
use plume::html::{serialize, tree};
use plume::layout::ImageState;
use rquickjs::convert::{FromJs, IntoJs};
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{ArrayBuffer, Array, Exception, Module, Promise, Result};
use url::Url;

/// `None` becomes `null`, not `undefined`.
pub struct Nul<T>(pub Option<T>);
impl<'js, T: IntoJs<'js>> IntoJs<'js> for Nul<T> {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        match self.0 {
            Some(v) => v.into_js(ctx),
            None => Ok(Value::new_null(ctx.clone())),
        }
    }
}
/// A lone surrogate arrives as three stray bytes; it should become one replacement character.
fn text(s: &rquickjs::String) -> Result<String> {
    s.to_string().or_else(|_| s.to_string_lossy().map(|s| s.replace("\u{FFFD}\u{FFFD}\u{FFFD}", "\u{FFFD}")))
}
/// A string that may hold lone surrogates in script.
pub struct St(pub String);
impl<'js> FromJs<'js> for St {
    fn from_js(_: &Ctx<'js>, v: Value<'js>) -> Result<Self> {
        match v.as_string() {
            Some(s) => Ok(St(text(s)?)),
            None => Err(rquickjs::Error::new_from_js(v.type_name(), "string")),
        }
    }
}
pub struct Os(pub Option<String>);
impl<'js> FromJs<'js> for Os {
    fn from_js(_: &Ctx<'js>, v: Value<'js>) -> Result<Self> {
        Ok(Os(v.as_string().map(text).transpose()?))
    }
}
/// The bytes of an ArrayBuffer or a view of one.
pub struct Bytes(pub Option<Vec<u8>>);
impl<'js> FromJs<'js> for Bytes {
    fn from_js(_: &Ctx<'js>, v: Value<'js>) -> Result<Self> {
        let Some(o) = v.as_object() else { return Ok(Bytes(None)) };
        // SAFETY: copied out before script can run again.
        if let Some(b) = o.as_array_buffer() {
            return Ok(Bytes(Some(unsafe { b.as_bytes() }.unwrap_or(&[]).to_vec())));
        }
        let Ok(b) = o.get::<_, ArrayBuffer>("buffer") else { return Ok(Bytes(None)) };
        let (off, len): (usize, usize) = (o.get("byteOffset")?, o.get("byteLength")?);
        Ok(Bytes(Some(unsafe { b.as_bytes() }.and_then(|b| b.get(off..off + len)).unwrap_or(&[]).to_vec())))
    }
}
/// An encoded form: `[ArrayBuffer, content type]`.
pub struct Body(pub Vec<u8>, pub String);
impl<'js> FromJs<'js> for Body {
    fn from_js(ctx: &Ctx<'js>, v: Value<'js>) -> Result<Self> {
        let a = Array::from_js(ctx, v)?;
        Ok(Body(a.get::<Bytes>(0)?.0.unwrap_or_default(), a.get(1)?))
    }
}
pub struct Buf(pub Vec<u8>);
impl<'js> IntoJs<'js> for Buf {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        Ok(ArrayBuffer::new(ctx.clone(), self.0)?.into_value())
    }
}

/// Copyable wrapper so `Rc<S>`-capturing closures stay short.
macro_rules! defs {
    ($h:ident, $ctx:ident, $s:ident; $($name:literal = |$($a:ident : $t:ty),*| $(-> [$r:ty])? $body:expr;)*) => {
        $({
            let w = Rc::downgrade($s);
            $h.set($name, Function::new($ctx.clone(), move |$($a: $t),*| $(-> $r)? {
                #[allow(unused_variables)]
                let $s = &w.upgrade().expect("page is gone");
                let r = $body;
                #[allow(clippy::let_and_return)]
                r
            })?)?;
        })*
    };
}

fn id(n: NodeId) -> i32 {
    n.0 as i32
}
fn oid(n: Option<NodeId>) -> i32 {
    n.map_or(-1, id)
}
fn nid(n: i32) -> NodeId {
    NodeId(n as u32)
}
fn ids(v: impl Iterator<Item = NodeId>) -> Vec<i32> {
    v.map(id).collect()
}
fn subtree(d: &Document, n: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    std::iter::once(n).chain(d.descendants(n))
}
fn pairs(v: Vec<St>) -> Vec<(String, String)> {
    let mut it = v.into_iter();
    let mut out = vec![];
    while let (Some(k), Some(v)) = (it.next(), it.next()) {
        out.push((k.0, v.0));
    }
    out
}
fn url_parts(u: &Url) -> Vec<String> {
    use url::quirks as q;
    vec![
        q::href(u).into(), q::origin(u), q::protocol(u).into(), q::username(u).into(), q::password(u).into(), q::host(u).into(),
        q::hostname(u).into(), q::port(u).into(), q::pathname(u).into(), q::search(u).into(), q::hash(u).into(),
    ]
}
pub(crate) fn b64(d: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { T[(v >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    s
}
fn unb64(s: &str) -> Option<Vec<u8>> {
    let mut b: Vec<u8> = s.bytes().filter(|c| !matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 12)).collect();
    if b.len() % 4 == 0 {
        for _ in 0..2 {
            if b.last() == Some(&b'=') {
                b.pop();
            }
        }
    }
    if b.len() % 4 == 1 || !b.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/')) {
        return None;
    }
    plume::page::base64(&b)
}

impl S {
    fn selector(&self, s: &str) -> Option<Rc<Vec<Selector>>> {
        if let Some(v) = self.selectors.borrow().get(s) {
            return Some(v.clone());
        }
        let v = Rc::new(parse_str(s)?);
        let mut c = self.selectors.borrow_mut();
        if c.len() > 500 {
            c.clear();
        }
        c.insert(s.into(), v.clone());
        Some(v)
    }
    /// Apply delayed style sheet edits, then bring layout up to date.
    pub(crate) fn layout(&self) {
        // A frame is as large as its box in the document around it.
        if let Some((p, n)) = self.up.as_ref().and_then(|(p, n)| Some((p.upgrade()?, *n))) {
            p.layout();
            let (w, h) = p.frame_size(n);
            self.page.borrow_mut().resize(w, h);
        }
        self.flush_sheets();
        self.page.borrow_mut().update();
    }
    pub(crate) fn flush_sheets(&self) {
        let f = self.flush.borrow().clone();
        if let Some(f) = f {
            self.with(|ctx, _| {
                if let Ok(f) = f.restore(&ctx) {
                    let _ = f.call::<_, ()>(());
                }
            });
        }
    }
    fn free(&self, top: NodeId) {
        let mut p = self.page.borrow_mut();
        if p.doc.node(top).parent.is_some() || top == NodeId::DOC {
            return;
        }
        let v = p.doc.free_tree(top);
        p.forget(&v);
        if !self.media.borrow().is_empty() {
            self.media.borrow_mut().retain(|n, _| !v.contains(n));
            self.media_loads.borrow_mut().retain(|_, n| !v.contains(n));
        }
        let mut l = self.loose.borrow_mut();
        let mut st = self.started.borrow_mut();
        for n in &v {
            l.remove(n);
            st.remove(n);
        }
    }
    /// Release detached trees that script can no longer reach.
    fn prune(&self, keep: Vec<i32>, dead: Vec<i32>) {
        let keep: FxSet<NodeId> = keep.into_iter().map(nid).collect();
        let tops: FxSet<NodeId> = {
            let p = self.page.borrow();
            let l = self.loose.borrow();
            l.iter().copied().chain(dead.into_iter().map(nid)).map(|n| p.doc.top(n)).filter(|&t| t != NodeId::DOC).collect()
        };
        self.loose.borrow_mut().clear();
        for t in tops {
            if keep.contains(&t) {
                self.loose.borrow_mut().insert(t);
            } else {
                self.free(t);
            }
        }
    }
    pub(crate) fn rect(&self, n: NodeId) -> Option<[f32; 4]> {
        self.layout();
        let p = self.page.borrow();
        let r = p.client_rect(n)?;
        Some([r.x, r.y, r.w, r.h])
    }
    fn origin_key(&self) -> String {
        if self.key.starts_with("null") { "null".into() } else { self.key.clone() }
    }
    fn scrolled(&self, moved: bool, n: Option<NodeId>) {
        if moved {
            self.scrolled.borrow_mut().insert(n.unwrap_or(NodeId::DOC));
            self.want_frame.set(true);
        }
    }
    fn draw(&self, n: i32, f: impl FnOnce(&mut plume::canvas::Canvas, &plume::text::FontCx)) {
        let p = self.page.borrow();
        if let Some(c) = p.images.canvases.borrow_mut().get_mut(&nid(n)) {
            f(c, &p.fonts);
        }
        self.repaint.set(true);
    }
}

/// Text as rendered: collapsed white space, line breaks at block boundaries.
pub fn inner_text(p: &mut Page, n: NodeId) -> String {
    fn walk(p: &mut Page, n: NodeId, pre: bool, out: &mut String, need: &mut u32) {
        let kids: Vec<NodeId> = p.doc.children(n).collect();
        for k in kids {
            if let Some(s) = p.doc.text(k) {
                let s = s.to_owned();
                if !pre && s.trim_matches([' ', '\t', '\n', '\r']).is_empty() && (*need > 0 || out.is_empty() || out.ends_with([' ', '\n'])) {
                    continue;
                }
                while *need > 0 {
                    if !out.is_empty() {
                        while out.ends_with(' ') {
                            out.pop();
                        }
                        out.push('\n');
                    }
                    *need -= 1;
                }
                if pre {
                    out.push_str(&s);
                    continue;
                }
                for c in s.chars() {
                    if matches!(c, ' ' | '\t' | '\n' | '\r') {
                        if !out.is_empty() && !out.ends_with([' ', '\n']) {
                            out.push(' ');
                        }
                    } else {
                        out.push(c);
                    }
                }
                continue;
            }
            let Some(e) = p.doc.elem(k) else { continue };
            let name = e.name;
            if e.ns == Ns::Html && matches!(name, t::script | t::style | t::template | t::textarea | t::select | t::noscript) {
                continue;
            }
            if name == t::br {
                out.push('\n');
                continue;
            }
            let Some(st) = p.style_of(k) else { continue };
            use plume::css::props::Display as D;
            if st.bx.display == D::None {
                continue;
            }
            let d = plume::style::computed::display(st.bx.display);
            let block = !(d.starts_with("inline") || d == "contents" || d == "table-cell");
            let gap = if name == t::p { 2 } else { block as u32 };
            *need = (*need).max(gap);
            if d == "table-cell" && !out.is_empty() && !out.ends_with(['\n', '\t']) && *need == 0 {
                out.push('\t');
            }
            let pre = p.computed(k, "white-space-collapse") != "collapse";
            walk(p, k, pre, out, need);
            *need = (*need).max(gap);
        }
    }
    p.update();
    if p.doc.elem(n).is_some() && p.box_of(n).is_none() && p.rect_of(n).is_none() {
        return p.doc.text_content(n);
    }
    let mut out = String::new();
    let mut need = 0;
    let pre = p.computed(n, "white-space-collapse") == "preserve";
    walk(p, n, pre, &mut out, &mut need);
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn u16_of(s: &str, b: usize) -> usize {
    s.get(..b.min(s.len())).map_or(0, |s| s.encode_utf16().count())
}
fn u8_of(s: &str, u: usize) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= u {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}

pub fn install<'js>(ctx: &Ctx<'js>, s: &Rc<S>) -> Result<Object<'js>> {
    let h = Object::new(ctx.clone())?;
    macro_rules! doc {
        ($s:ident) => {
            $s.page.borrow().doc
        };
    }
    // Tree access.
    defs! { h, ctx, s;
        "type" = |n: i32| match doc!(s).node(nid(n)).data { NodeData::Element(_) => 1, NodeData::Text(_) => 3, NodeData::Pi(_) => 7, NodeData::Comment(_) => 8, NodeData::Document => 9, NodeData::Doctype(_) => 10, NodeData::Fragment => 11 };
        "name" = |n: i32| doc!(s).elem(nid(n)).map_or("", |e| e.name.as_str());
        "ns" = |n: i32| doc!(s).elem(nid(n)).map_or(3, |e| e.ns as i32);
        "parent" = |n: i32| id(doc!(s).link(nid(n), |n| n.parent));
        "first" = |n: i32| id(doc!(s).link(nid(n), |n| n.first));
        "last" = |n: i32| id(doc!(s).link(nid(n), |n| n.last));
        "next" = |n: i32| id(doc!(s).link(nid(n), |n| n.next));
        "prev" = |n: i32| id(doc!(s).link(nid(n), |n| n.prev));
        "kids" = |n: i32| ids(doc!(s).children(nid(n)));
        "kidsEl" = |n: i32| { let p = s.page.borrow(); ids(p.doc.children(nid(n)).filter(|&c| p.doc.elem(c).is_some())) };
        "nextEl" = |n: i32| { let p = s.page.borrow(); let mut c = p.doc.link(nid(n), |n| n.next); while c.is_some() && p.doc.elem(c).is_none() { c = p.doc.node(c).next; } id(c) };
        "prevEl" = |n: i32| { let p = s.page.borrow(); let mut c = p.doc.link(nid(n), |n| n.prev); while c.is_some() && p.doc.elem(c).is_none() { c = p.doc.node(c).prev; } id(c) };
        "edgeEl" = |n: i32, first: bool| { let p = s.page.borrow(); let mut it = p.doc.children(nid(n)).filter(|&c| p.doc.elem(c).is_some()); oid(if first { it.next() } else { it.last() }) };
        "top" = |n: i32| id(doc!(s).top(nid(n)));
        "tree" = |n: i32| {
            let p = s.page.borrow();
            let mut v = vec![nid(n)];
            let mut i = 0;
            while i < v.len() {
                v.extend(p.doc.children(v[i]));
                v.extend(p.doc.elem(v[i]).and_then(|e| e.template.opt()));
                i += 1;
            }
            ids(v.into_iter())
        };
        "contains" = |a: i32, b: i32| { let p = s.page.borrow(); a == b || p.doc.ancestors(nid(b)).any(|x| x == nid(a)) };
        "before" = |a: i32, b: i32| {
            let p = s.page.borrow();
            let path = |n: i32| { let mut v: Vec<NodeId> = std::iter::once(nid(n)).chain(p.doc.ancestors(nid(n))).collect(); v.reverse(); v };
            let (x, y) = (path(a), path(b));
            let i = x.iter().zip(&y).take_while(|(a, b)| a == b).count();
            match (x.get(i), y.get(i)) {
                (Some(&u), Some(&v)) => { let mut c = u; while c.is_some() && c != v { c = p.doc.node(c).next; } c == v }
                (None, _) => true,
                _ => false,
            }
        };
        "root" = | | oid(doc!(s).root_element());
        "body" = | | oid(doc!(s).body());
        "version" = | | doc!(s).version;
        "quirks" = | | doc!(s).quirks == Quirks::Yes;
        "title" = | | doc!(s).title().unwrap_or_default();
        "titleChanged" = | | ();
        "data" = |n: i32| match &doc!(s).node(nid(n)).data { NodeData::Text(t) => t.clone(), NodeData::Comment(c) => c.to_string(), NodeData::Pi(p) => p.1.clone(), _ => String::new() };
        "text" = |n: i32| doc!(s).text_content(nid(n));
        "doctype" = |n: i32, k: i32| match &doc!(s).node(nid(n)).data { NodeData::Pi(p) => p.0.clone(), NodeData::Doctype(d) => match k { 0 => d.name.to_string(), 1 => d.public.as_deref().unwrap_or("").to_string(), _ => d.system.as_deref().unwrap_or("").to_string() }, _ => String::new() };
        "content" = |n: i32| doc!(s).elem(nid(n)).map_or(-1, |e| id(e.template));
        "attr" = |n: i32, k: St| Nul(doc!(s).attr(nid(n), Atom::new(&k.0)).map(str::to_owned));
        "attrs" = |n: i32| doc!(s).elem(nid(n)).map_or(vec![], |e| e.attrs.iter().map(|a| a.name.as_str()).collect::<Vec<_>>());
        "handlers" = |n: i32| doc!(s).elem(nid(n)).map_or(vec![], |e| e.attrs.iter().map(|a| a.name.as_str()).filter(|a| a.starts_with("on")).collect::<Vec<_>>());
        "byId" = |i: St| oid(if i.0.is_empty() { None } else { doc!(s).element_by_id(&i.0) });
        "newIds" = | | {
            let p = s.page.borrow();
            if s.named.0.replace(p.doc.version) == p.doc.version { return vec![]; }
            let mut seen = s.named.1.borrow_mut();
            let mut v = vec![];
            for n in p.doc.descendants(NodeId::DOC) {
                let Some(e) = p.doc.elem(n) else { continue };
                if e.id != t::empty && seen.insert(e.id) { v.push(e.id.as_str()); }
                if matches!(e.name, t::form | t::img | t::embed | t::object | t::iframe) {
                    if let Some(k) = e.attr(t::name).filter(|k| !k.is_empty()) { let k = Atom::new(k); if seen.insert(k) { v.push(k.as_str()); } }
                }
            }
            v
        };
        "byTag" = |r: i32, k: St| {
            let p = s.page.borrow();
            let (any, exact, low) = (k.0 == "*", Atom::new(&k.0), Atom::new(&k.0.to_ascii_lowercase()));
            ids(p.doc.descendants(nid(r)).filter(|&n| p.doc.elem(n).is_some_and(|e| any || e.name == if e.ns == Ns::Html { low } else { exact })))
        };
        "byClass" = |r: i32, k: St| {
            let p = s.page.borrow();
            let c: Vec<Atom> = k.0.split_ascii_whitespace().map(Atom::new).collect();
            if c.is_empty() { return vec![]; }
            ids(p.doc.descendants(nid(r)).filter(|&n| p.doc.elem(n).is_some_and(|e| c.iter().all(|c| e.classes.contains(c)))))
        };
        "query" = |r: i32, q: St, all: bool| {
            let Some(sel) = s.selector(&q.0) else { return Nul(None) };
            let p = s.page.borrow();
            let r = nid(r);
            let mut m = MatchCtx::new(&p.doc, p.state);
            m.scope = (r != NodeId::DOC).then_some(r);
            let mut it = p.doc.descendants(r).filter(|&n| p.doc.elem(n).is_some() && m.matches_any(&sel, n));
            Nul(Some(if all { ids(it) } else { it.next().map(id).into_iter().collect() }))
        };
        "matches" = |n: i32, q: St| { let Some(sel) = s.selector(&q.0) else { return -1 }; let p = s.page.borrow(); let mut m = MatchCtx::new(&p.doc, p.state); m.scope = Some(nid(n)); m.matches_any(&sel, nid(n)) as i32 };
        "closest" = |n: i32, q: St| { let Some(sel) = s.selector(&q.0) else { return -2 }; let p = s.page.borrow(); let mut m = MatchCtx::new(&p.doc, p.state); m.scope = Some(nid(n)); let r = std::iter::once(nid(n)).chain(p.doc.ancestors(nid(n))).find(|&a| p.doc.elem(a).is_some() && m.matches_any(&sel, a)); oid(r) };
        "custom" = |n: i32| { let p = s.page.borrow(); ids(subtree(&p.doc, nid(n)).filter(|&c| p.doc.elem(c).is_some_and(|e| e.ns == Ns::Html && e.name.as_str().contains('-')))) };
        "scripts" = |n: i32| { let p = s.page.borrow(); ids(subtree(&p.doc, nid(n)).filter(|&c| p.doc.is_html(c, t::script))) };
        "loads" = |n: i32| { let p = s.page.borrow(); ids(subtree(&p.doc, nid(n)).filter(|&c| p.doc.elem(c).is_some_and(|e| e.is(t::img) || e.is(t::link) || e.is(t::iframe)))) };
        "html" = |n: i32, outer: bool| { let p = s.page.borrow(); if outer { let mut o = String::new(); serialize::outer(&p.doc, nid(n), &mut o); o } else { serialize::inner_html(&p.doc, nid(n)) } };
        "innerText" = |n: i32| { s.flush_sheets(); inner_text(&mut s.page.borrow_mut(), nid(n)) };
    }
    // Tree changes.
    defs! { h, ctx, s;
        "insert" = |p: i32, n: i32, b: i32| { s.loose.borrow_mut().remove(&nid(n)); s.page.borrow_mut().doc.insert_before(nid(p), nid(n), nid(b)) };
        "remove" = |n: i32| { s.page.borrow_mut().doc.detach(nid(n)); s.loose.borrow_mut().insert(nid(n)); };
        "clear" = |n: i32| {
            let mut p = s.page.borrow_mut();
            let v: Vec<NodeId> = p.doc.children(nid(n)).collect();
            p.doc.remove_children(nid(n));
            s.loose.borrow_mut().extend(&v);
            v.len()
        };
        "free" = |n: i32| s.free(nid(n));
        "prune" = |keep: Vec<i32>, dead: Vec<i32>| s.prune(keep, dead);
        "create" = |k: St, ns: i32| { let ns = [Ns::Html, Ns::Svg, Ns::MathMl, Ns::Other][ns.clamp(0, 3) as usize]; id(s.page.borrow_mut().doc.create_element(Atom::new(&k.0), ns, vec![])) };
        "createText" = |d: St, ty: i32| {
            let mut it = d.0.split('\0').map(str::to_owned);
            let data = match ty {
                3 => NodeData::Text(d.0.clone()),
                8 => NodeData::Comment(d.0.clone().into()),
                7 => { let (a, b) = d.0.split_once('\0').unwrap_or((&d.0, "")); NodeData::Pi(Box::new((a.into(), b.into()))) }
                10 => NodeData::Doctype(Box::new(Doctype { name: it.next().unwrap_or_default(), public: it.next(), system: it.next() })),
                _ => NodeData::Fragment,
            };
            id(s.page.borrow_mut().doc.create(data))
        };
        "clone" = |n: i32, deep: bool| id(s.page.borrow_mut().doc.clone_node(nid(n), deep));
        "setData" = |n: i32, d: St| {
            let mut p = s.page.borrow_mut();
            match &mut p.doc.node_mut(nid(n)).data { NodeData::Text(t) => *t = d.0, NodeData::Comment(c) => *c = d.0.into(), NodeData::Pi(p) => p.1 = d.0, _ => {} }
            p.doc.text_changes(nid(n));
        };
        "setAttr" = |n: i32, k: St, v: St| {
            let mut p = s.page.borrow_mut();
            let (n, k) = (nid(n), Atom::new(&k.0));
            if p.doc.attr(n, k) != Some(&*v.0) {
                p.doc.set_attr(n, k, &v.0);
            }
        };
        "delAttr" = |n: i32, k: St| s.page.borrow_mut().doc.remove_attr(nid(n), Atom::new(&k.0));
        "parse" = |c: i32, html: St| {
            let mut p = s.page.borrow_mut();
            let (name, ns, attrs) = p.doc.elem(nid(c)).map_or((t::body, Ns::Html, vec![]), |e| (e.name, e.ns, e.attrs.clone()));
            let (d, root) = tree::parse_fragment(html.0, name, ns, attrs, p.doc.quirks, true);
            id(p.doc.adopt(d, root))
        };
        "parseDoc" = |html: St, ty: St| {
            let d = match &*ty.0 { "text/html" => tree::parse(html.0, false), "empty" => Document::new(), _ => plume::html::xml::parse(&html.0, Ns::Other) };
            let q = d.quirks == Quirks::Yes;
            let f = { let mut p = s.page.borrow_mut(); let f = p.doc.adopt(d, NodeId::DOC); p.doc.node_mut(f).data = NodeData::Document; f };
            let p = s.page.borrow();
            s.started.borrow_mut().extend(p.doc.descendants(f).filter(|&c| p.doc.is_html(c, t::script)));
            vec![id(f), q as i32]
        };
        "noscript" = |f: i32| { let p = s.page.borrow(); s.started.borrow_mut().extend(p.doc.descendants(nid(f)).filter(|&c| p.doc.is_html(c, t::script))); };
        "startScript" = |n: i32| s.started.borrow_mut().insert(nid(n));
        "unstart" = |n: i32| { s.started.borrow_mut().remove(&nid(n)); };
        "write" = |x: St| { if s.state.get() == 0 { s.written.borrow_mut().get_or_insert_default().push_str(&x.0); } else { s.rewrite.borrow_mut().get_or_insert_default().push_str(&x.0); } };
        "docOpen" = | | { if s.state.get() > 0 { *s.rewrite.borrow_mut() = Some(String::new()); } };
        "docClose" = | | { let h = s.rewrite.borrow_mut().take(); if let Some(h) = h { s.rewrite(h); } };
    }
    // Geometry and style.
    defs! { h, ctx, s;
        // As laid out, before scrolling and transforms.
        "box" = |n: i32| { s.layout(); s.page.borrow().rect_of(nid(n)).map_or(vec![0.0; 5], |r| vec![r.x, r.y, r.w, r.h, 1.0]) };
        "rect" = |n: i32| s.rect(nid(n)).map_or(vec![0.0; 5], |r| vec![r[0], r[1], r[2], r[3], 1.0]);
        "contentRect" = |n: i32| { s.layout(); let p = s.page.borrow(); let l = p.layout.as_ref().unwrap(); p.box_of(nid(n)).map_or(vec![0.0; 4], |b| { let b = l.b(b); let (c, q) = (b.content_rect(), b.padding_rect()); vec![c.x - q.x, c.y - q.y, c.w, c.h] }) };
        "client" = |n: i32| { s.layout(); s.page.borrow().client(nid(n)).unwrap_or_default().to_vec() };
        "style" = |n: i32, k: St| { if s.up.is_some() { s.layout() } s.flush_sheets(); s.page.borrow_mut().computed(nid(n), &k.0) };
        "settle" = | | s.layout();
        "hit" = |x: f32, y: f32| { s.layout(); oid(s.page.borrow().hit(x, y)) };
        "viewport" = | | { let p = s.page.borrow(); vec![p.env.width, p.env.height, p.scroll.0, p.scroll.1, p.env.dppx] };
        "scrollTo" = |x: f32, y: f32| { s.layout(); let m = s.page.borrow_mut().scroll_to(x, y); s.scrolled(m, None) };
        "scrollBox" = |n: i32, x: f32, y: f32| { s.layout(); let (m, root) = { let mut p = s.page.borrow_mut(); (p.scroll_box(nid(n), x, y), p.doc.root_element() == Some(nid(n))) }; s.scrolled(m, (!root).then_some(nid(n))) };
        "scrollInto" = |n: i32, at: f32| { s.layout(); let m = s.page.borrow_mut().scroll_into(nid(n), at); s.scrolled(m, None) };
        "media" = |q: St| plume::css::sheet::media_matches(&q.0, &s.page.borrow().env);
        "cssKnown" = |k: St| plume::css::props::known(&k.0);
        "cssOk" = |k: St, v: St| { let toks = tokenize(&v.0); plume::css::props::parse_decl(&k.0, &mut P::new(&toks, &v.0), &mut vec![]) };
        "cssSupports" = |c: St| { let ok = |c: &str| { let toks = tokenize(c); plume::css::sheet::supports(&mut P::new(&toks, c)) }; ok(&c.0) || ok(&format!("({})", c.0)) };
        "sheetText" = |n: i32| { let p = s.page.borrow(); Nul(p.sheet_text.get(&nid(n)).cloned().or_else(|| p.doc.is_html(nid(n), t::style).then(|| p.doc.text_content(nid(n))))) };
        "setSheet" = |n: i32, x: St| { let mut p = s.page.borrow_mut(); p.sheet_text.insert(nid(n), x.0); p.doc.touch_sheets(); };
        "adopt" = |v: Vec<St>| { let mut p = s.page.borrow_mut(); p.adopted = v.into_iter().map(|x| x.0).collect(); p.doc.touch_sheets(); };
        "onFlush" = |c: Ctx<'js>, f: Function<'js>| { *s.flush.borrow_mut() = Some(Persistent::save(&c, f)); };
        "imgState" = |n: i32| match s.page.borrow().image_state(nid(n)) { ImageState::Pending => vec![0.0; 3], ImageState::Failed => vec![2.0, 0.0, 0.0], ImageState::Ready(w, h, _) => vec![1.0, w.unwrap_or(300.0).round(), h.unwrap_or(150.0).round()] };
        "wantImg" = |n: i32| { s.page.borrow().image_state(nid(n)); };
        "loadState" = |n: i32| {
            let p = s.page.borrow();
            if p.doc.is_html(nid(n), t::img) { match p.image_state(nid(n)) { ImageState::Pending => 0, ImageState::Failed => 2, _ => 1 } }
            else { match p.sheet_state(nid(n)) { None => if p.doc.top(nid(n)) == NodeId::DOC { 0 } else { 2 }, Some(ok) => if ok { 1 } else { 2 } } }
        };
    }
    // Canvas.
    defs! { h, ctx, s;
        "c2dNew" = |n: i32, w: u32, hh: u32| { let p = s.page.borrow(); p.images.canvases.borrow_mut().insert(nid(n), plume::canvas::Canvas::new(w.min(16384), hh.min(16384))); s.repaint.set(true); };
        "c2d" = |n: i32, op: St, a: Vec<f64>, x: St| { let mut b = [0f32; 16]; for (o, v) in b.iter_mut().zip(&a) { *o = *v as f32; } let k = a.len(); if k <= 16 { s.draw(n, |c, f| c.op(f, &op.0, &b[..k], &x.0)); } else { let v: Vec<f32> = a.iter().map(|v| *v as f32).collect(); s.draw(n, |c, f| c.op(f, &op.0, &v, &x.0)); } };
        "c2dHit" = |n: i32, x: f32, y: f32, eo: bool| { let p = s.page.borrow(); let c = p.images.canvases.borrow(); c.get(&nid(n)).is_some_and(|c| c.hit(x, y, eo)) };
        "c2dMeasure" = |n: i32, x: St| { let p = s.page.borrow(); let c = p.images.canvases.borrow(); c.get(&nid(n)).map_or(vec![0.0; 3], |c| c.measure(&p.fonts, &x.0).to_vec()) };
        "c2dImage" = |n: i32, src: i32, a: Vec<f64>| { let b = s.media_picture(nid(src)).or_else(|| s.page.borrow().image_bitmap(nid(src))); if let (Some(b), 8) = (b, a.len()) { let r = std::array::from_fn(|i| a[i] as f32); s.draw(n, |c, _| c.image(b, r)); } };
        "c2dGet" = |n: i32, x: i32, y: i32, w: u32, hh: u32| { let p = s.page.borrow(); let c = p.images.canvases.borrow(); Buf(c.get(&nid(n)).map_or(vec![], |c| c.get(x, y, w.min(16384), hh.min(16384)))) };
        "c2dPut" = |n: i32, d: Bytes, w: u32, x: i32, y: i32| s.draw(n, |c, _| c.put(&d.0.unwrap_or_default(), w, x, y));
        "c2dPng" = |n: i32| { let p = s.page.borrow(); let c = p.images.canvases.borrow(); Buf(c.get(&nid(n)).map_or(vec![], |c| c.png())) };
    }
    // Forms and focus.
    defs! { h, ctx, s;
        "value" = |n: i32| s.page.borrow().value(nid(n));
        "setValue" = |n: i32, v: St| s.page.borrow_mut().set_value(nid(n), &v.0);
        "resetValue" = |n: i32| s.page.borrow_mut().reset_value(nid(n));
        "checked" = |n: i32| s.page.borrow().checked(nid(n));
        "setChecked" = |n: i32, v: bool| s.page.borrow_mut().set_checked(nid(n), v);
        "selected" = |n: i32| s.page.borrow().selected(nid(n));
        "focus" = |n: i32| { s.layout(); s.page.borrow_mut().set_focus((n >= 0).then_some(nid(n))) };
        "sel" = |n: i32| { let p = s.page.borrow(); let v = p.value(nid(n)); if p.state.focus == Some(nid(n)) { let (a, b) = (p.sel.0.min(p.sel.1), p.sel.0.max(p.sel.1)); vec![u16_of(&v, a), u16_of(&v, b)] } else { let e = u16_of(&v, v.len()); vec![e, e] } };
        "setSel" = |n: i32, a: f64, b: f64| { let mut p = s.page.borrow_mut(); if p.state.focus == Some(nid(n)) { let v = p.value(nid(n)); let (a, b) = (u8_of(&v, a as usize), u8_of(&v, b as usize)); p.select_range(a, b); } };
        "selection" = | | s.page.borrow().selection_text();
        "preclick" = |n: i32| { let v = s.page.borrow_mut().pre_click(nid(n)); s.pre.borrow_mut().push(v); };
        "activate" = |n: i32| { let v = s.pre.borrow_mut().pop().unwrap_or_default(); s.activate(nid(n), &v) };
        "unclick" = |_n: i32| { for (n, v) in s.pre.borrow_mut().pop().unwrap_or_default() { s.page.borrow_mut().set_checked(n, v); } };
        "submit" = |f: i32, b: i32| s.send_form(nid(f), (b >= 0).then_some(nid(b)));
    }
    // Document, navigation, storage.
    defs! { h, ctx, s;
        "docUrl" = | | s.page.borrow().url.to_string();
        "base" = | | s.page.borrow().base().to_string();
        "url" = |u: St, b: Os| { let base = match b.0 { Some(b) => Url::parse(&b).ok(), None => Some(s.page.borrow().base()) }; Nul(base.and_then(|b| b.join(u.0.trim()).ok()).map(String::from)) };
        "urlParse" = |u: St, b: Os| { let r = match b.0 { Some(b) => Url::parse(&b).ok().and_then(|b| b.join(&u.0).ok()), None => Url::parse(&u.0).ok() }; Nul(r.map(|u| url_parts(&u))) };
        "urlSet" = |u: St, k: St, v: St| {
            use url::quirks as q;
            let Ok(mut u) = Url::parse(&u.0) else { return Nul(None) };
            let v = &*v.0;
            let ok = match &*k.0 { "protocol" => q::set_protocol(&mut u, v), "username" => q::set_username(&mut u, v), "password" => q::set_password(&mut u, v), "host" => q::set_host(&mut u, v), "hostname" => q::set_hostname(&mut u, v), "port" => q::set_port(&mut u, v), "pathname" => { q::set_pathname(&mut u, v); Ok(()) } "search" => { q::set_search(&mut u, v); Ok(()) } _ => { q::set_hash(&mut u, v); Ok(()) } };
            Nul(ok.ok().map(|_| url_parts(&u)))
        };
        "percent" = |x: St| plume::page::percent(&x.0);
        "referrer" = | | s.referrer.borrow().clone();
        "hidden" = | | s.hidden.get();
        "cookie" = | | { let u = s.page.borrow().url.to_string(); s.host.cookie(&u) };
        "setCookie" = |v: St| { let u = s.page.borrow().url.to_string(); s.host.set_cookie(&u, &v.0) };
        "store" = |session: bool, op: u8, k: St, v: Os| Nul(s.host.storage(session, &s.origin_key(), op, &k.0, v.0.as_deref().unwrap_or("")));
        "storeKeys" = |session: bool| s.host.storage_keys(session, &s.origin_key());
        "navigate" = |u: St, replace: bool| match u.0.strip_prefix("javascript:") { Some(_) => s.perform(Action::Navigate(u.0, String::new(), false)), None => s.host.navigate(&u.0, replace) };
        "reload" = | | s.host.reload();
        "open" = |u: St| s.host.open(&u.0);
        "close" = | | s.host.close();
        "histGo" = |n: i32| s.host.history_go(n);
        "histLen" = | | s.host.history_len();
        "pushState" = |u: St, j: St, replace: bool| { if let Ok(x) = Url::parse(&u.0) { s.page.borrow_mut().url = x; } s.host.push_state(&u.0, &j.0, replace) };
        "dialog" = |k: u8, m: St, d: St| Nul(s.host.dialog([Dialog::Alert, Dialog::Confirm, Dialog::Prompt][k.min(2) as usize], &m.0, &d.0));
        "clip" = |x: St| s.host.clipboard(&x.0);
        "log" = |l: u8, m: St| s.host.log(l, &m.0);
        "ua" = | | s.host.user_agent();
        "lang" = | | s.host.language();
    }
    // Time, tasks, scripts.
    defs! { h, ctx, s;
        "now" = | | ((s.start.elapsed().as_secs_f64() * 1e3 + s.skew.get()) * 100.0).floor() / 100.0;
        "origin" = | | s.origin;
        "timer" = |ms: f64| { let n = s.new_id(); s.timers.borrow_mut().push((Instant::now() + Duration::from_secs_f64(ms.clamp(0.0, 2e9) / 1000.0), n)); n };
        "retimer" = |n: u32, ms: f64| s.timers.borrow_mut().push((Instant::now() + Duration::from_secs_f64(ms.clamp(0.0, 2e9) / 1000.0), n));
        "untimer" = |n: f64| s.timers.borrow_mut().retain(|t| t.1 as f64 != n);
        "wantFrame" = | | s.want_frame.set(true);
        "run" = |c: Ctx<'js>, code: St, url: St| { let mut o = rquickjs::context::EvalOptions::default(); o.strict = false; o.filename = Some(url.0); c.eval_with_options::<Value, _>(code.0, o).map(|_| ()) };
        "module" = |c: Ctx<'js>, u: St, code: St| eval_module(&c, s, (!u.0.is_empty()).then_some(&*u.0), &code.0);
        "loadScript" = |c: Ctx<'js>, u: St, f: Function<'js>, ordered: bool| {
            let n = s.host_id();
            s.loads.borrow_mut().push(ScriptLoad { id: n, ordered, done: None, f: Persistent::save(&c, f) });
            if u.0.starts_with("data:") || u.0.starts_with("blob:") { s.soon.borrow_mut().push((n, u.0)); } else { s.host.fetch(n, NetReq::get(&u.0)); }
        };
    }
    // Network.
    defs! { h, ctx, s;
        "fetch" = |url: St, method: St, hs: Vec<St>, body: Bytes, mode: St, cred: St, redirect: St| { let n = s.host_id(); s.host.fetch(n, NetReq { url: url.0, method: method.0, headers: pairs(hs), body: body.0, mode: mode.0, credentials: cred.0, redirect: redirect.0, from: None }); n };
        "fetchSync" = |c: Ctx<'js>, url: St, method: St, hs: Vec<St>, body: Bytes, cred: St| -> [Result<Nul<Array<'js>>>] {
            let r = s.host.fetch_sync(NetReq { url: url.0, method: method.0, headers: pairs(hs), body: body.0, mode: "cors".into(), credentials: cred.0, redirect: "follow".into(), from: None });
            let Some(r) = r else { return Ok(Nul(None)) };
            let a = Array::new(c.clone())?;
            a.set(0, r.status)?;
            a.set(1, r.status_text)?;
            a.set(2, r.url)?;
            a.set(3, r.headers.into_iter().flat_map(|(k, v)| [k, v]).collect::<Vec<_>>())?;
            a.set(4, Buf(r.body))?;
            Ok(Nul(Some(a)))
        };
        "abortFetch" = |n: u32| s.host.abort(n);
        "blobUrl" = |u: St, b: Bytes, ty: St| match b.0 { Some(b) => { s.blobs.borrow_mut().insert(u.0, (b, ty.0)); } None => { s.blobs.borrow_mut().remove(&u.0); } };
        "wsOpen" = |u: St, p: Vec<St>| { let n = s.host_id(); s.host.ws_open(n, &u.0, p.into_iter().map(|p| p.0).collect(), None); n };
        "wsSend" = |n: u32, x: Os, d: Bytes| s.host.ws_send(n, x.0, d.0);
        "wsClose" = |n: u32, code: u16, why: St| s.host.ws_close(n, code, &why.0);
        "hasWallet" = | | s.host.has_wallet();
        "rpc" = |m: St, p: St| { let n = s.host_id(); s.host.rpc(n, &m.0, &p.0); n };
    }
    // Frames and messages.
    defs! { h, ctx, s;
        "no" = | | s.no;
        "scripting" = | | s.scripting;
        "docKind" = |i: u8| { let k = s.kind.borrow(); if i == 0 { k.0.clone() } else { k.1.clone() } };
        "key" = | | s.origin_key();
        "frameNo" = |n: i32| s.frame(nid(n)).map_or(-1, |v| v.s.no as i32);
        "frameWin" = |c: Ctx<'js>, no: u32| -> [Result<Nul<Value<'js>>>] {
            let Some(o) = s.shared.at(no).filter(|o| s.same(o) && o.start_js()) else { return Ok(Nul(None)) };
            let raw = o.js.borrow().as_ref().map(|j| j.ctx.clone());
            // SAFETY: both contexts belong to the engine that is running right now.
            let p = raw.map(|r| { let other = unsafe { Ctx::from_raw(r.as_raw()) }; Persistent::save(&other, other.globals().into_value()) });
            Ok(Nul(p.map(|p| p.restore(&c)).transpose()?))
        };
        "frameEl" = |c: Ctx<'js>| -> [Result<Nul<Value<'js>>>] {
            let Some((p, n)) = s.up.as_ref().and_then(|(p, n)| Some((p.upgrade()?, *n))).filter(|(p, _)| s.same(p)) else { return Ok(Nul(None)) };
            let x = p.js.borrow().as_ref().map(|j| j.x.clone());
            let Some(x) = x else { return Ok(Nul(None)) };
            Ok(Nul(Some(x.restore(&c)?.get::<_, Function>("wrap")?.call((n.0 as i32,))?)))
        };
        "parentNo" = |no: u32| s.shared.at(no).and_then(|o| o.up.as_ref().and_then(|u| u.0.upgrade())).map_or(no, |p| p.no);
        "topNo" = | | s.top().no;
        "frameList" = |no: u32| -> [Vec<u32>] {
            let Some(o) = s.shared.at(no) else { return vec![] };
            let v: Vec<NodeId> = { let p = o.page.borrow(); if !p.doc.framed { return vec![] } p.doc.descendants(NodeId::DOC).filter(|&n| p.doc.elem(n).is_some_and(|e| e.is(t::iframe))).collect() };
            v.into_iter().filter_map(|n| o.frame(n)).map(|v| v.s.no).collect()
        };
        "caller" = | | s.agent.entered.borrow().last().copied().unwrap_or(s.no);
        "post" = |no: u32, j: St, want: St, from: u32| s.post(no, j.0, want.0, from);
        "steer" = |no: u32, u: St, replace: bool| { if let Some(o) = s.shared.at(no) { s.steer(&o, Go::Url(u.0, replace)) } };
        "chan" = | | { let k = s.new_id(); s.shared.chans.borrow_mut().insert(k, [s.no; 2]); k };
        "portHome" = |k: u32, side: u8| { if let Some(c) = s.shared.chans.borrow_mut().get_mut(&k) { c[side as usize & 1] = s.no; } };
        "portPost" = |k: u32, side: u8, j: St| s.shared.mail.borrow_mut().push_back((0, frames::Mail::Port { key: k, side, json: j.0 }));
        "portEnd" = |k: u32| { s.shared.chans.borrow_mut().remove(&k); };
    }
    // Media and the top layer.
    defs! { h, ctx, s;
        "mDecoders" = | | { let (v, a) = plume_media::decoders(); vec![v, a] };
        "mNew" = |n: i32| s.media_new(nid(n));
        "mEnd" = |n: i32| s.media_drop(nid(n));
        "mOpen" = |n: i32, u: St, cors: bool, with: bool| s.media_open(nid(n), &u.0, cors, with);
        "mStatus" = |n: i32| s.media_status(nid(n));
        "mTime" = |n: i32| s.player(nid(n), |p| p.status().time).unwrap_or(0.0);
        "mPlay" = |n: i32, on: bool| { s.player(nid(n), |p| p.play(on)); };
        "mSeek" = |n: i32, t: f64| { s.player(nid(n), |p| p.seek(t)); };
        "mRate" = |n: i32, r: f64| { s.player(nid(n), |p| p.rate(r)); };
        "mGain" = |n: i32, g: f64| s.media_gain(nid(n), g as f32);
        "mMood" = |n: i32, paused: bool, muted: bool| s.media_mood(nid(n), paused, muted);
        "mBar" = |n: i32| s.bar(nid(n));
        "mWatch" = |n: i32, on: bool| s.media_watch(nid(n), on);
        "mSource" = |n: i32| s.player(nid(n), |p| p.add_source()).unwrap_or(0);
        "mDrop" = |n: i32, id: u32| { s.player(nid(n), |p| p.remove_source(id)); };
        "mAppend" = |n: i32, id: u32, d: Bytes, a: Vec<f64>| s.media_append(nid(n), id, &d.0.unwrap_or_default(), std::array::from_fn(|i| a.get(i).copied().unwrap_or(f64::NAN)));
        "mAbort" = |n: i32, id: u32| { s.player(nid(n), |p| p.abort(id)); };
        "mRemove" = |n: i32, id: u32, a: f64, b: f64| { s.player(nid(n), |p| p.remove(id, a, b)); };
        "mBuffered" = |n: i32, id: i32| s.player(nid(n), |p| p.buffered((id >= 0).then_some(id as u32))).unwrap_or_default();
        "mComplete" = |n: i32, on: bool| { s.player(nid(n), |p| p.complete(on)); };
        "mDuration" = |n: i32, d: f64| { s.player(nid(n), |p| p.set_duration(d)); };
        "mMay" = | | s.may_sound();
        "recent" = | | s.recent();
        "raise" = |n: i32, modal: bool| s.page.borrow_mut().doc.raise(nid(n), if modal { Over::Modal } else { Over::Popover });
        "lower" = |n: i32, modal: bool| s.page.borrow_mut().doc.lower(nid(n), if modal { Over::Modal } else { Over::Popover });
        "isOver" = |n: i32| s.page.borrow().doc.is_over(nid(n), Over::Popover);
        "fullEl" = | | oid(s.page.borrow().doc.full());
        "fullMay" = | | s.may_fill();
        "fullOn" = |n: i32| s.fill_screen(nid(n));
        "fullOff" = | | s.host.full_screen(false);
    }
    // Encoding and crypto.
    defs! { h, ctx, s;
        "utf8" = |x: St| Buf(x.0.into_bytes());
        "decode" = |e: St, d: Bytes, fatal: bool| {
            let d = d.0.unwrap_or_default();
            let enc = encoding_rs::Encoding::for_label(e.0.as_bytes()).unwrap_or(encoding_rs::UTF_8);
            let (x, bad) = enc.decode_with_bom_removal(&d);
            Nul((!(fatal && bad)).then(|| x.into_owned()))
        };
        "encName" = |e: St| encoding_rs::Encoding::for_label(e.0.as_bytes()).map_or(String::new(), |e| e.name().to_ascii_lowercase());
        "b64" = |d: Bytes| b64(&d.0.unwrap_or_default());
        "atob" = |x: St| Nul(unb64(&x.0).map(Buf));
        "random" = |n: usize| { let mut b = vec![0u8; n.min(65536)]; getrandom::fill(&mut b).expect("system random source"); Buf(b) };
        "digest" = |a: St, d: Bytes| {
            use sha2::Digest;
            let d = d.0.unwrap_or_default();
            Nul(match &*a.0 { "SHA-1" => Some(sha1::Sha1::digest(&d).to_vec()), "SHA-256" => Some(sha2::Sha256::digest(&d).to_vec()), "SHA-384" => Some(sha2::Sha384::digest(&d).to_vec()), "SHA-512" => Some(sha2::Sha512::digest(&d).to_vec()), _ => None }.map(Buf))
        };
    }
    Ok(h)
}

pub(crate) fn eval_module<'js>(ctx: &Ctx<'js>, s: &Rc<S>, src: Option<&str>, code: &str) -> Result<Promise<'js>> {
    match src {
        Some(u) => Module::import(ctx, u),
        None => {
            let n = s.new_id();
            let base = s.page.borrow().base();
            let m = Module::declare(ctx.clone(), format!("{base}#inline-{n}"), code)?;
            m.meta()?.set("url", s.page.borrow().url.to_string())?;
            Ok(m.eval()?.1)
        }
    }
}

/// Resolves module specifiers against import maps and URLs, and loads modules through the host.
pub(crate) struct Modules(pub Weak<Agent>);
impl Resolver for Modules {
    fn resolve<'js>(&mut self, _: &Ctx<'js>, base: &str, name: &str, _: Option<ImportAttributes<'js>>) -> Result<String> {
        let fail = || rquickjs::Error::new_resolving(base, name);
        let s = self.0.upgrade().and_then(|a| a.loading.borrow().upgrade()).ok_or_else(fail)?;
        let map = s.imports.borrow();
        if let Some(u) = map.get(name) {
            return Ok(u.clone());
        }
        let best = map.iter().filter(|(k, _)| k.ends_with('/') && name.starts_with(&***k)).max_by_key(|(k, _)| k.len());
        if let Some((k, v)) = best {
            return Ok(format!("{v}{}", &name[k.len()..]));
        }
        if let Ok(u) = Url::parse(name) {
            return Ok(u.into());
        }
        if name.starts_with(['.', '/']) {
            let b = Url::parse(base).unwrap_or_else(|_| s.page.borrow().base());
            return b.join(name).map(String::from).map_err(|_| fail());
        }
        Err(fail())
    }
}
impl Loader for Modules {
    fn load<'js>(&mut self, ctx: &Ctx<'js>, name: &str, a: Option<ImportAttributes<'js>>) -> Result<Module<'js, Declared>> {
        let s = self.0.upgrade().and_then(|a| a.loading.borrow().upgrade()).ok_or(rquickjs::Error::Unknown)?;
        let Some((code, url)) = s.fetch_text(name) else {
            return Err(Exception::throw_type(ctx, &format!("Failed to fetch module: {name}")));
        };
        let ty = a.and_then(|a| a.get_type().ok().flatten());
        let code = match ty.as_deref() {
            Some("json") => format!("export default JSON.parse({});", serde_json::to_string(&code).unwrap()),
            Some("css") => format!("const s=new CSSStyleSheet();s.replaceSync({});export default s;", serde_json::to_string(&code).unwrap()),
            _ => code,
        };
        let m = Module::declare(ctx.clone(), name, code)?;
        m.meta()?.set("url", url)?;
        Ok(m)
    }
}
