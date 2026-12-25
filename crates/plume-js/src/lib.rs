//! A live page: Plume's document and layout plus JavaScript, WebAssembly and user input.
//! All I/O goes through [`Host`].
/// Append call arguments.
macro_rules! push {
    ($a:ident, $($x:expr),*) => {{
        $($a.push_arg($x)?;)*
        Ok::<(), rquickjs::Error>(())
    }};
}
mod bind;
mod frames;
mod input;
mod media;
mod wasm;

pub use bind::inner_text;
pub use frames::Initiator;
use frames::{Agent, Frame, Go, Shared};
pub use input::{Cursor, Key, Mods, MouseButton, Target};
use plume::atom::{t, Atom, FxMap, FxSet};
use plume::dom::*;
use plume::forms::{Action, Submission};
use plume::html::tree::{Parser, Step};
use plume::page::{Page, Request, Response};
use rquickjs::{CatchResultExt, Context, Ctx, Function, Object, Persistent, Runtime, Value};
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct NetReq {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    /// Fetch mode: "cors", "no-cors", "same-origin" or "navigate".
    pub mode: String,
    pub credentials: String,
    pub redirect: String,
    /// The frame that asks; none for the page itself.
    pub from: Option<Initiator>,
}
impl NetReq {
    pub fn get(url: &str) -> NetReq {
        NetReq { url: url.into(), method: "GET".into(), mode: "no-cors".into(), credentials: "include".into(), redirect: "follow".into(), ..Default::default() }
    }
}
#[derive(Clone, Debug, Default)]
pub struct NetResp {
    pub status: u16,
    pub status_text: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Cross-origin without permission to read.
    pub opaque: bool,
}
impl NetResp {
    pub fn header(&self, k: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0.eq_ignore_ascii_case(k)).map(|h| &*h.1)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dialog {
    Alert,
    Confirm,
    Prompt,
}

/// What a page needs from the program around it. Everything has a harmless default.
#[allow(unused_variables)]
pub trait Host {
    /// Start a request; the answer comes back through [`View::net_done`].
    fn fetch(&self, id: u32, req: NetReq) {}
    fn fetch_sync(&self, req: NetReq) -> Option<NetResp> {
        None
    }
    fn abort(&self, id: u32) {}
    /// Page resources (style sheets, images, fonts), answered with [`View::deliver`].
    fn request(&self, r: Request, from: Option<&Initiator>) {}
    /// Whether two addresses belong to one site. Frames of other sites get no cookies and no lasting storage.
    fn same_site(&self, a: &str, b: &str) -> bool {
        frames::origin_of(a) == frames::origin_of(b)
    }
    fn cookie(&self, url: &str) -> String {
        String::new()
    }
    fn set_cookie(&self, url: &str, v: &str) {}
    /// `op`: 0 get, 1 set, 2 remove, 3 clear. Returns the value for get, and "!" when over quota.
    fn storage(&self, session: bool, origin: &str, op: u8, k: &str, v: &str) -> Option<String> {
        None
    }
    fn storage_keys(&self, session: bool, origin: &str) -> Vec<String> {
        vec![]
    }
    fn navigate(&self, url: &str, replace: bool) {}
    fn submit(&self, s: Submission) {}
    fn open(&self, url: &str) {}
    fn download(&self, url: &str) {}
    fn reload(&self) {}
    fn close(&self) {}
    fn history_go(&self, n: i32) {}
    fn history_len(&self) -> u32 {
        1
    }
    fn push_state(&self, url: &str, state: &str, replace: bool) {}
    fn dialog(&self, kind: Dialog, msg: &str, default: &str) -> Option<String> {
        None
    }
    /// Level: 0 debug, 1 log, 2 warning, 3 error.
    fn log(&self, level: u8, msg: &str) {}
    fn clipboard(&self, s: &str) {}
    fn user_agent(&self) -> String {
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Plume/0.1".into()
    }
    fn language(&self) -> String {
        "zh-TW".into()
    }
    fn ws_open(&self, id: u32, url: &str, protocols: Vec<String>, from: Option<&Initiator>) {}
    fn ws_send(&self, id: u32, text: Option<String>, data: Option<Vec<u8>>) {}
    fn ws_close(&self, id: u32, code: u16, reason: &str) {}
    fn has_wallet(&self) -> bool {
        false
    }
    /// A wallet request, answered with [`View::rpc_done`].
    fn rpc(&self, id: u32, method: &str, params: &str) {}
    /// Show the options of a `<select>` of the numbered document; answer with [`View::pick`] on it.
    fn pick(&self, document: u32, select: NodeId) {}
    fn choose_file(&self, document: u32, input: NodeId) {}
    /// Called from other threads when [`View::media`] should be.
    fn waker(&self) -> std::sync::Arc<dyn Fn() + Send + Sync> {
        std::sync::Arc::new(|| {})
    }
    /// Fill the screen with the page, or stop; answered with [`View::set_full`].
    fn full_screen(&self, on: bool) {}
}

struct Js {
    x: Persistent<Object<'static>>,
    ctx: Context,
}
struct ScriptLoad {
    id: u32,
    ordered: bool,
    done: Option<Option<(String, String)>>,
    f: Persistent<Function<'static>>,
}

pub(crate) struct S {
    pub page: RefCell<Page>,
    pub host: Rc<dyn Host>,
    js: RefCell<Option<Js>>,
    start: Instant,
    origin: f64,
    skew: Cell<f64>,
    timers: RefCell<Vec<(Instant, u32)>>,
    want_frame: Cell<bool>,
    written: RefCell<Option<String>>,
    started: RefCell<FxSet<NodeId>>,
    loads: RefCell<Vec<ScriptLoad>>,
    flush: RefCell<Option<Persistent<Function<'static>>>>,
    imports: RefCell<FxMap<String, String>>,
    blobs: RefCell<FxMap<String, (Vec<u8>, String)>>,
    pub referrer: RefCell<String>,
    pub hidden: Cell<bool>,
    /// 0 parsing, 1 parsed, 2 loaded.
    state: Cell<u8>,
    selectors: RefCell<FxMap<String, Rc<Vec<plume::css::selector::Selector>>>>,
    /// Detached trees that may be released.
    loose: RefCell<FxSet<NodeId>>,
    /// Undo information of clicks being dispatched by script.
    pre: RefCell<Vec<Vec<(NodeId, bool)>>>,
    scrolled: RefCell<FxSet<NodeId>>,
    /// Document version at the last scan, and names already exposed as globals.
    named: (Cell<u32>, RefCell<FxSet<Atom>>),
    /// `data:` and `blob:` scripts waiting to run.
    soon: RefCell<Vec<(u32, String)>>,
    /// Pixels changed without a style or layout change.
    pub repaint: Cell<bool>,
    async_ids: RefCell<Vec<(u32, NodeId)>>,
    wasm: wasm::Wasm,
    pub input: RefCell<input::State>,
    /// Allow script to run at all.
    pub scripting: bool,
    pub no: u32,
    shared: Rc<Shared>,
    agent: Rc<Agent>,
    /// Origin; unique when opaque.
    key: String,
    rights: u32,
    up: Option<(Weak<S>, NodeId)>,
    frames: RefCell<Vec<(NodeId, Frame)>>,
    /// Frame elements, and the document version they were found in.
    holes: RefCell<Vec<NodeId>>,
    scanned: Cell<Option<u32>>,
    /// `document.write` after loading: the new document so far.
    rewrite: RefCell<Option<String>>,
    /// Type and encoding the document was served with.
    pub kind: RefCell<(String, String)>,
    /// Last press of a key or button.
    pressed: Cell<Option<Instant>>,
    /// The user has done something here.
    touched: Cell<bool>,
    media: RefCell<FxMap<NodeId, media::Media>>,
    media_loads: RefCell<FxMap<u32, NodeId>>,
    /// Media elements in the document, and the version they were found in.
    players: (Cell<u32>, RefCell<Vec<i32>>),
}

/// Values passed as event fields.
#[derive(Clone, Copy)]
pub enum V<'a> {
    N(f64),
    B(bool),
    S(&'a str),
    El(Option<NodeId>),
}

/// A page on screen (or not), driven by its host's event loop.
#[derive(Clone)]
pub struct View {
    pub(crate) s: Rc<S>,
}

const PRELUDE: [(&str, &str); 3] = [("plume:dom", include_str!("js/dom.js")), ("plume:web", include_str!("js/web.js")), ("plume:media", include_str!("js/media.js"))];

impl S {
    fn new_id(&self) -> u32 {
        self.shared.next.set(self.shared.next.get() + 1);
        self.shared.next.get()
    }
    /// A number for something the host will answer.
    fn host_id(&self) -> u32 {
        let id = self.new_id();
        if self.no > 0 {
            self.shared.owner.borrow_mut().insert(id, self.no);
        }
        id
    }
    /// Run `f` with the script context, whether or not script is already on the stack.
    fn with<R>(&self, f: impl for<'js> FnOnce(Ctx<'js>, Object<'js>) -> R) -> Option<R> {
        let (raw, x) = {
            let j = self.js.borrow();
            let j = j.as_ref()?;
            (j.ctx.clone(), j.x.clone())
        };
        let g = self.agent.clone();
        let nested = g.depth.get() > 0;
        if !nested {
            g.deadline.set(Instant::now() + Duration::from_secs(20));
        }
        g.depth.set(g.depth.get() + 1);
        g.entered.borrow_mut().push(self.no);
        let r = if nested {
            // SAFETY: the runtime is locked further down this thread's stack, and stays so until we return.
            let ctx = unsafe { Ctx::from_raw(raw.as_raw()) };
            x.restore(&ctx).ok().map(|x| f(ctx.clone(), x))
        } else {
            raw.with(|ctx| x.restore(&ctx).ok().map(|x| f(ctx.clone(), x)))
        };
        g.entered.borrow_mut().pop();
        g.depth.set(g.depth.get() - 1);
        if !nested {
            self.pump();
        }
        r
    }
    /// Run promise jobs until none are left.
    fn pump(&self) {
        let g = self.agent.clone();
        let Some((rt, raw)) = g.rt.borrow().clone().zip(self.js.borrow().as_ref().map(|j| j.ctx.clone())) else { return };
        g.depth.set(1);
        g.entered.borrow_mut().push(self.no);
        while rt.is_job_pending() && Instant::now() < g.deadline.get() {
            raw.with(|ctx| {
                let _ = ctx.drain_jobs();
            });
        }
        g.entered.borrow_mut().pop();
        g.depth.set(0);
        let bad = std::mem::take(&mut *g.rejected.borrow_mut());
        if !bad.is_empty() {
            self.with(|ctx, x| {
                for (p, r) in bad {
                    if let (Ok(p), Ok(r), Ok(f)) = (p.restore(&ctx), r.restore(&ctx), x.get::<_, Function>("rejected")) {
                        let _ = f.call::<_, ()>((p, r));
                    }
                }
            });
        }
    }
    /// Call an entry point of the prelude, logging what it throws.
    fn call<R: for<'js> rquickjs::FromJs<'js> + 'static>(&self, name: &str, args: impl for<'js> FnOnce(&Ctx<'js>, &mut rquickjs::function::Args<'js>) -> rquickjs::Result<()>, n: usize) -> Option<R> {
        self.with(|ctx, x| {
            let r = (|| {
                let f: Function = x.get(name)?;
                let mut a = rquickjs::function::Args::new(ctx.clone(), n);
                args(&ctx, &mut a)?;
                f.call_arg::<R>(a)
            })();
            match r.catch(&ctx) {
                Ok(v) => Some(v),
                Err(e) => {
                    self.host.log(3, &format!("{e}"));
                    None
                }
            }
        })
        .flatten()
    }
    /// Dispatch an event; false when a listener cancelled it.
    pub fn event(&self, target: Option<NodeId>, class: &str, ty: &str, bubbles: bool, cancelable: bool, props: &[(&str, V)]) -> bool {
        if self.js.borrow().is_none() || !self.wants(ty) {
            return true;
        }
        self.call::<bool>(
            "dispatch",
            |ctx, a| {
                let o = Object::new(ctx.clone())?;
                o.set("bubbles", bubbles)?;
                o.set("cancelable", cancelable)?;
                o.set("composed", true)?;
                let wrap: Function = self.x(ctx)?.get("wrap")?;
                for (k, v) in props {
                    match v {
                        V::N(n) => o.set(*k, *n)?,
                        V::B(b) => o.set(*k, *b)?,
                        V::S(s) => o.set(*k, *s)?,
                        V::El(n) => o.set(*k, wrap.call::<_, Value>((n.map_or(-1, |n| n.0 as i32),))?)?,
                    }
                }
                push!(a, target.map_or(-1, |n| n.0 as i32), class, ty, o)
            },
            4,
        )
        .unwrap_or(true)
    }
    fn x<'js>(&self, ctx: &Ctx<'js>) -> rquickjs::Result<Object<'js>> {
        let x = self.js.borrow().as_ref().map(|j| j.x.clone());
        x.ok_or(rquickjs::Error::Unknown)?.restore(ctx)
    }
    pub fn wants(&self, ty: &str) -> bool {
        self.call::<bool>("wants", |_, a| a.push_arg(ty), 1).unwrap_or(false)
    }
    fn simple(&self, target: Option<NodeId>, ty: &str) {
        self.event(target, "Event", ty, matches!(ty, "input" | "change" | "submit" | "reset"), false, &[]);
    }

    /// Carry out what a click (real or synthetic) does by default.
    pub fn activate(self: &Rc<S>, n: NodeId, pre: &[(NodeId, bool)]) {
        let a = self.page.borrow_mut().action(n, pre);
        self.perform(a);
    }
    pub fn perform(self: &Rc<S>, a: Action) {
        match a {
            Action::None => {}
            Action::Navigate(u, target, dl) => {
                if let Some(code) = u.strip_prefix("javascript:") {
                    let code = plume::page::percent(code);
                    self.with(|ctx, _| {
                        let r: rquickjs::Result<Value> = ctx.eval(code);
                        if let Err(e) = r.catch(&ctx) {
                            self.host.log(3, &format!("{e}"));
                        }
                    });
                } else if dl {
                    self.host.download(&u);
                } else {
                    self.go(&target, Go::Url(u, false));
                }
            }
            Action::Submit(f, by) => self.submit(f, by),
            Action::Reset(f) => {
                if self.event(Some(f), "Event", "reset", true, true, &[]) {
                    let mut p = self.page.borrow_mut();
                    let v: Vec<NodeId> = p.doc.descendants(NodeId::DOC).filter(|&n| p.form_of(n) == Some(f)).collect();
                    for n in v {
                        p.reset_value(n);
                    }
                }
            }
            Action::Click(n) => {
                if self.page.borrow().focusable(n) {
                    self.focus(Some(n));
                }
                self.click(n, 0.0, 0.0, Mods::default(), 1);
            }
            Action::Changed(n) => {
                self.simple(Some(n), "input");
                self.simple(Some(n), "change");
            }
            Action::Pick(n) => self.host.pick(self.no, n),
            Action::File(n) => self.host.choose_file(self.no, n),
            Action::Toggle(d) => {
                self.page.borrow_mut().toggle_details(d);
                self.simple(Some(d), "toggle");
            }
        }
    }
    /// Validate, fire `submit` and send a form.
    pub fn submit(self: &Rc<S>, f: NodeId, by: Option<NodeId>) {
        let bad = self.page.borrow().first_invalid(f);
        if let Some(n) = bad {
            self.simple(Some(n), "invalid");
            self.focus(Some(n));
            return;
        }
        if self.event(Some(f), "SubmitEvent", "submit", true, true, &[("submitter", V::El(by))]) {
            self.send_form(f, by);
        }
    }
    fn send_form(self: &Rc<S>, f: NodeId, by: Option<NodeId>) {
        let s = self.page.borrow().submission(f, by);
        if let Some(mut s) = s {
            // File contents live on the script side.
            if s.post.as_ref().is_some_and(|p| p.1.starts_with("multipart")) && self.js.borrow().is_some() {
                let r = self.call::<bind::Body>("formBody", |_, a| push!(a, f.0 as i32, by.map_or(-1, |n| n.0 as i32), true), 3).map(|b| (b.0, b.1));
                s.post = r.or(s.post);
            }
            let to = s.target.clone();
            self.go(&to, Go::Form(s));
        }
    }
    pub fn focus(self: &Rc<S>, n: Option<NodeId>) {
        if self.page.borrow().state.focus == n {
            return;
        }
        self.page.borrow_mut().set_focus(n);
        if self.js.borrow().is_some() {
            self.call::<()>("hostFocus", |_, a| a.push_arg(n.map_or(-1, |n| n.0 as i32)), 1);
        }
    }
    pub fn click(self: &Rc<S>, n: NodeId, x: f32, y: f32, m: Mods, detail: u32) -> bool {
        let pre = self.page.borrow_mut().pre_click(n);
        if self.page.borrow().activation_target(n).is_some_and(|a| self.page.borrow().disabled(a)) {
            return false;
        }
        let ok = self.event(Some(n), "PointerEvent", "click", true, true, &[("clientX", V::N(x as f64)), ("clientY", V::N(y as f64)), ("detail", V::N(detail as f64)), ("ctrlKey", V::B(m.ctrl)), ("shiftKey", V::B(m.shift)), ("altKey", V::B(m.alt)), ("metaKey", V::B(m.meta))]);
        if ok {
            if m.ctrl {
                let a = self.page.borrow_mut().action(n, &pre);
                if let Action::Navigate(u, _, false) = &a {
                    self.host.open(u);
                    return true;
                }
                self.perform(a);
            } else {
                self.activate(n, &pre);
            }
        } else {
            let mut p = self.page.borrow_mut();
            for (n, v) in pre {
                p.set_checked(n, v);
            }
        }
        ok
    }

    fn boot(self: &Rc<S>) -> bool {
        self.js.borrow().is_some() && self.scripting || self.scripting && self.start_js()
    }
    fn engine(self: &Rc<S>) -> Option<Runtime> {
        if let Some(rt) = &*self.agent.rt.borrow() {
            return Some(rt.clone());
        }
        let rt = Runtime::new().ok()?;
        rt.set_max_stack_size(8 << 20);
        rt.set_memory_limit(1 << 30);
        rt.set_gc_threshold(4 << 20);
        let w = Rc::downgrade(&self.agent);
        let w2 = w.clone();
        rt.set_interrupt_handler(Some(Box::new(move || w2.upgrade().is_some_and(|s| Instant::now() > s.deadline.get()))));
        let w3 = w.clone();
        rt.set_host_promise_rejection_tracker(Some(Box::new(move |ctx, p, r, handled| {
            let Some(s) = w3.upgrade() else { return };
            let mut v = s.rejected.borrow_mut();
            if handled {
                v.retain(|(q, _)| q.clone().restore(&ctx).map_or(true, |q| q != p));
            } else if v.len() < 100 {
                v.push((Persistent::save(&ctx, p), Persistent::save(&ctx, r)));
            }
        })));
        rt.set_loader(bind::Modules(w.clone()), bind::Modules(w.clone()));
        *self.agent.rt.borrow_mut() = Some(rt.clone());
        Some(rt)
    }
    /// Set up the script side of the document. Documents without script need it too when their
    /// neighbours look inside.
    fn start_js(self: &Rc<S>) -> bool {
        if self.js.borrow().is_some() {
            return true;
        }
        let Some(rt) = self.engine() else { return false };
        *self.agent.loading.borrow_mut() = Rc::downgrade(self);
        let nested = self.agent.depth.get() > 0;
        let ctx = if nested {
            // SAFETY: the engine is locked further down this thread's stack; the new context is ours to own.
            let any = self.agent.context(&self.shared);
            any.and_then(|c| unsafe {
                let raw = rquickjs::qjs::JS_NewContext(rquickjs::qjs::JS_GetRuntime(c.as_raw().as_ptr()));
                std::ptr::NonNull::new(raw).map(|p| Context::from_raw(p, rt.clone()))
            })
        } else {
            Context::full(&rt).ok()
        };
        let Some(ctx) = ctx else { return false };
        if !nested {
            self.agent.deadline.set(Instant::now() + Duration::from_secs(20));
        }
        self.agent.depth.set(self.agent.depth.get() + 1);
        let set_up = |ctx: Ctx| {
            let r = (|| -> rquickjs::Result<Persistent<Object<'static>>> {
                let h = bind::install(&ctx, self)?;
                h.set("wasm", wasm::install(&ctx, self)?)?;
                let g = ctx.globals();
                let opt = |f: &str| {
                    let mut o = rquickjs::context::EvalOptions::default();
                    o.filename = Some(f.into());
                    o
                };
                let dom: Function = ctx.eval_with_options(PRELUDE[0].1, opt(PRELUDE[0].0))?;
                let x: Object = dom.call((h.clone(), g.clone()))?;
                // Host callbacks may need the entry points while the second half runs.
                let web: Function = ctx.eval_with_options(PRELUDE[1].1, opt(PRELUDE[1].0))?;
                web.call::<_, ()>((h.clone(), g.clone(), x.clone()))?;
                let media: Function = ctx.eval_with_options(PRELUDE[2].1, opt(PRELUDE[2].0))?;
                media.call::<_, ()>((h, g, x.clone()))?;
                Ok(Persistent::save(&ctx, x))
            })();
            match r.catch(&ctx) {
                Ok(x) => Some(x),
                Err(e) => {
                    self.host.log(3, &format!("prelude: {e}"));
                    None
                }
            }
        };
        // SAFETY: as above.
        let x = if nested { set_up(unsafe { Ctx::from_raw(ctx.as_raw()) }) } else { ctx.with(set_up) };
        self.agent.depth.set(self.agent.depth.get() - 1);
        let Some(x) = x else { return false };
        *self.js.borrow_mut() = Some(Js { x, ctx });
        if self.host.has_wallet() {
            self.call::<()>("announce", |_, _| Ok(()), 0);
        }
        true
    }

    fn is_js(ty: &str) -> bool {
        let ty = ty.trim().to_ascii_lowercase();
        matches!(&*ty, "" | "text/javascript" | "application/javascript" | "application/x-javascript" | "text/ecmascript" | "application/ecmascript" | "text/jscript")
    }
    fn exec(self: &Rc<S>, n: NodeId, code: &str, url: &str) {
        if code.trim().is_empty() || !self.boot() {
            return;
        }
        self.call::<()>("runParser", |_, a| push!(a, n.0 as i32, code, url), 3);
    }
    fn fetch_text(&self, url: &str) -> Option<(String, String)> {
        if let Some((d, _)) = plume::page::data_url(url) {
            return Some((String::from_utf8_lossy(&d).into_owned(), url.into()));
        }
        if let Some(b) = self.blobs.borrow().get(url) {
            return Some((String::from_utf8_lossy(&b.0).into_owned(), url.into()));
        }
        let r = self.host.fetch_sync(NetReq::get(url))?;
        if !(200..300).contains(&r.status) {
            return None;
        }
        Some((text_of(&r), r.url))
    }
    fn module(self: &Rc<S>, n: NodeId, src: Option<String>, code: String) {
        if !self.boot() {
            return;
        }
        *self.agent.loading.borrow_mut() = Rc::downgrade(self);
        let ok = self.with(|ctx, x| {
            let r = (|| -> rquickjs::Result<()> {
                let p = bind::eval_module(&ctx, self, src.as_deref(), &code)?;
                let rep: Function = x.get("moduleDone")?;
                rep.call((n.0 as i32, p))
            })();
            if let Err(e) = r.catch(&ctx) {
                self.host.log(3, &format!("{e}"));
            }
        });
        let _ = ok;
    }
}

pub(crate) fn text_of(r: &NetResp) -> String {
    let cs = r.header("content-type").and_then(|c| c.to_ascii_lowercase().split("charset=").nth(1).map(|c| c.trim_matches(['"', ' ', ';']).to_owned()));
    let enc = cs.and_then(|c| encoding_rs::Encoding::for_label(c.as_bytes())).unwrap_or(encoding_rs::UTF_8);
    enc.decode(&r.body).0.into_owned()
}

impl S {
    #[allow(clippy::too_many_arguments)]
    fn make(page: Page, host: Rc<dyn Host>, scripting: bool, no: u32, shared: Rc<Shared>, agent: Rc<Agent>, key: String, rights: u32, up: Option<(Weak<S>, NodeId)>) -> Rc<S> {
        let now = Instant::now();
        let epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        Rc::new(S {
            page: RefCell::new(page),
            host,
            js: RefCell::new(None),
            start: now,
            origin: epoch,
            skew: Cell::new(0.0),
            timers: Default::default(),
            want_frame: Cell::new(false),
            written: Default::default(),
            started: Default::default(),
            loads: Default::default(),
            flush: Default::default(),
            imports: Default::default(),
            blobs: Default::default(),
            referrer: Default::default(),
            hidden: Cell::new(false),
            state: Cell::new(0),
            selectors: Default::default(),
            loose: Default::default(),
            pre: Default::default(),
            scrolled: Default::default(),
            named: (Cell::new(u32::MAX), Default::default()),
            soon: Default::default(),
            repaint: Cell::new(false),
            async_ids: Default::default(),
            wasm: Default::default(),
            input: Default::default(),
            scripting,
            no,
            shared,
            agent,
            key,
            rights,
            up,
            frames: Default::default(),
            holes: Default::default(),
            scanned: Default::default(),
            rewrite: Default::default(),
            kind: RefCell::new(("text/html".into(), "UTF-8".into())),
            pressed: Default::default(),
            touched: Default::default(),
            media: Default::default(),
            media_loads: Default::default(),
            players: (Cell::new(u32::MAX), Default::default()),
        })
    }
    /// Replace a loaded document by what script wrote.
    fn rewrite(self: &Rc<S>, html: String) {
        self.started.borrow_mut().clear();
        self.state.set(0);
        self.page.borrow_mut().scroll = (0.0, 0.0);
        self.call::<()>("reset", |_, _| Ok(()), 0);
        let n = self.page.borrow().doc.nodes.len();
        View { s: self.clone() }.parse(html);
        self.page.borrow_mut().doc.pad(n);
        self.repaint.set(true);
    }
}

impl View {
    /// `page` supplies everything but the document, which [`View::parse`] fills in.
    pub fn new(page: Page, host: Rc<dyn Host>, scripting: bool) -> View {
        let shared = Shared::new(host.clone());
        let key = frames::key_of(&page.url, 0);
        let s = S::make(page, host, scripting, 0, shared.clone(), Agent::new(), key, !0, None);
        shared.frames.borrow_mut().insert(0, Rc::downgrade(&s));
        View { s }
    }
    pub fn page(&self) -> Ref<'_, Page> {
        self.s.page.borrow()
    }
    pub fn page_mut(&self) -> RefMut<'_, Page> {
        self.s.page.borrow_mut()
    }
    pub fn has_js(&self) -> bool {
        self.s.js.borrow().is_some()
    }
    /// The encoding the text was in, by its standard name.
    pub fn set_encoding(&self, name: &str) {
        self.s.kind.borrow_mut().1 = name.into();
    }
    pub fn set_referrer(&self, r: &str) {
        *self.s.referrer.borrow_mut() = r.into();
    }
    pub fn set_hidden(&self, h: bool) {
        if self.s.hidden.replace(h) != h {
            self.s.event(Some(NodeId::DOC), "Event", "visibilitychange", true, false, &[]);
        }
        for (_, v) in self.s.kids() {
            v.set_hidden(h);
        }
    }

    /// Parse HTML, running scripts as they are met, then deferred scripts and `DOMContentLoaded`.
    pub fn parse(&self, html: String) {
        let s = &self.s;
        let mut p = Parser::new(html, s.scripting);
        let mut deferred: Vec<(NodeId, bool)> = vec![];
        while let Step::Script(n) = p.run() {
            if !s.scripting || p.doc.elem(n).is_none_or(|e| e.ns != Ns::Html) {
                continue;
            }
            let e = p.doc.elem(n).unwrap();
            let ty = e.attr(t::type_).unwrap_or("").trim().to_ascii_lowercase();
            let src = e.attr(t::src).map(str::to_owned);
            let (is_async, defer) = (e.attr(t::async_).is_some(), e.attr(t::defer).is_some());
            let nomodule = e.attr(Atom::new("nomodule")).is_some();
            s.started.borrow_mut().insert(n);
            if ty == "importmap" {
                let map = p.doc.text_content(n);
                let base = s.page.borrow().url.clone();
                if let Ok(j) = serde_json::from_str::<serde_json::Value>(&map) {
                    if let Some(o) = j.get("imports").and_then(|i| i.as_object()) {
                        for (k, v) in o {
                            if let Some(u) = v.as_str().and_then(|v| base.join(v).ok()) {
                                s.imports.borrow_mut().insert(k.clone(), u.into());
                            }
                        }
                    }
                }
                continue;
            }
            let module = ty == "module";
            if !module && (!S::is_js(&ty) || nomodule) {
                continue;
            }
            if module || src.is_some() && defer && !is_async {
                deferred.push((n, module));
                continue;
            }
            std::mem::swap(&mut p.doc, &mut s.page.borrow_mut().doc);
            let base = s.page.borrow().base();
            match src {
                Some(u) => {
                    if let Ok(u) = base.join(u.trim()) {
                        if is_async {
                            let id = s.host_id();
                            s.async_ids.borrow_mut().push((id, n));
                            s.host.fetch(id, NetReq::get(u.as_str()));
                        } else {
                            let r = s.fetch_text(u.as_str());
                            match r {
                                Some((code, url)) => {
                                    s.exec(n, &code, &url);
                                    self.fire(n, "load");
                                }
                                None => {
                                    s.host.log(3, &format!("Failed to load script {u}"));
                                    self.fire(n, "error");
                                }
                            }
                        }
                    }
                }
                None => {
                    let (code, url) = {
                        let p = s.page.borrow();
                        (p.doc.text_content(n), p.url.to_string())
                    };
                    s.exec(n, &code, &url);
                }
            }
            std::mem::swap(&mut p.doc, &mut s.page.borrow_mut().doc);
            if let Some(w) = s.written.borrow_mut().take() {
                p.insert_input(&w);
            }
        }
        // Keep state collected by scripts that ran against the document so far.
        let doc = p.finish();
        self.parsed(doc, deferred);
    }
    /// An XML document (XHTML, SVG). Scripts run in order after parsing.
    pub fn parse_xml(&self, src: &str, kind: &str) {
        self.s.kind.borrow_mut().0 = kind.into();
        let doc = plume::html::xml::parse(src, Ns::Other);
        let v = doc.descendants(NodeId::DOC).filter(|&n| doc.is_html(n, t::script) && S::is_js(doc.attr(n, t::type_).unwrap_or(""))).map(|n| (n, false)).collect();
        self.parsed(doc, v);
    }
    fn parsed(&self, doc: Document, deferred: Vec<(NodeId, bool)>) {
        let s = &self.s;
        s.started.borrow_mut().extend(deferred.iter().map(|d| d.0));
        {
            let mut pg = s.page.borrow_mut();
            pg.doc = doc;
            pg.doc.touch();
            pg.retarget();
        }
        // Inline handlers need a script context too.
        let on: Vec<i32> = {
            let pg = s.page.borrow();
            pg.doc.descendants(NodeId::DOC).filter(|&n| pg.doc.elem(n).is_some_and(|e| e.attrs.iter().any(|a| a.name.as_str().starts_with("on")))).map(|n| n.0 as i32).collect()
        };
        if s.scripting && !on.is_empty() {
            s.boot();
            s.call::<()>("handlersOn", |_, a| a.push_arg(on), 1);
        }
        self.ready("interactive");
        for (n, module) in deferred {
            let (src, code) = {
                let p = s.page.borrow();
                let src = p.doc.attr(n, t::src).and_then(|u| p.base().join(u.trim()).ok()).map(String::from);
                (src, p.doc.text_content(n))
            };
            if module {
                s.module(n, src, code);
            } else if let Some(u) = src {
                match s.fetch_text(&u) {
                    Some((code, url)) => {
                        s.exec(n, &code, &url);
                        self.fire(n, "load");
                    }
                    None => self.fire(n, "error"),
                }
            } else {
                let url = s.page.borrow().url.to_string();
                s.exec(n, &code, &url);
            }
        }
        if s.js.borrow().is_some() {
            s.call::<()>("dcl", |_, _| Ok(()), 0);
            let v: Vec<i32> = {
                let p = s.page.borrow();
                p.doc.descendants(NodeId::DOC).filter(|&n| p.doc.elem(n).is_some_and(|e| e.is(t::img) || e.is(t::link))).map(|n| n.0 as i32).collect()
            };
            s.call::<()>("initial", |_, a| a.push_arg(v), 1);
        }
        s.state.set(1);
    }
    fn fire(&self, n: NodeId, ty: &str) {
        self.s.event(Some(n), "Event", ty, false, false, &[]);
    }
    fn ready(&self, st: &str) {
        if self.has_js() {
            self.s.call::<()>("setReady", |_, a| a.push_arg(st), 1);
        }
    }
    /// Forward the page's pending resource requests, fire load events, and finish loading when idle.
    pub fn settle(&self) {
        self.tend();
        self.find_media();
        let r = self.s.page.borrow_mut().take_requests();
        for q in r {
            let b = self.s.blobs.borrow().get(&q.url).cloned();
            match b {
                Some((bytes, ct)) => self.s.page.borrow_mut().deliver(&q, Some(Response { bytes, content_type: ct, url: q.url.clone() })),
                None => self.s.host.request(Request { document: self.s.no, ..q }, None),
            }
        }
        if self.has_js() && self.s.state.get() > 0 {
            self.s.call::<()>("loads", |_, _| Ok(()), 0);
        }
        if self.s.state.get() == 1 && !self.s.page.borrow().is_loading() && self.s.async_ids.borrow().is_empty() && self.s.loads.borrow().is_empty() && self.frames_ready() {
            self.s.state.set(2);
            self.ready("complete");
        }
    }
    pub fn complete(&self) -> bool {
        self.s.state.get() == 2
    }
    pub fn deliver(&self, r: &Request, data: Option<Response>) {
        match self.document(r.document) {
            Some(v) => v.s.page.borrow_mut().deliver(r, data),
            None => {}
        }
    }

    /// Time until the next timer is due.
    pub fn next_timer(&self) -> Option<Duration> {
        if !self.s.soon.borrow().is_empty() || !self.s.shared.mail.borrow().is_empty() || self.s.rewrite.borrow().is_some() {
            return Some(Duration::ZERO);
        }
        let now = Instant::now();
        let own = self.s.timers.borrow().iter().map(|t| t.0.saturating_duration_since(now)).min();
        self.s.kids().iter().filter_map(|k| k.1.next_timer()).chain(own).min()
    }
    /// Skip ahead: timers become due `d` earlier. For tests.
    pub fn advance(&self, d: Duration) {
        self.s.timers.borrow_mut().iter_mut().for_each(|t| t.0 = t.0.checked_sub(d).unwrap_or(t.0));
        self.s.skew.set(self.s.skew.get() + d.as_secs_f64() * 1000.0);
        self.s.kids().iter().for_each(|k| k.1.advance(d));
    }
    /// Run the timers that are due now.
    pub fn run_timers(&self) {
        if self.s.no == 0 {
            self.mail();
        }
        let soon = std::mem::take(&mut *self.s.soon.borrow_mut());
        for (id, u) in soon {
            let r = self.s.fetch_text(&u);
            self.s.script_done(id, r);
        }
        let now = Instant::now();
        let mut due: Vec<(Instant, u32)> = self.s.timers.borrow().iter().filter(|t| t.0 <= now).copied().collect();
        due.sort();
        for (_, id) in due {
            let live = {
                let mut v = self.s.timers.borrow_mut();
                let n = v.len();
                v.retain(|t| t.1 != id);
                v.len() != n
            };
            if live {
                self.s.call::<()>("timer", |_, a| a.push_arg(id), 1);
            }
        }
        for (_, v) in self.s.kids() {
            v.run_timers();
        }
    }
    pub fn wants_frame(&self) -> bool {
        self.s.want_frame.get() || self.s.kids().iter().any(|k| k.1.wants_frame())
    }
    /// Run animation callbacks and observers, before painting.
    pub fn frame(&self) {
        for (_, v) in self.s.kids() {
            v.frame();
        }
        if !self.has_js() || !self.s.want_frame.replace(false) {
            return;
        }
        let moved = std::mem::take(&mut *self.s.scrolled.borrow_mut());
        for n in moved {
            self.s.event(Some(n), "Event", "scroll", n == NodeId::DOC, false, &[]);
        }
        let t = self.s.start.elapsed().as_secs_f64() * 1000.0 + self.s.skew.get();
        if self.s.call::<bool>("frame", |_, a| a.push_arg(t), 1).unwrap_or(false) {
            self.s.want_frame.set(true);
        }
    }
    /// Tell resize/intersection observers and media queries that the view changed.
    pub fn view_changed(&self, resized: bool) {
        if !self.has_js() {
            return;
        }
        if resized {
            self.s.call::<()>("media", |_, _| Ok(()), 0);
            self.s.simple(None, "resize");
        } else {
            self.s.event(Some(NodeId::DOC), "Event", "scroll", true, false, &[]);
        }
        if self.s.call::<bool>("watching", |_, _| Ok(()), 0).unwrap_or(false) {
            self.s.want_frame.set(true);
        }
    }

    pub fn net_done(&self, id: u32, r: Result<NetResp, String>) {
        let Some(v) = self.owner(id, true) else { return };
        let s = &v.s;
        let Some(r) = s.frame_done(id, r).and_then(|r| s.media_done(id, r)) else { return };
        let at = s.async_ids.borrow().iter().position(|x| x.0 == id);
        if let Some(i) = at {
            let n = s.async_ids.borrow_mut().remove(i).1;
            match r {
                Ok(r) if (200..300).contains(&r.status) => {
                    s.exec(n, &text_of(&r), &r.url);
                    v.fire(n, "load");
                }
                _ => v.fire(n, "error"),
            }
            return;
        }
        if s.loads.borrow().iter().any(|l| l.id == id) {
            let done = r.ok().filter(|r| (200..300).contains(&r.status)).map(|r| (text_of(&r), r.url));
            s.script_done(id, done);
            return;
        }
        s.call::<()>(
            "netDone",
            |ctx, a| match r {
                Ok(r) => {
                    let h: Vec<String> = r.headers.into_iter().flat_map(|(k, v)| [k, v]).collect();
                    let body = rquickjs::ArrayBuffer::new(ctx.clone(), r.body)?;
                    push!(a, id, true, r.status, r.status_text, r.url, h, body)?;
                    a.push_arg(r.opaque)
                }
                Err(e) => push!(a, id, false, 0, e),
            },
            8,
        );
    }
    pub fn ws_event(&self, id: u32, kind: &str, text: Option<&str>, data: Option<Vec<u8>>, code: u16) {
        let Some(v) = self.owner(id, kind == "close") else { return };
        v.s.call::<()>(
            "wsEvent",
            |ctx, a| {
                push!(a, id, kind)?;
                match (text, data) {
                    (_, Some(d)) => a.push_arg(rquickjs::ArrayBuffer::new(ctx.clone(), d)?)?,
                    (s, _) => a.push_arg(s.unwrap_or(""))?,
                }
                a.push_arg(code)
            },
            4,
        );
    }
    pub fn rpc_done(&self, id: u32, ok: bool, json: &str) {
        let Some(v) = self.owner(id, true) else { return };
        v.s.call::<()>("rpcDone", |_, a| push!(a, id, ok, json), 3);
    }
    /// The document that asked for something.
    fn owner(&self, id: u32, last: bool) -> Option<View> {
        let mut o = self.s.shared.owner.borrow_mut();
        match if last { o.remove(&id) } else { o.get(&id).copied() } {
            Some(no) => self.document(no),
            None => Some(self.clone()),
        }
    }
    pub fn wallet_event(&self, name: &str, json: &str) {
        self.s.call::<()>("walletEvent", |_, a| push!(a, name, json), 2);
    }
    /// After a same-document history move or fragment navigation.
    pub fn pop_state(&self, state: &str, old: &str, pop: bool) {
        let now = self.s.page.borrow().url.to_string();
        self.s.call::<()>("popState", |_, a| push!(a, state, old, now, pop), 4);
    }
    /// Evaluate an expression and describe its value, for the console and tests.
    pub fn eval(&self, code: &str) -> Result<String, String> {
        if !self.s.boot() {
            return Err("JavaScript is off".into());
        }
        self.s
            .with(|ctx, x| {
                let mut o = rquickjs::context::EvalOptions::default();
                o.strict = false;
                let r = ctx.eval_with_options::<Value, _>(code, o).and_then(|v| x.get::<_, Function>("show")?.call::<_, String>((v,)));
                r.catch(&ctx).map_err(|e| e.to_string())
            })
            .unwrap_or(Err("no script context".into()))
    }
    /// JavaScript heap in bytes.
    pub fn js_memory(&self) -> usize {
        let own = match (&self.s.up, &*self.s.agent.rt.borrow()) {
            // An engine shared with the parent has been counted there.
            (Some((p, _)), _) if p.upgrade().is_some_and(|p| Rc::ptr_eq(&p.agent, &self.s.agent)) => 0,
            (_, Some(rt)) => rt.memory_usage().malloc_size as usize,
            _ => 0,
        };
        own + self.s.kids().iter().map(|k| k.1.js_memory()).sum::<usize>()
    }
    /// Give up what can be made again, for a page nobody looks at.
    pub fn release(&self) {
        for (_, v) in self.s.kids() {
            v.release();
        }
        let mut p = self.s.page.borrow_mut();
        p.release();
        p.images.frames.borrow_mut().clear();
        drop(p);
        for f in self.s.frames.borrow_mut().iter_mut() {
            f.1.painted = None;
        }
        if let Some(rt) = &*self.s.agent.rt.borrow() {
            rt.run_gc();
        }
        self.s.repaint.set(true);
    }
    /// `beforeunload` and `unload`; returns false when the page asks to stay.
    pub fn unload(&self) -> bool {
        self.s.simple(None, "pagehide");
        true
    }
}

impl S {
    pub(crate) fn wants_observers(&self) -> bool {
        self.js.borrow().is_some() && self.call::<bool>("watching", |_, _| Ok(()), 0).unwrap_or(false)
    }
    pub(crate) fn script_done(self: &Rc<S>, id: u32, r: Option<(String, String)>) {
        if let Some(l) = self.loads.borrow_mut().iter_mut().find(|l| l.id == id) {
            l.done = Some(r);
        }
        loop {
            let next = {
                let mut v = self.loads.borrow_mut();
                let mut blocked = false;
                let i = v.iter().position(|l| {
                    let ok = l.done.is_some() && !(l.ordered && blocked);
                    blocked |= l.ordered && l.done.is_none();
                    ok
                });
                i.map(|i| v.remove(i))
            };
            let Some(l) = next else { break };
            self.with(|ctx, _| {
                let r = (|| -> rquickjs::Result<()> {
                    let f = l.f.restore(&ctx)?;
                    match l.done.flatten() {
                        Some((c, u)) => f.call((c, u)),
                        None => f.call((Value::new_null(ctx.clone()),)),
                    }
                })();
                if let Err(e) = r.catch(&ctx) {
                    self.host.log(3, &format!("{e}"));
                }
            });
        }
    }
}
impl Drop for S {
    fn drop(&mut self) {
        self.media.borrow_mut().clear();
        // Handles must go before the runtime they point into.
        self.flush.borrow_mut().take();
        self.loads.borrow_mut().clear();
        self.wasm.clear();
        self.shared.frames.borrow_mut().remove(&self.no);
        // The last document of an engine takes along what is left in it.
        if Rc::strong_count(&self.agent) == 1 {
            self.agent.rejected.borrow_mut().clear();
        }
    }
}
