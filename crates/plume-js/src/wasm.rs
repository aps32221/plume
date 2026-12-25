//! `WebAssembly.*` on the wasmi interpreter. One store per page; objects are numbered.
use crate::bind::{Bytes, Buf, St};
use crate::S;
use plume::atom::FxMap;
use rquickjs::{Array, ArrayBuffer, BigInt, Coerced, Ctx, Exception, FromJs, Function, IntoJs, Object, Persistent, Result, Value};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use wasmi::*;

type Data = StoreLimits;
type Buffers = Vec<(u32, usize, usize, Persistent<ArrayBuffer<'static>>)>;

#[derive(Default)]
pub struct Wasm {
    engine: RefCell<Option<Engine>>,
    store: RefCell<Option<Store<Data>>>,
    /// Contexts of host calls in progress, innermost last. Used instead of the store while non-empty.
    stack: RefCell<Vec<*mut ()>>,
    modules: RefCell<Vec<(Module, Vec<(String, u32)>)>>,
    instances: RefCell<Vec<(Instance, usize)>>,
    ext: RefCell<Vec<Extern>>,
    keys: RefCell<FxMap<String, u32>>,
    refs: RefCell<Vec<Persistent<Value<'static>>>>,
    /// ArrayBuffers handed out per memory: id, address, length.
    bufs: RefCell<Buffers>,
    /// Script side of function references: (id, parameter count) → function, and function → id or -1.
    hooks: RefCell<Option<(Persistent<Function<'static>>, Persistent<Function<'static>>)>>,
    names: RefCell<FxMap<u32, u32>>,
}
struct Sendable<T>(T);
// SAFETY: the store never leaves the page's thread; wasmi just asks for these bounds.
unsafe impl<T> Send for Sendable<T> {}
unsafe impl<T> Sync for Sendable<T> {}
impl<T> Sendable<T> {
    fn get(&self) -> &T {
        &self.0
    }
}

/// Linear memory viewed by script. It does not own anything: the buffer is detached before the memory moves.
struct Linear(*mut u8, usize);
unsafe impl rquickjs::ArrayBufferSource for Linear {
    fn as_ptr(&self) -> *mut u8 {
        self.0
    }
    fn len(&self) -> usize {
        self.1
    }
}

impl Wasm {
    pub fn clear(&self) {
        self.refs.borrow_mut().clear();
        self.bufs.borrow_mut().clear();
        self.hooks.borrow_mut().take();
        // Host functions in the store hold script functions.
        self.store.borrow_mut().take();
    }
    fn engine(&self) -> Engine {
        self.engine
            .borrow_mut()
            .get_or_insert_with(|| {
                let mut c = Config::default();
                c.set_max_recursion_depth(20_000).set_max_stack_height(16 << 20);
                Engine::new(&c)
            })
            .clone()
    }
    /// Run `f` with the innermost usable store context.
    fn with<R>(&self, f: impl FnOnce(StoreContextMut<'_, Data>) -> R) -> R {
        let top = self.stack.borrow().last().copied();
        if let Some(p) = top {
            // SAFETY: the caller is alive further down the stack, and only the innermost one is ever used.
            let c = unsafe { &mut *(p as *mut Caller<'_, Data>) };
            return f(c.as_context_mut());
        }
        let mut st = self.store.borrow_mut();
        let st = st.get_or_insert_with(|| {
            let mut s = Store::new(&self.engine(), StoreLimitsBuilder::new().memory_size(1 << 30).table_elements(10_000_000).instances(10_000).memories(10_000).tables(10_000).build());
            s.limiter(|l| l);
            s
        });
        f(st.as_context_mut())
    }
    fn id(&self, e: Extern) -> u32 {
        let k = format!("{e:?}");
        *self.keys.borrow_mut().entry(k).or_insert_with(|| {
            let mut v = self.ext.borrow_mut();
            v.push(e);
            v.len() as u32 - 1
        })
    }
    fn get(&self, i: u32) -> Extern {
        self.ext.borrow()[i as usize]
    }
    fn mem(&self, i: u32) -> Memory {
        match self.get(i) {
            Extern::Memory(m) => m,
            _ => unreachable!("checked by the prelude"),
        }
    }
    fn table(&self, i: u32) -> Table {
        match self.get(i) {
            Extern::Table(t) => t,
            _ => unreachable!("checked by the prelude"),
        }
    }
    fn global(&self, i: u32) -> Global {
        match self.get(i) {
            Extern::Global(g) => g,
            _ => unreachable!("checked by the prelude"),
        }
    }
    /// Detach buffers whose memory has moved or grown. Must run before script does.
    fn refresh(&self, ctx: &Ctx) {
        if self.bufs.borrow().is_empty() {
            return;
        }
        let mut old = vec![];
        {
            let mut b = self.bufs.borrow_mut();
            let mut i = 0;
            while i < b.len() {
                let m = self.mem(b[i].0);
                let now = self.with(|c| (m.data_ptr(&c) as usize, m.data_size(&c)));
                if now != (b[i].1, b[i].2) {
                    old.push(b.swap_remove(i).3);
                } else {
                    i += 1;
                }
            }
        }
        for o in old {
            if let Ok(mut b) = o.restore(ctx) {
                b.detach();
            }
        }
    }
    fn from_js<'js>(&self, ctx: &Ctx<'js>, v: Value<'js>, ty: ValType) -> Result<Val> {
        Ok(match ty {
            ValType::I32 => Val::I32(if let Some(i) = v.as_int() { i } else { to_i32(Coerced::<f64>::from_js(ctx, v)?.0) }),
            ValType::I64 => match v.into_big_int() {
                Some(b) => Val::I64(b.to_i64()?),
                None => return Err(Exception::throw_type(ctx, "Cannot convert value to a BigInt")),
            },
            ValType::F32 => Val::F32((Coerced::<f64>::from_js(ctx, v)?.0 as f32).into()),
            ValType::F64 => Val::F64(Coerced::<f64>::from_js(ctx, v)?.0.into()),
            ValType::ExternRef if v.is_null() => Val::ExternRef(Nullable::Null),
            ValType::ExternRef => {
                let i = {
                    let mut r = self.refs.borrow_mut();
                    r.push(Persistent::save(ctx, v));
                    r.len() as u32 - 1
                };
                Val::ExternRef(Nullable::Val(self.with(|c| ExternRef::new(c, i))))
            }
            ValType::FuncRef => {
                if v.is_null() {
                    return Ok(Val::FuncRef(Nullable::Null));
                }
                let hook = self.hooks.borrow().as_ref().map(|h| h.1.clone()).expect("set by the prelude");
                let i: i32 = if v.is_function() { hook.restore(ctx)?.call((v,))? } else { -1 };
                if i < 0 {
                    return Err(Exception::throw_type(ctx, "expected a WebAssembly function or null"));
                }
                match self.get(i as u32) {
                    Extern::Func(f) => Val::FuncRef(Nullable::Val(f)),
                    _ => unreachable!("only functions are registered"),
                }
            }
            _ => return Err(Exception::throw_type(ctx, "v128 cannot be used from JavaScript")),
        })
    }
    fn to_js<'js>(&self, ctx: &Ctx<'js>, v: &Val) -> Result<Value<'js>> {
        Ok(match v {
            Val::I32(i) => i.into_js(ctx)?,
            Val::I64(i) => BigInt::from_i64(ctx.clone(), *i)?.into_value(),
            Val::F32(f) => (f32::from(*f) as f64).into_js(ctx)?,
            Val::F64(f) => f64::from(*f).into_js(ctx)?,
            Val::ExternRef(Nullable::Val(r)) => {
                let i = self.with(|c| r.data(&c).downcast_ref::<u32>().copied());
                let p = i.and_then(|i| self.refs.borrow().get(i as usize).cloned());
                match p {
                    Some(p) => p.restore(ctx)?,
                    None => Value::new_undefined(ctx.clone()),
                }
            }
            Val::FuncRef(Nullable::Val(f)) => {
                let hook = self.hooks.borrow().as_ref().map(|h| h.0.clone()).expect("set by the prelude");
                hook.restore(ctx)?.call((self.id(Extern::Func(*f)), self.with(|c| f.ty(&c).params().len())))?
            }
            _ => Value::new_null(ctx.clone()),
        })
    }
}
fn to_i32(f: f64) -> i32 {
    if !f.is_finite() {
        return 0;
    }
    f.trunc().rem_euclid(4294967296.0) as u32 as i32
}
/// Function index of every exported function, by name, read from the binary's export section.
fn export_indices(b: &[u8]) -> Option<Vec<(String, u32)>> {
    fn leb(b: &[u8], p: &mut usize) -> Option<u32> {
        let (mut r, mut s) = (0u32, 0);
        loop {
            let c = *b.get(*p)?;
            *p += 1;
            r |= ((c & 127) as u32).checked_shl(s)?;
            if c & 128 == 0 {
                return Some(r);
            }
            s += 7;
        }
    }
    let mut p = 8;
    let mut out = vec![];
    while p < b.len() {
        let id = b[p];
        p += 1;
        let n = leb(b, &mut p)? as usize;
        if id == 7 {
            for _ in 0..leb(b, &mut p)? {
                let l = leb(b, &mut p)? as usize;
                let name = std::str::from_utf8(b.get(p..p + l)?).ok()?.to_owned();
                p += l;
                let k = *b.get(p)?;
                p += 1;
                let i = leb(b, &mut p)?;
                if k == 0 {
                    out.push((name, i));
                }
            }
            break;
        }
        p += n;
    }
    Some(out)
}
fn detail(t: &ExternType) -> String {
    match t {
        ExternType::Global(g) => {
            let n = match g.content() {
                ValType::I32 => "i32",
                ValType::I64 => "i64",
                ValType::F32 => "f32",
                ValType::F64 => "f64",
                ValType::FuncRef => "funcref",
                _ => "externref",
            };
            if g.mutability() == Mutability::Var { format!("mut {n}") } else { n.into() }
        }
        _ => String::new(),
    }
}
fn kind(t: &ExternType) -> &'static str {
    match t {
        ExternType::Func(_) => "function",
        ExternType::Global(_) => "global",
        ExternType::Memory(_) => "memory",
        ExternType::Table(_) => "table",
    }
}

/// A Wasm function that calls back into script.
fn host_func(s: &Rc<S>, ty: FuncType, f: Persistent<Function<'static>>) -> Func {
    let cap = Sendable((Rc::downgrade(s), f, ty.clone()));
    s.wasm.with(|c| {
        Func::new(c, ty, move |mut caller: Caller<'_, Data>, params: &[Val], results: &mut [Val]| {
            let (w, f, ty): &(Weak<S>, _, FuncType) = cap.get();
            let s = w.upgrade().ok_or_else(|| Error::new("page is gone"))?;
            s.wasm.stack.borrow_mut().push(&mut caller as *mut Caller<'_, Data> as *mut ());
            let r = s.with(|ctx, x| {
                let r = (|| -> Result<()> {
                    s.wasm.refresh(&ctx);
                    let a = Array::new(ctx.clone())?;
                    for (i, p) in params.iter().enumerate() {
                        a.set(i, s.wasm.to_js(&ctx, p)?)?;
                    }
                    let call: Function = x.get("wasmImport")?;
                    let v: Value = call.call((f.clone().restore(&ctx)?, a, ty.results().len()))?;
                    match ty.results() {
                        [] => {}
                        [t] => results[0] = s.wasm.from_js(&ctx, v, *t)?,
                        ts => {
                            let o = Array::from_js(&ctx, v)?;
                            for (i, t) in ts.iter().enumerate() {
                                results[i] = s.wasm.from_js(&ctx, o.get(i)?, *t)?;
                            }
                        }
                    }
                    Ok(())
                })();
                if r.is_err() {
                    // The prelude kept the thrown value and rethrows it once the Wasm frames are gone.
                    let e = ctx.catch();
                    let _ = x.get::<_, Function>("wasmFail").and_then(|f| f.call::<_, ()>((e,)));
                }
                r.is_ok()
            });
            s.wasm.stack.borrow_mut().pop();
            if r == Some(true) {
                Ok(())
            } else {
                Err(Error::new("imported function threw"))
            }
        })
    })
}

pub fn install<'js>(ctx: &Ctx<'js>, s: &Rc<S>) -> Result<Object<'js>> {
    let h = Object::new(ctx.clone())?;
    let fail = |c: &Ctx<'js>, e: String| Exception::throw_message(c, &e);
    macro_rules! defs {
        ($s:ident; $($name:literal = |$($a:ident : $t:ty),*| $(-> [$r:ty])? $body:expr;)*) => {
            $({
                let w = Rc::downgrade($s);
                h.set($name, Function::new(ctx.clone(), move |$($a: $t),*| $(-> $r)? {
                    #[allow(unused_variables)]
                    let $s = &w.upgrade().expect("page is gone");
                    let r = $body;
                    #[allow(clippy::let_and_return)]
                    r
                })?)?;
            })*
        };
    }
    defs! { s;
        "validate" = |b: Bytes| Module::validate(&s.wasm.engine(), &b.0.unwrap_or_default()).is_ok();
        "compile" = |c: Ctx<'js>, b: Bytes| {
            let b = b.0.unwrap_or_default();
            if !b.starts_with(b"\0asm") {
                return Err(fail(&c, "WebAssembly.Module(): expected magic word 00 61 73 6d".into()));
            }
            let m = Module::new(&s.wasm.engine(), &b).map_err(|e| fail(&c, e.to_string()))?;
            let mut v = s.wasm.modules.borrow_mut();
            v.push((m, export_indices(&b).unwrap_or_default()));
            Ok(v.len() - 1)
        };
        "exports" = |m: usize| s.wasm.modules.borrow()[m].0.exports().map(|e| vec![e.name().to_owned(), kind(e.ty()).into()]).collect::<Vec<_>>();
        "imports" = |m: usize| s.wasm.modules.borrow()[m].0.imports().map(|e| vec![e.module().to_owned(), e.name().into(), kind(e.ty()).into(), detail(e.ty())]).collect::<Vec<_>>();
        "custom" = |m: usize, n: St| s.wasm.modules.borrow()[m].0.custom_sections().filter(|c| c.name() == n.0).map(|c| Buf(c.data().to_vec())).collect::<Vec<_>>();
        "instantiate" = |c: Ctx<'js>, m: usize, im: Array<'js>| {
            let md = s.wasm.modules.borrow()[m].0.clone();
            let types: Vec<ExternType> = md.imports().map(|i| i.ty().clone()).collect();
            let mut ext = vec![];
            for (i, ty) in types.into_iter().enumerate() {
                let v: Value = im.get(i)?;
                ext.push(if let Some(id) = v.as_number() {
                    s.wasm.get(id as u32)
                } else if let ExternType::Func(ft) = &ty {
                    let f = Function::from_js(&c, v)?;
                    Extern::Func(host_func(s, ft.clone(), Persistent::save(&c, f)))
                } else if let ExternType::Global(g) = &ty {
                    let v = s.wasm.from_js(&c, Array::from_js(&c, v)?.get(0)?, g.content())?;
                    Extern::Global(s.wasm.with(|x| Global::new(x, v, g.mutability())))
                } else {
                    return Err(fail(&c, "link:wrong import".into()));
                });
            }
            let r = s.wasm.with(|x| Instance::new(x, &md, &ext));
            s.wasm.refresh(&c);
            match r {
                Ok(i) => {
                    let mut v = s.wasm.instances.borrow_mut();
                    v.push((i, m));
                    Ok(v.len() - 1)
                }
                Err(e) => {
                    let t = e.to_string();
                    let link = matches!(e.kind(), errors::ErrorKind::Instantiation(_) | errors::ErrorKind::Linker(_));
                    Err(fail(&c, if link { format!("link:{t}") } else { t }))
                }
            }
        };
        "instExports" = |c: Ctx<'js>, i: usize| -> [Result<Vec<Array<'js>>>] {
            let (inst, m) = s.wasm.instances.borrow()[i];
            let names: Vec<(String, &'static str)> = s.wasm.modules.borrow()[m].0.exports().map(|e| (e.name().to_owned(), kind(e.ty()))).collect();
            let mut out = vec![];
            for (k, kd) in names {
                let Some(e) = s.wasm.with(|x| inst.get_export(&x, &k)) else { continue };
                let idx = s.wasm.modules.borrow()[m].1.iter().find(|e| e.0 == k).map(|e| e.1);
                let a = Array::new(c.clone())?;
                a.set(0, k)?;
                a.set(1, kd)?;
                let id = s.wasm.id(e);
                a.set(2, id)?;
                if let Extern::Func(f) = e {
                    a.set(3, s.wasm.with(|x| f.ty(&x).params().len()))?;
                    if let Some(i) = idx {
                        s.wasm.names.borrow_mut().entry(id).or_insert(i);
                    }
                }
                out.push(a);
            }
            Ok(out)
        };
        "call" = |c: Ctx<'js>, id: u32, a: Array<'js>| -> [Result<Array<'js>>] {
            let Extern::Func(f) = s.wasm.get(id) else { return Err(fail(&c, "not a function".into())) };
            let ty = s.wasm.with(|x| f.ty(&x));
            let mut args = Vec::with_capacity(ty.params().len());
            for (i, t) in ty.params().iter().enumerate() {
                args.push(s.wasm.from_js(&c, a.get(i)?, *t)?);
            }
            let mut out: Vec<Val> = ty.results().iter().map(|t| Val::default_for_ty(*t)).collect();
            let r = s.wasm.with(|x| f.call(x, &args, &mut out));
            s.wasm.refresh(&c);
            r.map_err(|e| fail(&c, e.to_string()))?;
            let res = Array::new(c.clone())?;
            for (i, v) in out.iter().enumerate() {
                res.set(i, s.wasm.to_js(&c, v)?)?;
            }
            Ok(res)
        };
        "memNew" = |c: Ctx<'js>, min: f64, max: f64| {
            let ty = MemoryType::new(min.min(65536.0) as u32, (max >= 0.0).then_some(max.min(65536.0) as u32));
            s.wasm.with(|x| Memory::new(x, ty)).map(|m| s.wasm.id(Extern::Memory(m))).map_err(|e| Exception::throw_range(&c, &e.to_string()))
        };
        "memBuf" = |c: Ctx<'js>, id: u32| -> [Result<ArrayBuffer<'js>>] {
            s.wasm.refresh(&c);
            let hit = s.wasm.bufs.borrow().iter().find(|b| b.0 == id).map(|b| b.3.clone());
            if let Some(b) = hit {
                return b.restore(&c);
            }
            let m = s.wasm.mem(id);
            let (p, n) = s.wasm.with(|x| (m.data_ptr(&x), m.data_size(&x)));
            let b = ArrayBuffer::from_source(c.clone(), Linear(p, n))?;
            s.wasm.bufs.borrow_mut().push((id, p as usize, n, Persistent::save(&c, b.clone())));
            Ok(b)
        };
        "memGrow" = |c: Ctx<'js>, id: u32, n: f64| {
            let m = s.wasm.mem(id);
            let r = s.wasm.with(|x| m.grow(x, n as u64)).map_or(-1.0, |v| v as f64);
            s.wasm.refresh(&c);
            r
        };
        "hooks" = |c: Ctx<'js>, a: Function<'js>, b: Function<'js>| { *s.wasm.hooks.borrow_mut() = Some((Persistent::save(&c, a), Persistent::save(&c, b))); };
        "fnName" = |id: u32| s.wasm.names.borrow().get(&id).copied().unwrap_or(id).to_string();
        "tabNew" = |c: Ctx<'js>, el: St, min: f64, max: f64| {
            let t = if &*el.0 == "externref" { RefType::Extern } else { RefType::Func };
            let ty = TableType::new(t, min as u32, (max >= 0.0).then_some(max as u32));
            s.wasm.with(|x| Table::new(x, ty, Ref::null(t))).map(|t| s.wasm.id(Extern::Table(t))).map_err(|e| Exception::throw_range(&c, &e.to_string()))
        };
        "tabRef" = |id: u32| { let t = s.wasm.table(id); s.wasm.with(|x| t.ty(&x).element() == RefType::Extern) };
        "tabCheck" = |c: Ctx<'js>, id: u32, v: Value<'js>| { let t = s.wasm.table(id); let ty = s.wasm.with(|x| t.ty(&x).element()); if ty == RefType::Func { s.wasm.from_js(&c, v, ValType::FuncRef).map(|_| ()) } else { Ok(()) } };
        "tabLen" = |id: u32| { let t = s.wasm.table(id); s.wasm.with(|x| t.size(&x)) as f64 };
        "tabGet" = |c: Ctx<'js>, id: u32, i: f64| -> [Result<Value<'js>>] {
            let t = s.wasm.table(id);
            match s.wasm.with(|x| t.get(&x, i as u64)) {
                Some(Ref::Func(f)) => s.wasm.to_js(&c, &Val::FuncRef(f)),
                Some(Ref::Extern(e)) => s.wasm.to_js(&c, &Val::ExternRef(e)),
                _ => Ok(Value::new_null(c)),
            }
        };
        "tabFill" = |c: Ctx<'js>, id: u32, at: f64, n: f64, v: Value<'js>| -> [Result<()>] {
            let t = s.wasm.table(id);
            let r = if s.wasm.with(|x| t.ty(&x).element()) == RefType::Extern {
                match s.wasm.from_js(&c, v, ValType::ExternRef)? { Val::ExternRef(r) => Ref::Extern(r), _ => Ref::null(RefType::Extern) }
            } else {
                match s.wasm.from_js(&c, v, ValType::FuncRef)? { Val::FuncRef(r) => Ref::Func(r), _ => Ref::null(RefType::Func) }
            };
            s.wasm.with(|x| t.fill(x, at as u64, r, n as u64)).map_err(|e| fail(&c, e.to_string()))
        };
        "tabGrow" = |id: u32, n: f64| { let t = s.wasm.table(id); s.wasm.with(|mut x| { let e = t.ty(&x).element(); t.grow(&mut x, n as u64, Ref::null(e)) }).map_or(-1.0, |v| v as f64) };
        "globNew" = |c: Ctx<'js>, ty: St, m: bool, v: Value<'js>| -> [Result<u32>] {
            let ty = match &*ty.0 { "i32" => ValType::I32, "i64" => ValType::I64, "f32" => ValType::F32, "f64" => ValType::F64, "externref" => ValType::ExternRef, "anyfunc" | "funcref" => ValType::FuncRef, _ => return Err(Exception::throw_type(&c, "bad global type")) };
            let v = s.wasm.from_js(&c, v, ty)?;
            Ok(s.wasm.id(Extern::Global(s.wasm.with(|x| Global::new(x, v, if m { Mutability::Var } else { Mutability::Const })))))
        };
        "globGet" = |c: Ctx<'js>, id: u32| { let g = s.wasm.global(id); let v = s.wasm.with(|x| g.get(&x)); s.wasm.to_js(&c, &v) };
        "globSet" = |c: Ctx<'js>, id: u32, v: Value<'js>| -> [Result<bool>] {
            let g = s.wasm.global(id);
            let ty = s.wasm.with(|x| g.ty(&x));
            if ty.mutability() == Mutability::Const {
                return Ok(false);
            }
            let v = s.wasm.from_js(&c, v, ty.content())?;
            Ok(s.wasm.with(|x| g.set(x, v)).is_ok())
        };
    }
    Ok(h)
}
