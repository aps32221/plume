//! Frames: every `<iframe>` holds a [`View`] of its own.
//!
//! Documents of the parent's origin share its script engine, so that they can reach each other as the
//! standard asks. All others get an engine of their own: only strings ever pass between the two.
use crate::*;
use plume::css::color::Rgba;
use plume::layout::Rect;
use plume::paint::list::{Bitmap, IRect};
use std::collections::VecDeque;
use std::sync::Arc;
use url::Url;

/// The document a request comes from, when it is not the top one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Initiator {
    pub url: String,
    /// Sandboxed: the document counts as foreign to every site, its own included.
    pub opaque: bool,
}

/// One script engine and what must be known while it runs.
pub(crate) struct Agent {
    pub depth: Cell<u32>,
    pub deadline: Cell<Instant>,
    pub rejected: RefCell<Vec<(Persistent<Value<'static>>, Persistent<Value<'static>>)>>,
    /// Frame numbers of the documents whose script is on the stack.
    pub entered: RefCell<Vec<u32>>,
    /// Whose modules are being loaded.
    pub loading: RefCell<Weak<S>>,
    pub rt: RefCell<Option<Runtime>>,
}
impl Agent {
    pub fn new() -> Rc<Agent> {
        Rc::new(Agent { depth: Cell::new(0), deadline: Cell::new(Instant::now()), rejected: Default::default(), entered: Default::default(), loading: Default::default(), rt: Default::default() })
    }
    /// Any live context of the engine.
    pub fn context(self: &Rc<Agent>, all: &Shared) -> Option<Context> {
        let v: Vec<_> = all.frames.borrow().values().filter_map(Weak::upgrade).collect();
        v.iter().filter(|s| Rc::ptr_eq(&s.agent, self)).find_map(|s| s.js.borrow().as_ref().map(|j| j.ctx.clone()))
    }
}

pub(crate) enum Mail {
    Message { json: String, origin: String, want: String, from: u32 },
    Port { key: u32, side: u8, json: String },
}
/// What all documents of one tab have in common.
pub(crate) struct Shared {
    pub host: Rc<dyn Host>,
    pub next: Cell<u32>,
    /// Which document waits for an answer of the host.
    pub owner: RefCell<FxMap<u32, u32>>,
    pub frames: RefCell<FxMap<u32, Weak<S>>>,
    pub count: Cell<u32>,
    pub mail: RefCell<VecDeque<(u32, Mail)>>,
    /// Message channels whose ends may be in different documents.
    pub chans: RefCell<FxMap<u32, [u32; 2]>>,
    /// The user has silenced the page.
    pub hush: Cell<bool>,
}
impl Shared {
    pub fn new(host: Rc<dyn Host>) -> Rc<Shared> {
        Rc::new(Shared { host, next: Cell::new(0), owner: Default::default(), frames: Default::default(), count: Cell::new(1), mail: Default::default(), chans: Default::default(), hush: Cell::new(false) })
    }
    pub fn at(&self, no: u32) -> Option<Rc<S>> {
        self.frames.borrow().get(&no)?.upgrade()
    }
}

pub(crate) const SCRIPTS: u32 = 1;
pub(crate) const SAME_ORIGIN: u32 = 2;
pub(crate) const FORMS: u32 = 4;
pub(crate) const POPUPS: u32 = 8;
pub(crate) const TOP: u32 = 16;
pub(crate) const MODALS: u32 = 32;
fn sandbox(v: &str) -> u32 {
    v.to_ascii_lowercase().split_ascii_whitespace().fold(0, |f, w| {
        f | match w {
            "allow-scripts" => SCRIPTS,
            "allow-same-origin" => SAME_ORIGIN,
            "allow-forms" => FORMS,
            "allow-popups" => POPUPS,
            "allow-top-navigation" | "allow-top-navigation-by-user-activation" => TOP,
            "allow-modals" => MODALS,
            _ => 0,
        }
    })
}

/// Where a document says it wants to go.
pub(crate) enum Go {
    Url(String, bool),
    Form(Submission),
    Reload,
}

/// The host as seen from inside a frame.
pub(crate) struct FrameHost {
    root: Rc<dyn Host>,
    no: u32,
    info: Initiator,
    /// Addresses of the top document and of this one, for judging whether they belong together.
    top: String,
    key: String,
    rights: u32,
    pub acts: RefCell<Vec<Go>>,
}
impl FrameHost {
    /// Belongs to another site than the page the user is on: gets no lasting storage and no cookies.
    fn third(&self) -> bool {
        self.info.opaque || !self.root.same_site(&self.top, &self.info.url)
    }
    fn first(&self) -> bool {
        !self.info.opaque && origin_of(&self.top) == origin_of(&self.info.url)
    }
}
impl Host for FrameHost {
    fn fetch(&self, id: u32, mut req: NetReq) {
        req.from.get_or_insert_with(|| self.info.clone());
        self.root.fetch(id, req)
    }
    fn fetch_sync(&self, mut req: NetReq) -> Option<NetResp> {
        req.from.get_or_insert_with(|| self.info.clone());
        self.root.fetch_sync(req)
    }
    fn abort(&self, id: u32) {
        self.root.abort(id)
    }
    fn request(&self, r: Request, _: Option<&Initiator>) {
        self.root.request(r, Some(&self.info))
    }
    fn cookie(&self, url: &str) -> String {
        if self.third() { String::new() } else { self.root.cookie(url) }
    }
    fn set_cookie(&self, url: &str, v: &str) {
        if !self.third() {
            self.root.set_cookie(url, v)
        }
    }
    fn storage(&self, session: bool, origin: &str, op: u8, k: &str, v: &str) -> Option<String> {
        if self.third() {
            return self.root.storage(true, &format!("{}^{}^{session}", origin_of(&self.top), self.key), op, k, v);
        }
        self.root.storage(session, origin, op, k, v)
    }
    fn storage_keys(&self, session: bool, origin: &str) -> Vec<String> {
        if self.third() {
            return self.root.storage_keys(true, &format!("{}^{}^{session}", origin_of(&self.top), self.key));
        }
        self.root.storage_keys(session, origin)
    }
    fn same_site(&self, a: &str, b: &str) -> bool {
        self.root.same_site(a, b)
    }
    fn navigate(&self, url: &str, replace: bool) {
        self.acts.borrow_mut().push(Go::Url(url.into(), replace))
    }
    fn submit(&self, s: Submission) {
        if self.rights & FORMS != 0 {
            self.acts.borrow_mut().push(Go::Form(s))
        }
    }
    fn open(&self, url: &str) {
        if self.rights & POPUPS != 0 {
            self.root.open(url)
        }
    }
    fn download(&self, url: &str) {
        if self.rights & POPUPS != 0 {
            self.root.download(url)
        }
    }
    fn reload(&self) {
        self.acts.borrow_mut().push(Go::Reload)
    }
    fn history_go(&self, n: i32) {
        if self.first() {
            self.root.history_go(n)
        }
    }
    fn history_len(&self) -> u32 {
        self.root.history_len()
    }
    /// Only documents of the page's own origin may put up dialogs: others could pass for the page.
    fn dialog(&self, kind: Dialog, msg: &str, default: &str) -> Option<String> {
        if self.first() && self.rights & MODALS != 0 { self.root.dialog(kind, msg, default) } else { None }
    }
    fn log(&self, level: u8, msg: &str) {
        self.root.log(level, msg)
    }
    fn clipboard(&self, s: &str) {
        self.root.clipboard(s)
    }
    fn user_agent(&self) -> String {
        self.root.user_agent()
    }
    fn language(&self) -> String {
        self.root.language()
    }
    fn ws_open(&self, id: u32, url: &str, protocols: Vec<String>, _: Option<&Initiator>) {
        self.root.ws_open(id, url, protocols, Some(&self.info))
    }
    fn ws_send(&self, id: u32, text: Option<String>, data: Option<Vec<u8>>) {
        self.root.ws_send(id, text, data)
    }
    fn ws_close(&self, id: u32, code: u16, reason: &str) {
        self.root.ws_close(id, code, reason)
    }
    fn has_wallet(&self) -> bool {
        self.first() && self.root.has_wallet()
    }
    fn rpc(&self, id: u32, method: &str, params: &str) {
        if self.first() {
            self.root.rpc(id, method, params)
        }
    }
    fn pick(&self, _: u32, select: NodeId) {
        self.root.pick(self.no, select)
    }
    fn choose_file(&self, _: u32, input: NodeId) {
        self.root.choose_file(self.no, input)
    }
    fn waker(&self) -> std::sync::Arc<dyn Fn() + Send + Sync> {
        self.root.waker()
    }
    fn full_screen(&self, on: bool) {
        self.root.full_screen(on)
    }
}

pub(crate) struct Frame {
    pub view: View,
    pub host: Rc<FrameHost>,
    /// The attributes the current content came from.
    src: Option<String>,
    /// The request under way, and the address it began with.
    nav: Option<u32>,
    loaded: bool,
    /// Waiting to come near the visible part of the page.
    lazy: bool,
    pub(crate) painted: Option<(u32, u32, f32)>,
}

pub(crate) fn origin_of(u: &str) -> String {
    Url::parse(u).map_or("null".into(), |u| u.origin().ascii_serialization())
}
/// Like an origin, but opaque ones differ from each other.
pub(crate) fn key_of(u: &Url, no: u32) -> String {
    let o = u.origin().ascii_serialization();
    if o == "null" { format!("null#{no}") } else { o }
}
fn shown(key: &str) -> String {
    if key.starts_with("null") { "null".into() } else { key.into() }
}

/// Whether the response forbids being shown inside `ancestors` (origins, nearest first).
fn refuses(r: &NetResp, ancestors: &[String]) -> bool {
    let own = origin_of(&r.url);
    let csp = r.headers.iter().filter(|h| h.0.eq_ignore_ascii_case("content-security-policy")).flat_map(|h| h.1.split([';', ','])).find_map(|d| {
        let mut w = d.split_ascii_whitespace();
        w.next().filter(|n| n.eq_ignore_ascii_case("frame-ancestors"))?;
        Some(w.map(str::to_ascii_lowercase).collect::<Vec<_>>())
    });
    // `frame-ancestors` replaces the older header.
    if let Some(list) = csp {
        return !ancestors.iter().all(|a| list.iter().any(|s| allows(s, a, &own)));
    }
    let x = r.header("x-frame-options").unwrap_or("").to_ascii_lowercase();
    if x.contains("deny") {
        return true;
    }
    x.contains("sameorigin") && ancestors.iter().any(|a| *a != own)
}
/// A CSP source expression against an origin.
fn allows(s: &str, origin: &str, own: &str) -> bool {
    match s {
        "'none'" => return false,
        "'self'" => return origin == own,
        "*" => return origin.starts_with("http"),
        _ => {}
    }
    let Some((scheme, rest)) = origin.split_once("://") else { return false };
    if let Some(x) = s.strip_suffix(':') {
        return x == scheme;
    }
    let (want, host) = s.split_once("://").map_or((None, s), |(a, b)| (Some(a), b));
    if !want.map_or_else(|| scheme == "https" || own.starts_with("http:"), |w| w == scheme || w == "http" && scheme == "https") {
        return false;
    }
    let host = host.split('/').next().unwrap_or("");
    let (h, port) = host.rsplit_once(':').unwrap_or((host, ""));
    let (oh, oport) = rest.rsplit_once(':').unwrap_or((rest, ""));
    if port != "*" && port != oport && !(oport.is_empty() && matches!((scheme, port), ("https", "443") | ("http", "80"))) {
        return false;
    }
    match h.strip_prefix('*') {
        Some(tail) => oh.ends_with(tail) && oh.len() > tail.len(),
        None => h == oh,
    }
}

enum Body {
    Html(String, &'static str),
    Xml(String, String),
}
impl Body {
    fn of(r: &NetResp) -> Body {
        let ct = r.header("content-type").unwrap_or("").to_ascii_lowercase();
        let ty = ct.split(';').next().unwrap().trim().to_owned();
        let cs = ct.split("charset=").nth(1).map(|c| c.split(';').next().unwrap().trim_matches(['"', '\'', ' ']).to_owned());
        let text = || plume::html::encoding::decode(&r.body, cs.as_deref());
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
        match &*ty {
            "" | "text/html" => {
                let (t, e) = plume::html::encoding::decode_named(&r.body, cs.as_deref());
                Body::Html(t, e)
            }
            "application/xhtml+xml" | "image/svg+xml" | "application/xml" | "text/xml" => Body::Xml(ty.clone(), match std::str::from_utf8(&r.body) {
                // Bytes that are not what the encoding allows end the document, like any other error in XML.
                Err(e) if cs.as_deref().is_none_or(|c| c == "utf-8") && !r.body.starts_with(b"\xff\xfe") && !r.body.starts_with(b"\xfe\xff") && !r.body.windows(9).take(100).any(|w| w.eq_ignore_ascii_case(b"encoding=")) => String::from_utf8_lossy(&r.body[..e.valid_up_to()]).into_owned() + "<",
                _ => text(),
            }),
            t if t.starts_with("image/") => Body::Html(format!("<!doctype html><style>body{{margin:0}}</style><img src=\"{}\">", esc(&r.url)), "UTF-8"),
            t if t.starts_with("text/") || t.contains("json") || t.contains("javascript") => Body::Html(format!("<!doctype html><meta name=color-scheme content='light dark'><pre style='white-space:pre-wrap;word-wrap:break-word'>{}</pre>", esc(&text())), "UTF-8"),
            _ => Body::Html(String::new(), "UTF-8"),
        }
    }
}

impl S {
    pub(crate) fn in_dom(&self, n: NodeId) -> bool {
        self.page.borrow().doc.top(n) == NodeId::DOC
    }
    pub(crate) fn kids(&self) -> Vec<(NodeId, View)> {
        self.frames.borrow().iter().map(|(n, f)| (*n, f.view.clone())).collect()
    }
    /// The document in a frame element, made on the spot when it has none yet.
    pub(crate) fn frame(self: &Rc<S>, n: NodeId) -> Option<View> {
        let is = { let p = self.page.borrow(); p.doc.elem(n).is_some_and(|e| e.is(t::iframe)) };
        if !is || !self.in_dom(n) {
            return None;
        }
        if let Some(f) = self.frames.borrow().iter().find(|f| f.0 == n) {
            return Some(f.1.view.clone());
        }
        // Pages can nest without end.
        if self.shared.frames.borrow().len() > 200 || self.above().len() > 8 {
            return None;
        }
        self.show(n, None, "about:blank".parse().unwrap(), Body::Html(String::new(), "UTF-8"), false);
        self.frames.borrow().iter().find(|f| f.0 == n).map(|f| f.1.view.clone())
    }
    /// This document and those around it, innermost first.
    pub(crate) fn above(self: &Rc<S>) -> Vec<Rc<S>> {
        let mut v = vec![self.clone()];
        while let Some(p) = v[v.len() - 1].up.as_ref().and_then(|u| u.0.upgrade()) {
            v.push(p);
        }
        v
    }
    pub(crate) fn top(self: &Rc<S>) -> Rc<S> {
        self.above().pop().unwrap()
    }
    pub(crate) fn frame_size(&self, n: NodeId) -> (f32, f32) {
        let p = self.page.borrow();
        p.box_of(n).and_then(|b| p.layout.as_ref().map(|l| l.b(b).content_rect())).map_or((0.0, 0.0), |r| (r.w, r.h))
    }
    /// Put a new document into a frame.
    fn show(self: &Rc<S>, n: NodeId, from: Option<&Initiator>, url: Url, body: Body, opaque: bool) {
        let no = self.shared.count.get();
        self.shared.count.set(no + 1);
        let rights = {
            let p = self.page.borrow();
            let own = p.doc.elem(n).and_then(|e| e.attrs.iter().find(|a| a.name.as_str() == "sandbox")).map_or(!0, |a| sandbox(&a.value));
            own & self.rights
        };
        let opaque = opaque || rights & SAME_ORIGIN == 0;
        // Blank and inline documents belong to whoever made them.
        let inherits = url.scheme() == "about" || url.scheme() == "blob";
        let key = if opaque { format!("null#{no}") } else if inherits { self.key.clone() } else { key_of(&url, no) };
        let own_url = if inherits { self.address() } else { url.to_string() };
        let top = self.top();
        let host = Rc::new(FrameHost { root: self.shared.host.clone(), no, info: Initiator { url: own_url, opaque }, top: top.page.borrow().url.to_string(), key: key.clone(), rights, acts: Default::default() });
        let agent = if key == self.key { self.agent.clone() } else { Agent::new() };
        let (w, h) = self.frame_size(n);
        let page = {
            let p = self.page.borrow();
            let mut env = p.env;
            (env.width, env.height) = (w, h);
            let mut c = Page::new(Document::new(), url.clone(), Rc::new(p.fonts.sibling()), env);
            c.base_color = Rgba::TRANSPARENT;
            if url.as_str() == "about:srcdoc" {
                c.fallback_base = Some(p.base());
            }
            c
        };
        let view = View { s: S::make(page, host.clone(), self.scripting && rights & SCRIPTS != 0, no, self.shared.clone(), agent, key, rights, Some((Rc::downgrade(self), n))) };
        self.shared.frames.borrow_mut().insert(no, Rc::downgrade(&view.s));
        view.set_referrer(&from.map_or_else(|| self.address(), |f| f.url.clone()).split('#').next().unwrap_or("").to_owned());
        view.s.hidden.set(self.hidden.get());
        let old = {
            let mut v = self.frames.borrow_mut();
            let at = v.iter().position(|f| f.0 == n);
            let old = at.map(|i| v.remove(i).1);
            let f = Frame { view: view.clone(), host, src: old.as_ref().and_then(|o| o.src.clone()), nav: None, loaded: false, lazy: false, painted: None };
            let at = at.unwrap_or(v.len());
            v.insert(at, (n, f));
            old
        };
        if let Some(o) = old {
            o.view.unload();
            drop(o);
        }
        match body {
            Body::Html(t, e) => {
                view.set_encoding(e);
                view.parse(t)
            }
            Body::Xml(k, t) => view.parse_xml(&t, &k),
        }
        if let Some(f) = url.fragment() {
            view.s.layout();
            view.page_mut().go_to_fragment(f);
        }
    }
    /// The address that stands for this document in requests; blank documents use their parent's.
    fn address(&self) -> String {
        let u = self.page.borrow().url.clone();
        match (u.scheme(), &self.up) {
            ("about", Some((p, _))) => p.upgrade().map_or_else(|| u.to_string(), |p| p.address()),
            _ => u.into(),
        }
    }

    /// Start loading `url` in a frame on behalf of `by`.
    fn send(self: &Rc<S>, n: NodeId, by: Rc<dyn Host>, from: Option<Initiator>, url: &str, post: Option<(Vec<u8>, String)>) {
        let old = self.frames.borrow_mut().iter_mut().find(|f| f.0 == n).and_then(|f| f.1.nav.take());
        if let Some(id) = old {
            self.shared.owner.borrow_mut().remove(&id);
            self.shared.host.abort(id);
        }
        let blank = |s: &Rc<S>| s.show(n, from.as_ref(), "about:blank".parse().unwrap(), Body::Html(String::new(), "UTF-8"), false);
        let Ok(u) = Url::parse(url) else { return blank(self) };
        let plain = |u: &str| u.split('#').next().unwrap_or("").to_owned();
        match u.scheme() {
            "about" => blank(self),
            "javascript" => {}
            "data" => match plume::page::data_url(u.as_str()) {
                Some((body, ct)) => {
                    let r = NetResp { status: 200, url: u.to_string(), headers: vec![("content-type".into(), ct)], body, ..Default::default() };
                    self.show(n, from.as_ref(), u, Body::of(&r), true)
                }
                None => blank(self),
            },
            "blob" => {
                let b = self.blobs.borrow().get(u.as_str()).cloned();
                match b {
                    Some((body, ct)) => {
                        let r = NetResp { status: 200, url: u.to_string(), headers: vec![("content-type".into(), ct)], body, ..Default::default() };
                        self.show(n, from.as_ref(), u, Body::of(&r), false)
                    }
                    None => blank(self),
                }
            }
            // A document inside itself would never end.
            "http" | "https" | "ipfs" | "ipns" | "file" if self.above().iter().filter(|a| plain(a.page.borrow().url.as_str()) == plain(url)).count() < 2 => {
                if u.scheme() == "file" && !self.address().starts_with("file:") {
                    return blank(self);
                }
                let mut q = NetReq::get(url);
                q.mode = "navigate".into();
                if let Some((b, ct)) = post {
                    q.method = "POST".into();
                    q.headers.push(("content-type".into(), ct));
                    q.body = Some(b);
                }
                let id = self.host_id();
                if let Some(f) = self.frames.borrow_mut().iter_mut().find(|f| f.0 == n) {
                    f.1.nav = Some(id);
                    f.1.loaded = false;
                }
                by.fetch(id, q);
            }
            _ => blank(self),
        }
    }
    /// The answer to a frame's navigation.
    pub(crate) fn frame_done(self: &Rc<S>, id: u32, r: Result<NetResp, String>) -> Option<Result<NetResp, String>> {
        let n = self.frames.borrow().iter().find(|f| f.1.nav == Some(id)).map(|f| f.0);
        let Some(n) = n else { return Some(r) };
        let ok = r.ok().filter(|r| {
            let no = refuses(r, &self.above().iter().map(|a| shown(&a.key)).collect::<Vec<_>>());
            if no {
                self.host.log(3, &format!("{} refuses to be shown in a frame", r.url));
            }
            !no
        });
        match ok {
            Some(r) if r.status != 204 => {
                let u = Url::parse(&r.url).unwrap_or_else(|_| "about:blank".parse().unwrap());
                self.show(n, None, u, Body::of(&r), false)
            }
            // The error stays foreign to the page: it must not learn more than that loading ended.
            _ => self.show(n, None, "data:,".parse().unwrap(), Body::Html(String::new(), "UTF-8"), true),
        }
        None
    }

    /// Follow a link or script to the frame it names.
    pub(crate) fn go(self: &Rc<S>, target: &str, g: Go) {
        let to = |h: &Rc<dyn Host>, g: Go| match g {
            Go::Url(u, r) => h.navigate(&u, r),
            Go::Form(s) => h.submit(s),
            Go::Reload => h.reload(),
        };
        let top = self.top();
        match target.to_ascii_lowercase().as_str() {
            "" | "_self" => to(&self.host, g),
            "_top" | "_parent" => {
                let p = if target.eq_ignore_ascii_case("_top") { top } else { self.up.as_ref().and_then(|u| u.0.upgrade()).unwrap_or_else(|| self.clone()) };
                self.steer(&p, g)
            }
            "_blank" => match g {
                Go::Url(u, _) => self.host.open(&u),
                g => to(&self.host, g),
            },
            _ => match self.named(&top, target) {
                Some(f) => self.steer(&f, g),
                None => match g {
                    Go::Url(u, _) => self.host.open(&u),
                    g => to(&self.host, g),
                },
            },
        }
    }
    fn named(&self, at: &Rc<S>, name: &str) -> Option<Rc<S>> {
        let hit = at.frames.borrow().iter().find(|(n, _)| at.page.borrow().doc.attr(*n, t::name) == Some(name)).map(|f| f.1.view.s.clone());
        hit.or_else(|| at.kids().iter().find_map(|(_, v)| self.named(&v.s, name)))
    }
    /// Make another document navigate, if this one may.
    pub(crate) fn steer(self: &Rc<S>, to: &Rc<S>, g: Go) {
        let own = to.above().iter().any(|a| Rc::ptr_eq(a, self)) || to.key == self.key;
        if to.up.is_none() && !Rc::ptr_eq(to, self) {
            // Leaving the page takes a recent action of the user inside the frame.
            let fresh = self.pressed.get().is_some_and(|t| t.elapsed() < Duration::from_secs(5));
            if self.rights & TOP == 0 || to.key != self.key && !fresh {
                return self.host.log(3, "The frame may not navigate the page");
            }
        } else if !own && !to.above().iter().any(|a| a.key == self.key) {
            return self.host.log(3, "The frame may not navigate the other one");
        }
        match g {
            Go::Url(u, r) => to.host.navigate(&u, r),
            Go::Form(s) => to.host.submit(s),
            Go::Reload => to.host.reload(),
        }
    }

    pub(crate) fn post(&self, to: u32, json: String, want: String, from: u32) {
        // `/` stands for the sender's own origin.
        let want = match &*want {
            "*" => want,
            "/" => self.key.clone(),
            w => origin_of(w),
        };
        self.shared.mail.borrow_mut().push_back((to, Mail::Message { json, origin: shown(&self.key), want, from }));
    }
    pub(crate) fn same(self: &Rc<S>, o: &Rc<S>) -> bool {
        Rc::ptr_eq(&self.agent, &o.agent) && self.key == o.key
    }
}

impl View {
    /// Create, load and drop frames to match the document.
    pub(crate) fn tend(&self) {
        let s = &self.s;
        if let Some(h) = s.rewrite.borrow_mut().take() {
            s.rewrite(h);
        }
        let (framed, ver) = { let p = s.page.borrow(); (p.doc.framed, p.doc.version) };
        if !framed {
            return;
        }
        if s.scanned.replace(Some(ver)) != Some(ver) {
            let p = s.page.borrow();
            *s.holes.borrow_mut() = p.doc.descendants(NodeId::DOC).filter(|&n| p.doc.elem(n).is_some_and(|e| e.is(t::iframe))).collect();
        }
        let holes = s.holes.borrow().clone();
        let gone: Vec<Frame> = {
            let mut v = s.frames.borrow_mut();
            let mut out = vec![];
            let mut i = 0;
            while i < v.len() {
                if holes.contains(&v[i].0) { i += 1 } else { out.push(v.remove(i).1) }
            }
            out
        };
        for f in &gone {
            f.view.unload();
        }
        drop(gone);
        for n in holes {
            if s.frame(n).is_none() {
                continue;
            }
            let (want, inline, lazy) = {
                let p = s.page.borrow();
                let inline = p.doc.elem(n).and_then(|e| e.attrs.iter().find(|a| a.name.as_str() == "srcdoc").map(|a| a.value.to_string()));
                let src = p.doc.attr(n, t::src).unwrap_or("").trim().to_owned();
                (inline.as_ref().map_or_else(|| src.clone(), |d| format!("\u{1}{d}")), inline, p.doc.elem(n).is_some_and(|e| e.attrs.iter().any(|a| a.name.as_str() == "loading" && a.value.eq_ignore_ascii_case("lazy"))))
            };
            let (stale, first) = {
                let mut v = s.frames.borrow_mut();
                let f = &mut v.iter_mut().find(|f| f.0 == n).unwrap().1;
                f.lazy = false;
                (f.src.as_ref() != Some(&want), f.src.is_none())
            };
            if stale {
                let far = lazy && first && {
                    let p = s.page.borrow();
                    p.client_rect(n).is_none_or(|r| r.y > p.env.height * 2.0 || r.bottom() < -p.env.height)
                };
                let empty = want.is_empty() || want == "about:blank";
                if let Some(f) = s.frames.borrow_mut().iter_mut().find(|f| f.0 == n) {
                    f.1.lazy = far;
                    if !far {
                        f.1.src = Some(want.clone());
                    }
                }
                if far {
                    continue;
                }
                let base = s.page.borrow().base();
                if let Some(d) = inline {
                    s.show(n, None, "about:srcdoc".parse().unwrap(), Body::Html(d, "UTF-8"), false);
                } else if !(empty && first) {
                    match base.join(&want) {
                        Ok(u) if u.scheme() == "javascript" => {}
                        Ok(u) => s.send(n, s.host.clone(), None, u.as_str(), None),
                        Err(_) => s.send(n, s.host.clone(), None, "about:blank", None),
                    }
                }
            }
            let host = s.frames.borrow().iter().find(|f| f.0 == n).map(|f| f.1.host.clone());
            let acts = host.as_ref().map_or(vec![], |h| std::mem::take(&mut *h.acts.borrow_mut()));
            for a in acts {
                let (h, v) = (host.clone().unwrap(), s.frame(n));
                let (now, Some(v)) = (v.as_ref().map_or(String::new(), |v| v.page().url.to_string()), v) else { continue };
                let cut = |u: &str| u.split('#').next().unwrap_or("").to_owned();
                match a {
                    Go::Url(u, _) if u.contains('#') && cut(&u) == cut(&now) => {
                        if let Ok(x) = Url::parse(&u) {
                            let f = x.fragment().unwrap_or("").to_owned();
                            {
                                let mut p = v.page_mut();
                                p.url = x;
                                p.retarget();
                                p.invalidate();
                                p.go_to_fragment(&f);
                            }
                            v.s.repaint.set(true);
                            v.pop_state("null", &now, false);
                        }
                    }
                    Go::Url(u, _) => s.send(n, h.clone(), Some(h.info.clone()), &u, None),
                    Go::Form(f) => s.send(n, h.clone(), Some(h.info.clone()), f.url.as_str(), f.post),
                    Go::Reload if now.starts_with("http") || now.starts_with("file:") => s.send(n, h.clone(), Some(h.info.clone()), &now, None),
                    Go::Reload => {}
                }
            }
            let Some(v) = s.frame(n) else { continue };
            v.settle();
            let done = v.complete() && {
                let mut f = s.frames.borrow_mut();
                let f = &mut f.iter_mut().find(|f| f.0 == n).unwrap().1;
                f.nav.is_none() && !std::mem::replace(&mut f.loaded, true)
            };
            if done {
                s.event(Some(n), "Event", "load", false, false, &[]);
            }
        }
    }
    pub(crate) fn frames_ready(&self) -> bool {
        self.s.frames.borrow().iter().all(|f| f.1.loaded || f.1.lazy)
    }
    /// Deliver messages between documents.
    pub(crate) fn mail(&self) {
        let v = std::mem::take(&mut *self.s.shared.mail.borrow_mut());
        for (no, m) in v {
            let no = match &m {
                Mail::Port { key, side, .. } => self.s.shared.chans.borrow().get(key).map_or(u32::MAX, |c| c[*side as usize & 1]),
                _ => no,
            };
            let Some(s) = self.s.shared.at(no) else { continue };
            match m {
                Mail::Message { json, origin, want, from } => {
                    if (want == "*" || want == s.key) && s.js.borrow().is_some() {
                        s.call::<()>("mail", |_, a| push!(a, json, origin, from), 3);
                    }
                }
                Mail::Port { key, side, json } => drop(s.call::<()>("portMail", |_, a| push!(a, key, side, json), 3)),
            }
        }
    }

    /// Give frames the size of their boxes.
    pub(crate) fn fit_frames(&self) {
        for (n, v) in self.s.kids() {
            let (w, h) = self.s.frame_size(n);
            let env = self.s.page.borrow().env;
            let resized = {
                let mut p = v.page_mut();
                let was = (p.env.width, p.env.height, p.env.dppx);
                p.env.dppx = env.dppx;
                p.set_dark(env.dark);
                p.resize(w, h);
                was != (w, h, env.dppx)
            };
            if resized {
                v.view_changed(true);
            }
            v.update();
        }
    }
    fn on_screen(&self, n: NodeId) -> Option<Rect> {
        let p = self.s.page.borrow();
        p.client_rect(n).filter(|r| r.w > 0.0 && r.h > 0.0 && r.bottom() > 0.0 && r.right() > 0.0 && r.y < p.env.height && r.x < p.env.width)
    }
    /// Something in a visible frame has changed since it was painted.
    pub(crate) fn stale_frames(&self) -> bool {
        self.s.kids().iter().any(|(n, v)| (v.s.repaint.get() || v.page().unpainted || v.stale_frames()) && self.on_screen(*n).is_some())
    }
    fn paint_frames(&self, scale: f32) {
        for (n, v) in self.s.kids() {
            if self.on_screen(n).is_none() {
                continue;
            }
            let (w, h) = self.s.frame_size(n);
            let (pw, ph) = ((w * scale).round() as u32, (h * scale).round() as u32);
            if pw == 0 || ph == 0 || pw > 16384 || ph > 16384 {
                continue;
            }
            let same = self.s.frames.borrow().iter().any(|f| f.0 == n && f.1.painted == Some((pw, ph, scale)));
            let stale = v.stale_frames();
            if !v.take_repaint() && !stale && same {
                continue;
            }
            let mut px = vec![0u32; (pw * ph) as usize];
            v.render(&mut px, IRect::new(0, 0, pw as i32, ph as i32), pw as usize, scale);
            let opaque = px.iter().all(|p| p >> 24 == 255);
            self.s.page.borrow().images.frames.borrow_mut().insert(n, Arc::new(Bitmap { w: pw, h: ph, px: px.into_boxed_slice(), opaque }));
            if let Some(f) = self.s.frames.borrow_mut().iter_mut().find(|f| f.0 == n) {
                f.1.painted = Some((pw, ph, scale));
            }
        }
    }
    /// Paint the page with its frames. See [`Page::render`].
    pub fn render(&self, px: &mut [u32], area: IRect, stride: usize, scale: f32) {
        self.pictures(scale);
        self.paint_frames(scale);
        self.s.page.borrow_mut().render(px, area, stride, scale);
    }

    /// The frame at a point, and the point in its own coordinates.
    pub(crate) fn inner(&self, x: f32, y: f32, held: bool) -> Option<(NodeId, View, f32, f32)> {
        if self.s.frames.borrow().is_empty() {
            return None;
        }
        self.s.layout();
        let cap = self.s.input.borrow().capture.filter(|_| held);
        let n = cap.or_else(|| self.s.page.borrow().hit(x, y))?;
        let v = self.s.frames.borrow().iter().find(|f| f.0 == n)?.1.view.clone();
        let (x, y) = {
            let p = self.s.page.borrow();
            let b = p.box_of(n)?;
            let c = p.layout.as_ref()?.b(b).content_rect();
            let q = p.place(b, false).0.invert()?.pt(x, y);
            (q.0 - c.x, q.1 - c.y)
        };
        Some((n, v, x, y))
    }
    /// The frame that has the keyboard.
    pub(crate) fn focused(&self) -> Option<View> {
        let f = self.s.page.borrow().state.focus?;
        self.s.frames.borrow().iter().find(|x| x.0 == f).map(|f| f.1.view.clone())
    }
    /// The innermost document that has the keyboard.
    pub fn active(&self) -> View {
        self.focused().map_or_else(|| self.clone(), |v| v.active())
    }
    /// A document of this tab by number; 0 is the page itself.
    pub fn document(&self, no: u32) -> Option<View> {
        self.s.shared.at(no).map(|s| View { s })
    }
    pub fn number(&self) -> u32 {
        self.s.no
    }
    pub fn frame_in(&self, n: NodeId) -> Option<View> {
        self.s.frames.borrow().iter().find(|f| f.0 == n).map(|f| f.1.view.clone())
    }
    /// A rectangle of this document in the coordinates of the page the user sees.
    pub fn to_page(&self, r: Rect) -> Rect {
        let Some((p, n)) = self.s.up.as_ref().and_then(|(p, n)| Some((p.upgrade()?, *n))) else { return r };
        let q = {
            let pg = p.page.borrow();
            let Some((b, l)) = pg.box_of(n).zip(pg.layout.as_ref()) else { return r };
            let c = l.b(b).content_rect();
            pg.place(b, false).0.bounds(&r.offset(c.x, c.y))
        };
        View { s: p }.to_page(q)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn who_may_embed() {
        let r = |h: &[(&str, &str)]| NetResp { url: "https://a.example/x".into(), headers: h.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), ..Default::default() };
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(!refuses(&r(&[]), &a(&["https://b.example"])));
        assert!(refuses(&r(&[("X-Frame-Options", "DENY")]), &a(&["https://a.example"])));
        assert!(refuses(&r(&[("x-frame-options", "SAMEORIGIN")]), &a(&["https://b.example"])));
        assert!(refuses(&r(&[("x-frame-options", "SAMEORIGIN")]), &a(&["https://a.example", "https://b.example"])));
        assert!(!refuses(&r(&[("x-frame-options", "SAMEORIGIN")]), &a(&["https://a.example"])));
        let c = |v| r(&[("content-security-policy", v), ("x-frame-options", "DENY")]);
        assert!(refuses(&c("default-src *; frame-ancestors 'none'"), &a(&["https://a.example"])));
        assert!(!refuses(&c("frame-ancestors 'self' https://*.b.example"), &a(&["https://x.b.example", "https://a.example"])));
        assert!(refuses(&c("frame-ancestors https://*.b.example"), &a(&["https://b.example"])));
        assert!(refuses(&c("frame-ancestors b.example"), &a(&["http://b.example"])));
        assert!(refuses(&c("frame-ancestors b.example:8443"), &a(&["https://b.example"])));
        assert!(refuses(&c("frame-ancestors *"), &a(&["null"])));
    }
}
