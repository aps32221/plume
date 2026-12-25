// DOM bindings over the native node arena. `H` holds the native functions.
(function (H, G) {
'use strict';
const I = Symbol('id'), L = Symbol('listeners'), GR = Symbol('group'), P = Symbol('props');
const def = (o, props) => { for (const k of Reflect.ownKeys(Object.getOwnPropertyDescriptors(props))) { const d = Object.getOwnPropertyDescriptor(props, k); d.enumerable = typeof k === 'string'; Object.defineProperty(o, k, d); } return o; };
const hide = (o, k, v) => Object.defineProperty(o, k, { value: v, writable: true, configurable: true, enumerable: false });
const report = e => { try { G.dispatchEvent && !reporting ? reportError(e) : H.log(3, fmtErr(e)); } catch (x) { H.log(3, String(x)); } };
const fmtErr = e => e instanceof Error || (e && e.stack !== undefined) ? `${e.name}: ${e.message}\n${e.stack || ''}`.trim() : String(e);
let reporting = false;
function reportError(e) {
  reporting = true;
  try {
    const ev = new ErrorEvent('error', { message: 'Uncaught ' + (e && e.message !== undefined ? `${e.name}: ${e.message}` : String(e)), error: e, cancelable: true });
    if (G.dispatchEvent(ev)) H.log(3, 'Uncaught ' + fmtErr(e));
  } finally { reporting = false; }
}
hide(G, 'reportError', reportError);

// ---------- exceptions ----------
const DE = { IndexSizeError: 1, HierarchyRequestError: 3, InvalidCharacterError: 5, NotFoundError: 8, NotSupportedError: 9, InvalidStateError: 11, InvalidNodeTypeError: 24, SyntaxError: 12, InvalidAccessError: 15, SecurityError: 18, NetworkError: 19, AbortError: 20, QuotaExceededError: 22, TimeoutError: 23, DataCloneError: 25, NotAllowedError: 0, InUseAttributeError: 10, NoModificationAllowedError: 7, InvalidModificationError: 13, NamespaceError: 14, TypeMismatchError: 17, URLMismatchError: 21, WrongDocumentError: 4 };
const DEN = { INDEX_SIZE_ERR: 1, DOMSTRING_SIZE_ERR: 2, HIERARCHY_REQUEST_ERR: 3, WRONG_DOCUMENT_ERR: 4, INVALID_CHARACTER_ERR: 5, NO_DATA_ALLOWED_ERR: 6, NO_MODIFICATION_ALLOWED_ERR: 7, NOT_FOUND_ERR: 8, NOT_SUPPORTED_ERR: 9, INUSE_ATTRIBUTE_ERR: 10, INVALID_STATE_ERR: 11, SYNTAX_ERR: 12, INVALID_MODIFICATION_ERR: 13, NAMESPACE_ERR: 14, INVALID_ACCESS_ERR: 15, VALIDATION_ERR: 16, TYPE_MISMATCH_ERR: 17, SECURITY_ERR: 18, NETWORK_ERR: 19, ABORT_ERR: 20, URL_MISMATCH_ERR: 21, QUOTA_EXCEEDED_ERR: 22, TIMEOUT_ERR: 23, INVALID_NODE_TYPE_ERR: 24, DATA_CLONE_ERR: 25 };
class DOMException extends Error {
  constructor(m = '', n = 'Error') { super(m); hide(this, 'name', n); }
  get code() { return DE[this.name] || 0; }
}
for (const [k, v] of Object.entries(DEN)) { const d = { value: v, enumerable: true }; Object.defineProperty(DOMException, k, d); Object.defineProperty(DOMException.prototype, k, d); }
Object.defineProperty(DOMException.prototype, Symbol.toStringTag, { value: 'DOMException', configurable: true });
const err = (n, m) => new DOMException(m || n, n);

// ---------- events ----------
class Event {
  constructor(type, o = {}) {
    if (!arguments.length) throw new TypeError('Event type required');
    o = o || {};
    this[P] = { init: true, type: String(type), bubbles: !!o.bubbles, cancelable: !!o.cancelable, composed: !!o.composed, target: null, cur: null, phase: 0, stop: false, now: false, prevented: false, trusted: false, time: performance.now(), path: [] };
  }
  get type() { return this[P].type; }
  get bubbles() { return this[P].bubbles; }
  get cancelable() { return this[P].cancelable; }
  get composed() { return this[P].composed; }
  get target() { return this[P].target; }
  get srcElement() { return this[P].target; }
  get currentTarget() { return this[P].cur; }
  get eventPhase() { return this[P].phase; }
  get defaultPrevented() { return this[P].prevented; }
  get returnValue() { return !this[P].prevented; }
  set returnValue(v) { if (!v) this.preventDefault(); }
  get cancelBubble() { return this[P].stop; }
  set cancelBubble(v) { if (v) this[P].stop = true; }
  get isTrusted() { return this[P].trusted; }
  get timeStamp() { return this[P].time; }
  composedPath() { return this[P].path.slice(); }
  stopPropagation() { this[P].stop = true; }
  stopImmediatePropagation() { this[P].stop = this[P].now = true; }
  preventDefault() { if (this[P].cancelable && !this[P].passive) this[P].prevented = true; }
  initEvent(t, b, c) { if (!arguments.length) throw new TypeError('type required'); const p = this[P]; if (p.phase) return; p.type = String(t); p.bubbles = !!b; p.cancelable = !!c; p.init = true; p.stop = p.now = p.prevented = false; p.target = null; }
  get [Symbol.toStringTag]() { return this.constructor.name; }
}
for (const [k, v] of [['NONE', 0], ['CAPTURING_PHASE', 1], ['AT_TARGET', 2], ['BUBBLING_PHASE', 3]]) { Event[k] = v; Event.prototype[k] = v; }
const evClass = (name, base, fields) => {
  const C = { [name]: class extends base {
    constructor(t, o) { super(t, o); o = o || {}; for (const k in fields) hide(this, k, o[k] !== undefined ? o[k] : fields[k]); }
  } }[name];
  G[name] = C; return C;
};
const mods = { ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
G.Event = Event;
const CustomEvent = evClass('CustomEvent', Event, { detail: null });
CustomEvent.prototype.initCustomEvent = function (t, b, c, d = null) { if (!arguments.length) throw new TypeError('type required'); this.initEvent(t, b, c); this.detail = d; };
const UIEvent = evClass('UIEvent', Event, { view: null, detail: 0, which: 0 });
UIEvent.prototype.initUIEvent = function (t, b, c, v = null, d = 0) { if (this[P].phase) return; this.initEvent(t, b, c); hide(this, 'view', v); hide(this, 'detail', d); };
const MouseEvent = evClass('MouseEvent', UIEvent, { clientX: 0, clientY: 0, screenX: 0, screenY: 0, movementX: 0, movementY: 0, button: 0, buttons: 0, relatedTarget: null, ...mods });
def(MouseEvent.prototype, {
  get pageX() { return this.clientX + G.scrollX; }, get pageY() { return this.clientY + G.scrollY; },
  get x() { return this.clientX; }, get y() { return this.clientY; },
  get offsetX() { const t = this.target; return t && t.getBoundingClientRect ? Math.round(this.clientX - t.getBoundingClientRect().left) : this.clientX; },
  get offsetY() { const t = this.target; return t && t.getBoundingClientRect ? Math.round(this.clientY - t.getBoundingClientRect().top) : this.clientY; },
  getModifierState(k) { return !!this[{ Control: 'ctrlKey', Shift: 'shiftKey', Alt: 'altKey', Meta: 'metaKey' }[k]]; },
});
MouseEvent.prototype.initMouseEvent = function (t, b, c, v = null, d = 0, sx = 0, sy = 0, cx = 0, cy = 0, ctrlKey = false, altKey = false, shiftKey = false, metaKey = false, button = 0, relatedTarget = null) { if (this[P].phase) return; this.initUIEvent(t, b, c, v, d); const o = { screenX: sx, screenY: sy, clientX: cx, clientY: cy, ctrlKey, altKey, shiftKey, metaKey, button, relatedTarget }; for (const k in o) hide(this, k, o[k]); };
evClass('PointerEvent', MouseEvent, { pointerId: 1, width: 1, height: 1, pressure: 0, tiltX: 0, tiltY: 0, pointerType: 'mouse', isPrimary: true });
evClass('WheelEvent', MouseEvent, { deltaX: 0, deltaY: 0, deltaZ: 0, deltaMode: 0 });
evClass('DragEvent', MouseEvent, { dataTransfer: null });
const KeyboardEvent = evClass('KeyboardEvent', UIEvent, { key: '', code: '', location: 0, repeat: false, isComposing: false, keyCode: 0, charCode: 0, ...mods });
KeyboardEvent.prototype.getModifierState = MouseEvent.prototype.getModifierState;
evClass('InputEvent', UIEvent, { data: null, inputType: '', isComposing: false });
evClass('CompositionEvent', UIEvent, { data: '' });
evClass('FocusEvent', UIEvent, { relatedTarget: null });
evClass('TouchEvent', UIEvent, { touches: [], targetTouches: [], changedTouches: [], ...mods });
const ErrorEvent = evClass('ErrorEvent', Event, { message: '', filename: '', lineno: 0, colno: 0, error: null });
evClass('PromiseRejectionEvent', Event, { promise: null, reason: undefined });
evClass('HashChangeEvent', Event, { oldURL: '', newURL: '' });
evClass('PopStateEvent', Event, { state: null, hasUAVisualTransition: false });
evClass('MessageEvent', Event, { data: null, origin: '', lastEventId: '', source: null, ports: [] });
evClass('CloseEvent', Event, { wasClean: false, code: 0, reason: '' });
evClass('ProgressEvent', Event, { lengthComputable: false, loaded: 0, total: 0 });
evClass('StorageEvent', Event, { key: null, oldValue: null, newValue: null, url: '', storageArea: null });
evClass('SubmitEvent', Event, { submitter: null });
evClass('ClipboardEvent', Event, { clipboardData: null });
evClass('TransitionEvent', Event, { propertyName: '', elapsedTime: 0, pseudoElement: '' });
evClass('AnimationEvent', Event, { animationName: '', elapsedTime: 0, pseudoElement: '' });
evClass('PageTransitionEvent', Event, { persisted: false });
evClass('BeforeUnloadEvent', Event, {});
evClass('MediaQueryListEvent', Event, { media: '', matches: false });
const ToggleEvent = evClass('ToggleEvent', Event, { oldState: '', newState: '' });

const byType = Object.create(null); // how many listeners exist per type, so the host can skip events
const count = (t, d) => { byType[t] = (byType[t] || 0) + d; };
class EventTarget {
  constructor() {}
  addEventListener(type, cb, o) {
    if (cb !== null && cb !== undefined && typeof cb !== 'function' && typeof cb !== 'object') throw new TypeError('listener is not an object');
    type = String(type);
    const cap = typeof o === 'object' && o !== null ? !!o.capture : !!o;
    const sig = o && typeof o === 'object' ? o.signal : null;
    if (o && typeof o === 'object' && o.signal !== undefined && !(sig instanceof G.AbortSignal)) throw new TypeError('signal is not an AbortSignal');
    if (cb == null || sig && sig.aborted) return;
    const m = this[L] || (hide(this, L, new Map()), this[L]);
    let a = m.get(type);
    if (!a) m.set(type, a = []);
    if (a.some(l => l.cb === cb && l.cap === cap)) return;
    a.push({ cb, cap, once: !!(o && o.once), passive: o && typeof o === 'object' && o.passive !== undefined ? !!o.passive : /^(touchstart|touchmove|wheel|mousewheel)$/.test(type) && (this === G || this === document || this === document.documentElement || this === document.body) });
    count(type, 1);
    if (sig) sig.addEventListener('abort', () => this.removeEventListener(type, cb, cap), { once: true });
  }
  removeEventListener(type, cb, o) {
    const cap = typeof o === 'object' && o !== null ? !!o.capture : !!o;
    const a = this[L] && this[L].get(String(type));
    if (!a) return;
    const i = a.findIndex(l => l.cb === cb && l.cap === cap);
    if (i >= 0) { a[i].gone = true; this[L].set(String(type), a.filter((_, j) => j !== i)); count(type, -1); }
  }
  dispatchEvent(ev) {
    if (!(ev instanceof Event)) throw new TypeError('not an Event');
    if (ev[P].phase || !ev[P].init) throw err('InvalidStateError');
    ev[P].trusted = false;
    if (ev[P].type === 'click' && ev instanceof MouseEvent && this instanceof Element) return clickWith(this, ev);
    return fire(this, ev);
  }
}
const clickWith = (el, ev) => { H.preclick(el[I]); const ok = fire(el, ev); if (ok) H.activate(el[I]); else H.unclick(el[I]); return ok; };
function invoke(t, ev, phase) {
  const p = ev[P];
  const a = t[L] && t[L].get(p.type);
  if (!a) return;
  p.cur = t;
  for (const l of a.slice()) {
    if (l.gone || (phase === 1 && !l.cap) || (phase === 3 && l.cap)) continue;
    if (l.once) t.removeEventListener(p.type, l.cb, l.cap);
    p.passive = l.passive;
    const save = G.event; G.event = ev;
    try {
      if (typeof l.cb === 'function') {
        const r = l.cb.call(t, ev);
        if (l.attr && r === false) ev.preventDefault();
      } else if (typeof l.cb.handleEvent === 'function') l.cb.handleEvent(ev);
    } catch (e) { report(e); }
    G.event = save;
    p.passive = false;
    if (p.now) return;
  }
}
let evType = '';
const parentOf = t => {
  if (t instanceof Node) {
    const p = t.parentNode;
    if (p) return p;
    return t === document && p !== undefined && evType !== 'load' ? G : null;
  }
  return null;
};
function fire(target, ev) {
  const p = ev[P];
  p.target = target; evType = p.type;
  const path = [target];
  for (let t = parentOf(target); t; t = parentOf(t)) { if (t === G && p.type === 'load') break; path.push(t); }
  p.path = path;
  p.phase = 1;
  for (let i = path.length - 1; i > 0 && !p.stop; i--) { p.phase = 1; invoke(path[i], ev, 1); }
  if (!p.stop) { p.phase = 2; invoke(target, ev, 1); if (!p.stop) invoke(target, ev, 3); }
  if (p.bubbles) for (let i = 1; i < path.length && !p.stop; i++) { p.phase = 3; invoke(path[i], ev, 3); }
  p.phase = 0; p.cur = null; p.stop = p.now = false; p.path = [];
  return !p.prevented;
}
G.EventTarget = EventTarget;

// on* attributes and properties
const HANDLERS = 'abort blur cancel canplay change click close contextmenu copy cut dblclick drag dragend dragenter dragleave dragover dragstart drop durationchange ended error focus focusin focusout input invalid keydown keypress keyup load loadeddata loadedmetadata loadstart mousedown mouseenter mouseleave mousemove mouseout mouseover mouseup paste pause play playing pointercancel pointerdown pointerenter pointerleave pointermove pointerout pointerover pointerup progress reset resize scroll select submit timeupdate toggle touchcancel touchend touchmove touchstart transitionend animationend animationstart animationiteration volumechange waiting wheel'.split(' ');
const setHandler = (t, type, f) => {
  const m = t[L] || (hide(t, L, new Map()), t[L]);
  let a = m.get(type) || [];
  const old = a.find(l => l.attr);
  if (typeof f !== 'function') { if (old) { old.gone = true; m.set(type, a.filter(l => l !== old)); count(type, -1); } return; }
  if (old) { old.cb = f; return; }
  m.set(type, a.concat({ cb: f, cap: false, attr: true })); count(type, 1);
};
const getHandler = (t, type) => { const a = t[L] && t[L].get(type); const l = a && a.find(l => l.attr); return l ? l.cb : null; };
const handlers = (proto, types) => { for (const h of types) Object.defineProperty(proto, 'on' + h, { get() { return getHandler(this, h); }, set(f) { setHandler(this, h, f); }, configurable: true, enumerable: true }); };
const compile = (el, name, code) => {
  if (!H.scripting()) return null;
  try { return new Function('event', `with(document){with(this.form||{}){with(this){\n${code}\n}}}`); } catch (e) { report(e); return null; }
};
const attrHandler = (el, name, v) => {
  if (name.length > 2 && name[0] === 'o' && name[1] === 'n') {
    const t = name.slice(2), target = (H.name(el[I]) === 'body' && /^(load|resize|scroll|error|hashchange|popstate|beforeunload|unload|message|online|offline|storage|pageshow|pagehide|blur|focus)$/.test(t)) ? G : el;
    if (v == null) return setHandler(target, t, null);
    let f = null;
    setHandler(target, t, function (ev) { f = f || compile(el, name, v); return f ? f.call(this === G ? G : this, ev) : undefined; });
  }
};

// ---------- wrappers ----------
// Attached nodes keep their wrapper alive. Wrappers of a detached tree refer to each other and are
// otherwise weak, so the whole tree is released once script lets go of all of it.
const strong = new Map(), weak = new Map();
const freed = new FinalizationRegistry(id => { const w = weak.get(id); if (w && !w.deref()) { weak.delete(id); release(id); } });
const release = id => {
  // Free only when nothing in the same detached tree has a wrapper left.
  const top = H.top(id);
  if (top <= 0) return;
  const ids = H.tree(top);
  for (const n of ids) { if (strong.has(n)) return; const w = weak.get(n); if (w && w.deref()) return; }
  for (const n of ids) weak.delete(n);
  H.free(top);
};
const lookup = id => { let w = strong.get(id); if (w) return w; const r = weak.get(id); return r && r.deref(); };
let detached = 0, sweeping = false;
// Look for unreachable detached trees now and then, at a point where no ids are held.
const loosen = n => { detached += n; if (detached > 2000 && detached > strong.size && !sweeping && ready !== 'loading') { sweeping = true; queueMicrotask(() => { sweeping = false; sweep(); }); } };
const sweep = () => {
  detached = 0;
  const groups = new Map(), all = [...strong.values()];
  const dead = [];
  for (const [id, r] of weak) { const w = r.deref(); if (w) all.push(w); else { weak.delete(id); dead.push(id); } }
  for (const w of all) {
    const id = w[I]; if (id === 0) continue;
    const top = H.top(id);
    if (top === 0) { if (w[GR]) { w[GR] = undefined; strong.set(id, w); weak.delete(id); freed.unregister(w); } continue; }
    let g = groups.get(top); if (!g) groups.set(top, g = []);
    g.push(w);
  }
  H.prune([...groups.keys()], dead);
  for (const g of groups.values()) for (const w of g) {
    const fresh = !w[GR];
    hide(w, GR, g);
    if (fresh) { strong.delete(w[I]); weak.set(w[I], new WeakRef(w)); freed.register(w, w[I], w); }
  }
};
const revive = w => { if (w[GR]) for (const x of w[GR].slice()) if (x[GR]) { x[GR] = undefined; weak.delete(x[I]); freed.unregister(x); strong.set(x[I], x); } };
const classes = Object.create(null), svgClasses = Object.create(null);
const wrap = id => {
  if (id < 0) return null;
  const c = lookup(id); if (c) return c;
  const t = H.type(id);
  let C;
  if (t === 1) {
    const ns = H.ns(id), n = H.name(id);
    C = ns === 0 ? classes[n] || (n.includes('-') ? HTMLElement : HTMLUnknownElement) : ns === 1 ? svgClasses[n] || SVGElement : Element;
  } else C = t === 3 ? Text : t === 8 ? Comment : t === 10 ? DocumentType : t === 11 ? DocumentFragment : t === 7 ? ProcessingInstruction : t === 9 ? Document : Node;
  const o = Object.create(C.prototype);
  hide(o, I, id);
  strong.set(id, o);
  if (t === 1) for (const a of H.handlers(id)) attrHandler(o, a, H.attr(id, a));
  if (t === 1 && registry.size && !upgrading) { const d = registry.get(H.name(id)); if (d && !o[P]) upgrade(o, d); }
  return o;
};
const wrapAll = ids => { const r = new Array(ids.length); for (let i = 0; i < r.length; i++) r[i] = wrap(ids[i]); return r; };

class NodeList {
  constructor(a) { hide(this, P, a); a.forEach((x, i) => { this[i] = x; }); }
  get length() { return this[P].length; }
  item(i) { return this[P][i] || null; }
  forEach(f, t) { this[P].forEach((x, i) => f.call(t, x, i, this)); }
  entries() { return this[P].entries(); } keys() { return this[P].keys(); } values() { return this[P].values(); }
  [Symbol.iterator]() { return this[P][Symbol.iterator](); }
}
class HTMLCollection {
  get length() { return this[P]().length; }
  item(i) { return this[P]()[i] || null; }
  namedItem(n) { return this[P]().find(e => e.id === n || e.getAttribute('name') === n) || null; }
  [Symbol.iterator]() { return this[P]()[Symbol.iterator](); }
}
// Live collections: recomputed when the document changed.
const live = (f, Proto = HTMLCollection) => {
  let ver = -1, cur = [];
  const get = () => { const v = H.version(); if (v !== ver) { ver = v; cur = f(); } return cur; };
  const t = Object.create(Proto.prototype); hide(t, P, Proto === NodeList ? null : get);
  if (Proto === NodeList) Object.defineProperty(t, P, { get });
  return new Proxy(t, {
    get(o, k, r) { if (typeof k === 'string') { const c = k.charCodeAt(0); if (c >= 48 && c <= 57) return get()[k]; if (!(k in o)) { const n = Proto === HTMLCollection && get().find(e => e.id === k || e.getAttribute('name') === k); return n || undefined; } } return Reflect.get(o, k, o); },
    has(o, k) { return k in o || (typeof k === 'string' && k in get()); },
    ownKeys() { return get().map((_, i) => String(i)); },
    getOwnPropertyDescriptor(o, k) { const v = get()[k]; return v && { value: v, enumerable: true, configurable: true }; },
  });
};

// ---------- mutation ----------
const observers = new Set();
let moPending = false;
let quiet = false;
const queueRecord = (type, target, o) => {
  if (!observers.size || quiet) return;
  let hit = false;
  for (const m of observers) {
    let best = null;
    for (const [node, opt] of m[P].nodes) {
      if (node !== target && !(opt.subtree && node.contains(target))) continue;
      if (type === 'attributes' && (!opt.attributes || (opt.attributeFilter && !opt.attributeFilter.includes(o.attributeName)))) continue;
      if (type === 'characterData' && !opt.characterData) continue;
      if (type === 'childList' && !opt.childList) continue;
      best = best || {};
      if ((type === 'attributes' && opt.attributeOldValue) || (type === 'characterData' && opt.characterDataOldValue)) best.old = true;
    }
    if (best) {
      const r = Object.create(MutationRecord.prototype);
      Object.assign(r, { type, target, addedNodes: new NodeList([]), removedNodes: new NodeList([]), previousSibling: null, nextSibling: null, attributeName: null, attributeNamespace: null, oldValue: null }, o);
      if (!best.old) r.oldValue = null;
      m[P].queue.push(r); hit = true;
    }
  }
  if (hit && !moPending) { moPending = true; queueMicrotask(flushMo); }
};
const flushMo = () => {
  moPending = false;
  for (const m of [...observers]) { const q = m[P].queue; if (q.length) { m[P].queue = []; try { m[P].cb.call(m, q, m); } catch (e) { report(e); } } }
};
class MutationRecord {}
class MutationObserver {
  constructor(cb) { hide(this, P, { cb, nodes: new Map(), queue: [] }); }
  observe(n, o = {}) {
    o = { ...o };
    if ((o.attributeOldValue || o.attributeFilter) && o.attributes === undefined) o.attributes = true;
    if (o.characterDataOldValue && o.characterData === undefined) o.characterData = true;
    if (!o.childList && !o.attributes && !o.characterData) throw new TypeError('observe needs childList, attributes or characterData');
    this[P].nodes.set(n, o); observers.add(this);
  }
  disconnect() { this[P].nodes.clear(); this[P].queue = []; observers.delete(this); }
  takeRecords() { const q = this[P].queue; this[P].queue = []; return q; }
}
Object.assign(G, { MutationObserver, MutationRecord, NodeList, HTMLCollection, DOMException });

// Nodes of same-origin frames are objects of another realm. They come over as copies.
const alien = x => !!x && typeof x === 'object' && !(x instanceof Node) && typeof x.nodeType === 'number' && typeof x.cloneNode === 'function';
const bring = (x, d = document) => {
  const t = x.nodeType; let c;
  if (t === 1) { c = d.createElementNS(x.namespaceURI, x.prefix ? x.prefix + ':' + x.localName : x.localName); for (const a of x.attributes) c.setAttributeNS(a.namespaceURI, a.name, a.value); }
  else if (t === 3 || t === 4) return d.createTextNode(x.data); else if (t === 8) return d.createComment(x.data); else if (t === 7) return d.createProcessingInstruction(x.target, x.data);
  else if (t === 10) return d.implementation.createDocumentType(x.name, x.publicId, x.systemId); else if (t === 11) c = d.createDocumentFragment(); else throw err('NotSupportedError');
  for (const k of [...x.childNodes]) insert(c, bring(k, d), null);
  return c;
};
const settle = (x, d) => { const c = bring(x, d); if (x.parentNode) x.parentNode.removeChild(x); return c; };
const toNode = x => x instanceof Node ? x : alien(x) ? settle(x) : document.createTextNode(String(x));
const nodeArg = xs => { if (xs.length === 1) return toNode(xs[0]); const f = document.createDocumentFragment(); for (const x of xs) f.appendChild(toNode(x)); return f; };
// Live ranges and iterators, and what keeps them in step with the tree.
const lively = new Set(), iters = new Set(), track = {};
function checkInsert(parent, node, child, replace) {
  const pt = H.type(parent[I]), nt = node.nodeType;
  if (pt !== 1 && pt !== 9 && pt !== 11) throw err('HierarchyRequestError');
  if (node.contains(parent) || parent.nodeType === 11 && node.nodeType === 1 && inTemplate(node, parent)) throw err('HierarchyRequestError', 'The new child element contains the parent.');
  if (child && H.parent(child[I]) !== parent[I]) throw err('NotFoundError', 'The node before which the new node is to be inserted is not a child of this node.');
  if (nt === 9 || nt === 2) throw err('HierarchyRequestError');
  if (pt !== 9) { if (nt === 10) throw err('HierarchyRequestError'); return; }
  if (nt === 3) throw err('HierarchyRequestError');
  const kids = H.kids(parent[I]).filter(k => !replace || k !== child[I]), at = child ? H.kids(parent[I]).indexOf(child[I]) : Infinity;
  const after = t => child && H.kids(parent[I]).some((k, i) => i > at && H.type(k) === t), bad = () => { throw err('HierarchyRequestError'); };
  const oneEl = () => { if (kids.some(k => H.type(k) === 1 && k !== node[I]) || after(10) || !replace && child && child.nodeType === 10) bad(); };
  if (nt === 11) { const f = H.kids(node[I]), e = f.filter(k => H.type(k) === 1).length; if (e > 1 || f.some(k => H.type(k) === 3)) bad(); if (e === 1) oneEl(); }
  else if (nt === 1) oneEl();
  else if (nt === 10) { if (kids.some(k => H.type(k) === 10 && k !== node[I]) || (child ? H.kids(parent[I]).some((k, i) => i < at && H.type(k) === 1) : kids.some(k => H.type(k) === 1))) bad(); }
}
const inTemplate = (n, p) => { for (const t of n.querySelectorAll('template')) if (H.contains(H.content(t[I]), p[I])) return true; return n.localName === 'template' && H.contains(H.content(n[I]), p[I]); };
function insert(parent, node, before) {
  if (alien(node)) node = settle(node, ownerOf(parent));
  if (!(node instanceof Node)) throw new TypeError('not a Node');
  checkInsert(parent, node, before, false);
  if (before === node) before = node.nextSibling;
  const frag = H.type(node[I]) === 11;
  const added = frag ? H.kids(node[I]) : [node[I]];
  if (!added.length) return node;
  const from = !frag && H.parent(node[I]) >= 0 ? node.parentNode : null;
  if (from) remove(node);
  const prev = before ? before.previousSibling : parent.lastChild;
  if (node[GR]) revive(node);
  if (frag) for (const a of added) { const w = lookup(a); if (w && w[GR]) revive(w); }
  if (lively.size && before) track.inserted(parent, idx(before), added.length);
  if (frag && lively.size) for (const a of added) track.removing(wrap(a), node);
  for (const a of added) H.insert(parent[I], a, before ? before[I] : -1);
  if (observers.size) queueRecord('childList', parent, { addedNodes: new NodeList(wrapAll(added)), previousSibling: prev, nextSibling: before || null });
  if (H.top(parent[I]) === 0) connected(added);
  else if (parent[GR]) loosen(1);
  return node;
}
const connected = ids => {
  if (registry.size) for (const id of ids) for (const n of H.custom(id)) { const w = wrap(n); if (!w[P] || !w[P].ce) { const d = registry.get(H.name(n)); if (d) upgrade(w, d); } else react(w, 'connectedCallback'); }
  for (const id of ids) for (const s of H.scripts(id)) runScript(wrap(s));
  for (const id of ids) for (const s of H.loads(id)) watchLoad(wrap(s));
};
function remove(node) {
  const p = node.parentNode;
  if (!p) return;
  const was = registry.size && H.top(node[I]) === 0 ? H.custom(node[I]) : null;
  const rec = observers.size ? { removedNodes: new NodeList([node]), previousSibling: node.previousSibling, nextSibling: node.nextSibling } : null;
  if (lively.size || iters.size) track.removing(node, p);
  H.remove(node[I]);
  if (rec) queueRecord('childList', p, rec);
  if (was) for (const n of was) { const w = lookup(n); if (w && w[P] && w[P].ce) react(w, 'disconnectedCallback'); }
  loosen(1);
}
const react = (w, name, ...a) => { const f = w[name]; if (typeof f === 'function') try { f.apply(w, a); } catch (e) { report(e); } };

const XML = Symbol('xml');
const ownerOf = n => { const t = H.top(n[I]); return t === 0 ? document : H.type(t) === 9 ? wrap(t) : n[P] && n[P].od || document; };
const owned = (n, d) => { if (d !== document) (n[P] || hide(n, P, {})[P]).od = d; return n; };
class Node extends EventTarget {
  get nodeType() { return H.type(this[I]); }
  get nodeName() { const t = this.nodeType; return t === 3 ? '#text' : t === 7 ? this.target : t === 8 ? '#comment' : t === 9 ? '#document' : t === 11 ? '#document-fragment' : t === 1 ? this.tagName : this.name || ''; }
  get parentNode() { return wrap(H.parent(this[I])); }
  get parentElement() { const p = this.parentNode; return p && p.nodeType === 1 ? p : null; }
  get childNodes() { const id = this[I]; return this[P] && this[P].cn || (this[P] || hide(this, P, {})[P]).cn || (this[P].cn = live(() => wrapAll(H.kids(id)), NodeList)); }
  get firstChild() { return wrap(H.first(this[I])); }
  get lastChild() { return wrap(H.last(this[I])); }
  get nextSibling() { return wrap(H.next(this[I])); }
  get previousSibling() { return wrap(H.prev(this[I])); }
  get ownerDocument() { return H.type(this[I]) === 9 ? null : ownerOf(this); }
  get isConnected() { return H.top(this[I]) === 0; }
  get baseURI() { return H.base(); }
  get nodeValue() { const t = this.nodeType; return t === 3 || t === 8 || t === 7 ? H.data(this[I]) : null; }
  set nodeValue(v) { const t = this.nodeType; if (t === 3 || t === 8 || t === 7) this.data = v == null ? '' : v; }
  get textContent() { const t = this.nodeType; return t === 9 || t === 10 ? null : t === 3 || t === 8 || t === 7 ? H.data(this[I]) : H.text(this[I]); }
  set textContent(v) {
    const t = this.nodeType;
    if (t === 3 || t === 8 || t === 7) { this.data = v == null ? '' : v; return; }
    if (t !== 1 && t !== 11) return;
    v = v == null ? '' : String(v);
    clear(this);
    if (v) insert(this, document.createTextNode(v), null);
  }
  hasChildNodes() { return H.first(this[I]) >= 0; }
  getRootNode() { return wrap(H.top(this[I])); }
  contains(o) { return o instanceof Node && H.contains(this[I], o[I]); }
  appendChild(n) { return insert(this, n, null); }
  insertBefore(n, b) { if (arguments.length < 2 || b !== null && b !== undefined && !(b instanceof Node)) throw new TypeError('insertBefore needs two arguments'); return insert(this, n, b || null); }
  removeChild(n) { if (!(n instanceof Node)) throw new TypeError('not a Node'); if (H.parent(n[I]) !== this[I]) throw err('NotFoundError', 'The node to be removed is not a child of this node.'); remove(n); return n; }
  replaceChild(n, o) { if (!(n instanceof Node) || !(o instanceof Node)) throw new TypeError('not a Node'); checkInsert(this, n, o, true); const nx = o.nextSibling === n ? n.nextSibling : o.nextSibling; remove(o); insert(this, n, nx); return o; }
  cloneNode(deep) { const c = wrap(H.clone(this[I], !!deep)); loosen(1); return c; }
  isSameNode(o) { return this === o; }
  moveBefore(n, b) { if (!(n instanceof Node)) throw new TypeError('not a Node'); if (H.top(n[I]) !== H.top(this[I]) || n.nodeType !== 1 && n.nodeType !== 3 && n.nodeType !== 8) throw err('HierarchyRequestError'); insert(this, n, b || null); }
  isEqualNode(o) { if (!o || o.nodeType !== this.nodeType) return false; const t = this.nodeType; if (t === 1) { if (this.localName !== o.localName || this.namespaceURI !== o.namespaceURI || this.prefix !== o.prefix) return false; const a = H.attrs(this[I]), b = H.attrs(o[I]); if (a.length !== b.length || a.some(n => H.attr(this[I], n) !== H.attr(o[I], n))) return false; } else if (t === 10) return this.name === o.name && this.publicId === o.publicId && this.systemId === o.systemId; else if (t !== 9 && t !== 11) return this.data === o.data && this.target === o.target; const x = this.childNodes, y = o.childNodes; if (x.length !== y.length) return false; for (let i = 0; i < x.length; i++) if (!x[i].isEqualNode(y[i])) return false; return true; }
  compareDocumentPosition(o) {
    if (this === o) return 0;
    if (H.top(this[I]) !== H.top(o[I])) return 33;
    if (this instanceof Attr || o instanceof Attr) { const a = this instanceof Attr ? this.ownerElement : this, b = o instanceof Attr ? o.ownerElement : o; if (a === b) return this instanceof Attr && o instanceof Attr ? 32 + (H.attrs(a[I]).indexOf(this.name) < H.attrs(a[I]).indexOf(o.name) ? 4 : 2) : this instanceof Attr ? 10 : 20; }
    if (this.contains(o)) return 20;
    if (o.contains(this)) return 10;
    return H.before(this[I], o[I]) ? 4 : 2;
  }
  normalize() { for (const c of [...this.childNodes]) { if (c.nodeType === 3) { let n; if (!c.data) { remove(c); continue; } while ((n = c.nextSibling) && n.nodeType === 3) { c.data += n.data; remove(n); } } else c.normalize(); } }
  lookupNamespaceURI(p) { p = p == null || p === '' ? null : String(p); const t = this.nodeType; const e = t === 1 ? this : t === 9 ? this.documentElement : t === 10 || t === 11 ? null : t === 2 ? this.ownerElement : this.parentElement; for (let n = e; n; n = n.parentElement) { if (p === 'xml') return XMLNS; if (p === 'xmlns') return XMLNSNS; if (n.namespaceURI !== null && n.prefix === p) return n.namespaceURI; const v = H.attr(n[I], p === null ? 'xmlns' : 'xmlns:' + p); if (v !== null) return v || null; } return null; }
  lookupPrefix(u) { if (u == null || u === '') return null; const t = this.nodeType; const e = t === 1 ? this : t === 9 ? this.documentElement : t === 10 || t === 11 ? null : t === 2 ? this.ownerElement : this.parentElement; for (let n = e; n; n = n.parentElement) { if (n.namespaceURI === u && n.prefix !== null) return n.prefix; for (const a of H.attrs(n[I])) if (a.startsWith('xmlns:') && H.attr(n[I], a) === u) return a.slice(6); } return null; }
  isDefaultNamespace(u) { return this.lookupNamespaceURI(null) === (u == null || u === '' ? null : u); }
  get [Symbol.toStringTag]() { let c = this.constructor; return c.name || 'Node'; }
}
for (const [k, v] of Object.entries({ ELEMENT_NODE: 1, ATTRIBUTE_NODE: 2, TEXT_NODE: 3, CDATA_SECTION_NODE: 4, PROCESSING_INSTRUCTION_NODE: 7, COMMENT_NODE: 8, DOCUMENT_NODE: 9, DOCUMENT_TYPE_NODE: 10, DOCUMENT_FRAGMENT_NODE: 11, DOCUMENT_POSITION_DISCONNECTED: 1, DOCUMENT_POSITION_PRECEDING: 2, DOCUMENT_POSITION_FOLLOWING: 4, DOCUMENT_POSITION_CONTAINS: 8, DOCUMENT_POSITION_CONTAINED_BY: 16 })) { for (const o of [Node, Node.prototype]) Object.defineProperty(o, k, { value: v, enumerable: true }); }
const clear = n => {
  if (registry.size || observers.size) { for (const c of [...n.childNodes]) remove(c); return; }
  loosen(H.clear(n[I]));
};

const ChildNode = {
  remove() { remove(this); },
  before(...x) { const p = this.parentNode; if (!p) return; let v = this.previousSibling; while (v && x.includes(v)) v = v.previousSibling; const n = nodeArg(x); insert(p, n, v ? v.nextSibling : p.firstChild); },
  after(...x) { const p = this.parentNode; if (!p) return; let v = this.nextSibling; while (v && x.includes(v)) v = v.nextSibling; insert(p, nodeArg(x), v); },
  replaceWith(...x) { const p = this.parentNode; if (!p) return; let v = this.nextSibling; while (v && x.includes(v)) v = v.nextSibling; const n = nodeArg(x); if (this.parentNode === p) p.replaceChild(n, this); else insert(p, n, v); },
  get nextElementSibling() { return wrap(H.nextEl(this[I])); },
  get previousElementSibling() { return wrap(H.prevEl(this[I])); },
};
const query = (n, s, all) => { const r = H.query(n[I], String(s), all); if (r === null) throw err('SyntaxError', `'${s}' is not a valid selector`); return r; };
const kidsEl = n => wrapAll(H.kidsEl(n[I]));
const ParentNode = {
  get children() { const p = this[P] || hide(this, P, {})[P]; return p.ch || (p.ch = live(() => kidsEl(this))); },
  get firstElementChild() { return wrap(H.edgeEl(this[I], true)); },
  get lastElementChild() { return wrap(H.edgeEl(this[I], false)); },
  get childElementCount() { return H.kidsEl(this[I]).length; },
  append(...x) { insert(this, nodeArg(x), null); },
  prepend(...x) { insert(this, nodeArg(x), this.firstChild); },
  replaceChildren(...x) { const n = nodeArg(x); if (H.type(this[I]) === 9) { for (const c of [...this.childNodes]) remove(c); } else checkInsert(this, n, null, false); if (observers.size) { const old = [...this.childNodes].filter(c => c !== n), add = n.nodeType === 11 ? [...n.childNodes] : [n]; quiet = true; try { for (const c of old) remove(c); if (add.length) insert(this, n, null); } finally { quiet = false; } if (old.length || add.length) queueRecord('childList', this, { addedNodes: new NodeList(add), removedNodes: new NodeList(old) }); return; } clear(this); insert(this, n, null); },
  querySelector(s) { const r = query(this, s, false); return r.length ? wrap(r[0]) : null; },
  querySelectorAll(s) { return new NodeList(wrapAll(query(this, s, true))); },
  getElementsByTagName(t) { t = String(t); return live(() => wrapAll(H.byTag(this[I], t))); },
  getElementsByTagNameNS(ns, t) { t = String(t); ns = ns === '' || ns == null ? null : String(ns); return live(() => wrapAll(H.byTag(this[I], '*')).filter(e => (ns === '*' || e.namespaceURI === ns) && (t === '*' || e.localName === t))); },
  getElementsByClassName(c) { c = String(c); return live(() => wrapAll(H.byClass(this[I], c))); },
};

class CharacterData extends Node {
  get data() { return H.data(this[I]); }
  set data(v) { v = v === null ? '' : String(v); const old = observers.size || lively.size ? this.data : null; H.setData(this[I], v); queueRecord('characterData', this, { oldValue: old }); if (lively.size) track.replaced(this, 0, old.length, v.length); }
  get length() { return this.data.length; }
  substringData(o, n) { if (arguments.length < 2) throw new TypeError('2 arguments required'); const d = this.data; o >>>= 0; if (o > d.length) throw err('IndexSizeError'); return d.substr(o, n >>> 0); }
  appendData(s) { if (!arguments.length) throw new TypeError('1 argument required'); this.data += String(s); }
  insertData(o, s) { this.replaceData(o, 0, s); }
  deleteData(o, n) { this.replaceData(o, n, ''); }
  replaceData(o, n, s) { const d = this.data; o >>>= 0; if (o > d.length) throw err('IndexSizeError'); s = String(s); n = Math.min(n >>> 0, d.length - o); H.setData(this[I], d.slice(0, o) + s + d.slice(o + n)); queueRecord('characterData', this, { oldValue: d }); if (lively.size) track.replaced(this, o, n, s.length); }
}
def(CharacterData.prototype, ChildNode);
class Text extends CharacterData {
  constructor(d = '') { super(); return document.createTextNode(d); }
  get wholeText() { let n = this, r = ''; while (n.previousSibling && n.previousSibling.nodeType === 3) n = n.previousSibling; for (; n && n.nodeType === 3; n = n.nextSibling) r += n.data; return r; }
  splitText(o) { const d = this.data; o >>>= 0; if (o > d.length) throw err('IndexSizeError'); const t = document.createTextNode(d.slice(o)); const p = this.parentNode; owned(t, ownerOf(this)); if (p) { insert(p, t, this.nextSibling); if (lively.size) track.split(this, o, t, p); } this.replaceData(o, d.length - o, ''); return t; }
}
class Comment extends CharacterData { constructor(d = '') { super(); return document.createComment(d); } }
class ProcessingInstruction extends CharacterData { get target() { return H.doctype(this[I], 3); } }
class CDATASection extends Text {}
class DocumentType extends Node { get name() { return H.doctype(this[I], 0); } get publicId() { return H.doctype(this[I], 1); } get systemId() { return H.doctype(this[I], 2); } }
def(DocumentType.prototype, ChildNode);
class DocumentFragment extends Node {
  constructor() { super(); return document.createDocumentFragment(); }
  getElementById(id) { return this.querySelector('#' + CSS.escape(id)); }
}
def(DocumentFragment.prototype, ParentNode);

// ---------- elements ----------
const low = s => s.replace(/[A-Z]+/g, c => c.toLowerCase());
const okName = n => /^([A-Za-z][^\0\t\n\f\r \/>]*|[:_\x80-\u{10ffff}][-.\w:\x80-\u{10ffff}]*)$/u.test(n), okAttr = n => n !== '' && !/[\0\t\n\f\r \/>=]/.test(n);
const XMLNS = 'http://www.w3.org/XML/1998/namespace', XMLNSNS = 'http://www.w3.org/2000/xmlns/';
const qname = (ns, q, attr) => {
  ns = ns == null || ns === '' ? null : String(ns); q = String(q);
  const i = q.indexOf(':'), prefix = i < 0 ? null : q.slice(0, i), local = i < 0 ? q : q.slice(i + 1);
  if (prefix !== null && (prefix === '' || /[\0\t\n\f\r \/>]/.test(prefix)) || !(attr ? okAttr(local) : okName(local))) throw err('InvalidCharacterError', `'${q}' is not a valid name`);
  if (prefix !== null && ns === null || prefix === 'xml' && ns !== XMLNS || (q === 'xmlns' || prefix === 'xmlns') !== (ns === XMLNSNS)) throw err('NamespaceError');
  return { ns, prefix, local, q };
};
const SVGNS = 'http://www.w3.org/2000/svg', HTMLNS = 'http://www.w3.org/1999/xhtml', MATHNS = 'http://www.w3.org/1998/Math/MathML';
const MSRC = Symbol('src');
const setAttr = (el, n, v, ns = null) => {
  const id = el[I], ce = el[P] && el[P].ce;
  const old = observers.size || ce ? H.attr(id, n) : null;
  H.setAttr(id, n, v);
  attrHandler(el, n, v);
  if (n === 'src' && el instanceof HTMLElement && el[MSRC]) el[MSRC](); else if (n === 'src' || n === 'srcset' || n === 'href') watchLoad(el);
  queueRecord('attributes', el, { attributeName: ns === null ? n : el[P].an[n].local, attributeNamespace: ns, oldValue: old });
  if (ce && ce.observed.includes(n)) react(el, 'attributeChangedCallback', n, old, v, ns);
};
class DOMTokenList {
  get [Symbol.toStringTag]() { return 'DOMTokenList'; }
  constructor(el, attr) { hide(this, P, [el, attr]); }
  get value() { return this[P][0].getAttribute(this[P][1]) || ''; }
  set value(v) { this[P][0].setAttribute(this[P][1], v); }
  get _() { return [...new Set(this.value.split(/[\t\n\f\r ]+/).filter(Boolean))]; }
  get length() { return this._.length; }
  item(i) { return this._[i >>> 0] ?? null; }
  contains(c) { return this._.includes(String(c)); }
  chk(c) { if (c.some(x => x === '')) throw err('SyntaxError'); if (c.some(x => /[\t\n\f\r ]/.test(x))) throw err('InvalidCharacterError'); return c; }
  put(a) { if (!a.length && !this[P][0].hasAttribute(this[P][1])) return; this.value = a.join(' '); }
  add(...c) { this.chk(c = c.map(String)); this.put([...new Set([...this._, ...c])]); }
  remove(...c) { this.chk(c = c.map(String)); this.put(this._.filter(x => !c.includes(x))); }
  toggle(c, f) { [c] = this.chk([String(c)]); if (this.contains(c)) { if (f === undefined || !f) { this.remove(c); return false; } return true; } if (f === undefined || f) { this.add(c); return true; } return false; }
  replace(a, b) { a = String(a); b = String(b); this.chk([a, b]); if (a === '' || b === '') throw err('SyntaxError'); const l = this._, i = l.indexOf(a); if (i < 0) return false; l[i] = b; this.put([...new Set(l)]); return true; }
  supports() { return true; }
  forEach(f, t) { this._.forEach((x, i) => f.call(t, x, i, this)); }
  entries() { return this._.entries(); } keys() { return this._.keys(); } values() { return this._.values(); }
  toString() { return this.value; }
  [Symbol.iterator]() { return this._[Symbol.iterator](); }
}
const camel = s => s.startsWith('--') ? s : s.replace(/-([a-z])/g, (_, c) => c.toUpperCase());
const kebab = s => s.startsWith('--') ? s : s === 'cssFloat' ? 'float' : s.replace(/[A-Z]/g, c => '-' + c.toLowerCase()).replace(/^(webkit|moz|ms)-/, '-$1-');
const splitDecls = t => {
  const out = []; let d = 0, q = '', s = 0;
  for (let i = 0; i <= t.length; i++) {
    const c = t[i];
    if (q) { if (c === '\\') i++; else if (c === q) q = ''; if (c !== undefined) continue; }
    if (c === '"' || c === "'") q = c; else if (c === '(') d++; else if (c === ')') d--;
    else if ((c === ';' && d <= 0) || c === undefined) { const x = t.slice(s, i), k = x.indexOf(':'); s = i + 1; if (k > 0) { let v = x.slice(k + 1).trim(), im = false; if (/!\s*important$/i.test(v)) { im = true; v = v.replace(/\s*!\s*important$/i, ''); } let n = x.slice(0, k).trim(); if (!n.startsWith('--')) n = n.toLowerCase(); out.push([n, v, im]); } }
  }
  return out;
};
const SH = { margin: 1, padding: 1 }; const SIDES = ['top', 'right', 'bottom', 'left'];
class CSSStyleDeclaration {
  get cssText() { return this[P].get().map(([n, v, i]) => `${n}: ${v}${i ? ' !important' : ''};`).join(' '); }
  set cssText(t) { this[P].set(splitDecls(String(t)).filter(d => H.cssOk(d[0], d[1]))); }
  get length() { return this[P].get().length; }
  item(i) { const d = this[P].get()[i]; return d ? d[0] : ''; }
  getPropertyValue(n) {
    n = String(n); if (!n.startsWith('--')) n = n.toLowerCase();
    const l = this[P].get(); let d = l.find(d => d[0] === n);
    if (d) return d[1];
    const m = /^(margin|padding)-(top|right|bottom|left)$/.exec(n);
    if (m && (d = l.find(d => d[0] === m[1]))) { const v = d[1].split(/\s+(?![^(]*\))/); const i = SIDES.indexOf(m[2]); return v[i] || v[i - 2] || v[0]; }
    if (SH[n]) { const v = SIDES.map(s => l.find(d => d[0] === `${n}-${s}`)); if (v.every(Boolean)) return v.map(x => x[1]).join(' '); }
    return '';
  }
  getPropertyPriority(n) { const d = this[P].get().find(d => d[0] === n); return d && d[2] ? 'important' : ''; }
  setProperty(n, v, pr) {
    n = String(n); if (!n.startsWith('--')) n = n.toLowerCase();
    v = v == null ? '' : String(v).trim();
    if (!v) return void this.removeProperty(n);
    if (!H.cssOk(n, v)) return;
    pr = pr === 'important';
    // A declaration keeps its place unless a later one covers some of the same ground.
    const o = this[P].get(), i = o.findIndex(d => d[0] === n);
    if (i >= 0 && !o.some((d, j) => j !== i && (d[0].startsWith(n + '-') || n.startsWith(d[0] + '-')))) { if (o[i][1] !== v || o[i][2] !== pr) { o[i] = [n, v, pr]; this[P].set(o); } return; }
    const l = o.filter(d => d[0] !== n && !d[0].startsWith(n + '-')); l.push([n, v, pr]); this[P].set(l);
  }
  removeProperty(n) { const old = this.getPropertyValue(n), l = this[P].get(), k = l.filter(d => d[0] !== n && !d[0].startsWith(n + '-')); if (k.length !== l.length) this[P].set(k); return old; }
  get parentRule() { return null; }
  [Symbol.iterator]() { return this[P].get().map(d => d[0])[Symbol.iterator](); }
}
const styleProxy = (get, set) => {
  const t = Object.create(CSSStyleDeclaration.prototype); hide(t, P, { get, set });
  return new Proxy(t, {
    get(o, k) { if (typeof k !== 'string' || k in CSSStyleDeclaration.prototype) { const v = Reflect.get(o, k, o); return typeof v === 'function' ? v.bind(o) : v; } if (/^\d+$/.test(k)) return o.item(+k); return H.cssKnown(kebab(k)) ? o.getPropertyValue(kebab(k)) : undefined; },
    set(o, k, v) { if (k === 'cssText') o.cssText = v; else if (typeof k === 'string') o.setProperty(kebab(k), v); return true; },
    has(o, k) { return typeof k === 'string' && (k in CSSStyleDeclaration.prototype || H.cssKnown(kebab(k))); },
  });
};
class DOMRectReadOnly {
  constructor(x = 0, y = 0, w = 0, h = 0) { this.x = x; this.y = y; this.width = w; this.height = h; }
  get left() { return Math.min(this.x, this.x + this.width); } get top() { return Math.min(this.y, this.y + this.height); }
  get right() { return Math.max(this.x, this.x + this.width); } get bottom() { return Math.max(this.y, this.y + this.height); }
  toJSON() { const { x, y, width, height, top, right, bottom, left } = this; return { x, y, width, height, top, right, bottom, left }; }
  static fromRect(r = {}) { return new this(r.x, r.y, r.width, r.height); }
}
class DOMRect extends DOMRectReadOnly {}
class NamedNodeMap extends Array { static get [Symbol.species]() { return Array; } item(i) { return this[i >>> 0] || null; } getNamedItem(n) { return this[P].getAttributeNode(n); } getNamedItemNS(s, n) { return this[P].getAttributeNodeNS(s, n); } setNamedItem(a) { return this[P].setAttributeNode(a); } setNamedItemNS(a) { return this[P].setAttributeNode(a); } removeNamedItem(n) { const a = this[P].getAttributeNode(n); if (!a) throw err('NotFoundError'); this[P].removeAttribute(n); return a; } removeNamedItemNS(s, n) { const a = this[P].getAttributeNodeNS(s, n); if (!a) throw err('NotFoundError'); this[P].removeAttributeNS(s, n); return a; } }
const attrMap = el => { const p = el[P] || hide(el, P, {})[P]; return p.at || (p.at = Object.create(null)); };
const attrOf = (el, n) => { const m = attrMap(el); if (m[n] && m[n][P].el === el) return m[n]; const a = Object.create(Attr.prototype); hide(a, P, { el, n, q: el[P].an && el[P].an[n] }); return m[n] = a; };
const fragFrom = (ctx, html) => { loosen(1); return wrap(H.parse(ctx, String(html))); };
class Element extends Node {
  get localName() { const q = this[P] && this[P].q; return q ? q.local : H.name(this[I]); }
  get tagName() { const q = this[P] && this[P].q, n = q ? q.q : H.name(this[I]); return H.ns(this[I]) === 0 && ownerOf(this)[XML] !== true ? n.replace(/[a-z]+/g, c => c.toUpperCase()) : n; }
  get prefix() { const q = this[P] && this[P].q; return q ? q.prefix : null; }
  get namespaceURI() { const q = this[P] && this[P].q; return q ? q.ns : [HTMLNS, SVGNS, MATHNS][H.ns(this[I])] || null; }
  get id() { return H.attr(this[I], 'id') || ''; } set id(v) { this.setAttribute('id', v); }
  get className() { return H.attr(this[I], 'class') || ''; } set className(v) { this.setAttribute('class', v); }
  get slot() { return this.getAttribute('slot') || ''; } set slot(v) { this.setAttribute('slot', v); }
  get classList() { return this[P] && this[P].cl || ((this[P] || hide(this, P, {})[P]).cl = new DOMTokenList(this, 'class')); }
  set classList(v) { this.className = v; }
  get attributes() {
    const names = H.attrs(this[I]), el = this, a = names.map(n => attrOf(el, n));
    Object.setPrototypeOf(a, NamedNodeMap.prototype); hide(a, P, el); return a;
  }
  getAttribute(n) { return H.attr(this[I], this.lc(n)); }
  lc(n) { n = String(n); return H.ns(this[I]) === 0 ? low(n) : n; }
  // The attribute's full name for a namespace and local name.
  ln(ns, n) { n = String(n); ns = ns == null || ns === '' ? null : String(ns); const m = this[P] && this[P].an; if (m) for (const k in m) if (m[k].ns === ns && m[k].local === n) return k; if (ns === 'http://www.w3.org/1999/xlink') return 'xlink:' + n; if (ns === XMLNS) return 'xml:' + n; return ns === null && !(m && m[n]) ? n : null; }
  getAttributeNS(ns, n) { const k = this.ln(ns, n); return k === null ? null : H.attr(this[I], k); }
  getAttributeNames() { return H.attrs(this[I]); }
  getAttributeNode(n) { return this.hasAttribute(n) ? attrOf(this, this.lc(n)) : null; }
  hasAttribute(n) { return H.attr(this[I], this.lc(n)) !== null; }
  hasAttributeNS(ns, n) { return this.getAttributeNS(ns, n) !== null; }
  getAttributeNodeNS(ns, n) { const k = this.ln(ns, n); return k !== null && H.attr(this[I], k) !== null ? attrOf(this, k) : null; }
  hasAttributes() { return H.attrs(this[I]).length > 0; }
  setAttribute(n, v) { if (arguments.length < 2) throw new TypeError('2 arguments required'); n = this.lc(n); if (!okAttr(n)) throw err('InvalidCharacterError'); setAttr(this, n, String(v)); }
  setAttributeNS(ns, n, v) { const q = qname(ns, n, true), old = this.ln(q.ns, q.local), k = old !== null && H.attr(this[I], old) !== null ? old : q.q; if (q.ns !== null) { const p = this[P] || hide(this, P, {})[P]; (p.an || (p.an = {}))[k] = q; } setAttr(this, k, String(v), q.ns); }
  setAttributeNode(a) { if (!(a instanceof Attr)) throw new TypeError('not an Attr'); if (a.ownerElement && a.ownerElement !== this) throw err('InUseAttributeError'); const old = this.getAttributeNode(a.name); if (old === a) return a; const v = a.value; if (old) { old[P].v = old.value; old[P].el = null; } if (a.namespaceURI !== null) this.setAttributeNS(a.namespaceURI, a.name, v); else setAttr(this, a.name, v); a[P].el = this; attrMap(this)[a.name] = a; return old; }
  setAttributeNodeNS(a) { return this.setAttributeNode(a); }
  removeAttributeNode(a) { if (!(a instanceof Attr) || a.ownerElement !== this) throw err('NotFoundError'); this.removeAttribute(a.name); return a; }
  removeAttribute(n) {
    n = this.lc(n); const old = H.attr(this[I], n); if (old === null) return;
    const at = this[P] && this[P].at && this[P].at[n]; if (at) { at[P].v = old; at[P].el = null; delete this[P].at[n]; }
    H.delAttr(this[I], n); attrHandler(this, n, null); if (this[P] && this[P].an) delete this[P].an[n];
    queueRecord('attributes', this, { attributeName: n, oldValue: old });
    const ce = this[P] && this[P].ce; if (ce && ce.observed.includes(n)) react(this, 'attributeChangedCallback', n, old, null, null);
  }
  removeAttributeNS(ns, n) { const k = this.ln(ns, n); if (k !== null && H.attr(this[I], k) !== null) this.removeAttribute(k); }
  toggleAttribute(n, f) { if (!okAttr(String(n))) throw err('InvalidCharacterError'); const h = this.hasAttribute(n); if (f === undefined ? h : !f) { this.removeAttribute(n); return false; } if (!h) this.setAttribute(n, ''); return true; }
  matches(s) { const r = H.matches(this[I], String(s)); if (r < 0) throw err('SyntaxError', `'${s}' is not a valid selector`); return r === 1; }
  webkitMatchesSelector(s) { return this.matches(s); }
  closest(s) { const r = H.closest(this[I], String(s)); if (r === -2) throw err('SyntaxError', `'${s}' is not a valid selector`); return wrap(r); }
  get innerHTML() { return H.html(this[I], false); }
  set innerHTML(v) { const t = H.name(this[I]) === 'template' && this.content || this; const f = fragFrom(this[I], v == null ? '' : v); H.noscript(f[I]); clear(t); insert(t, f, null); }
  get outerHTML() { return H.html(this[I], true); }
  set outerHTML(v) { const p = this.parentNode; if (!p) return; const f = fragFrom(p[I], v); H.noscript(f[I]); this.replaceWith(f); }
  insertAdjacentHTML(w, h) { w = w.toLowerCase(); const out = w === 'beforebegin' || w === 'afterend'; const f = fragFrom((out ? this.parentNode : this)[I], h); H.noscript(f[I]); this.insertAdjacentElement(w, f); }
  insertAdjacentElement(w, e) { switch (w.toLowerCase()) { case 'beforebegin': this.before(e); break; case 'afterbegin': this.prepend(e); break; case 'beforeend': this.append(e); break; case 'afterend': this.after(e); break; default: throw err('SyntaxError'); } return e; }
  insertAdjacentText(w, t) { this.insertAdjacentElement(w, document.createTextNode(t)); }
  getBoundingClientRect() { const r = H.rect(this[I]); return new DOMRect(r[0], r[1], r[2], r[3]); }
  getClientRects() { const r = this.getBoundingClientRect(); const a = r.width || r.height ? [r] : []; a.item = i => a[i]; return a; }
  get clientLeft() { return Math.round(H.client(this[I])[0]); } get clientTop() { return Math.round(H.client(this[I])[1]); }
  get clientWidth() { return Math.round(H.client(this[I])[2]); } get clientHeight() { return Math.round(H.client(this[I])[3]); }
  get scrollWidth() { return Math.round(H.client(this[I])[4]); } get scrollHeight() { return Math.round(H.client(this[I])[5]); }
  get scrollLeft() { return H.client(this[I])[6]; } set scrollLeft(v) { H.scrollBox(this[I], +v || 0, this.scrollTop); }
  get scrollTop() { return H.client(this[I])[7]; } set scrollTop(v) { H.scrollBox(this[I], this.scrollLeft, +v || 0); }
  scrollTo(x, y) { if (x && typeof x === 'object') { y = x.top; x = x.left; } H.scrollBox(this[I], x == null ? this.scrollLeft : +x, y == null ? this.scrollTop : +y); }
  scroll(x, y) { this.scrollTo(x, y); }
  scrollBy(x, y) { if (x && typeof x === 'object') { y = x.top; x = x.left; } this.scrollTo(this.scrollLeft + (+x || 0), this.scrollTop + (+y || 0)); }
  scrollIntoView(o) { H.scrollInto(this[I], o === false || (o && o.block === 'end') ? 1 : o && o.block === 'center' ? 0.5 : o && o.block === 'nearest' ? -1 : 0); }
  setPointerCapture() {} releasePointerCapture() {} hasPointerCapture() { return false; }
  checkVisibility() { const s = getComputedStyle(this); return this.isConnected && s.display !== 'none' && this.getBoundingClientRect().width > 0; }
  animate(_, o) { const a = new EventTarget(); Object.assign(a, { currentTime: 0, playState: 'finished', cancel() {}, finish() {}, play() {}, pause() {}, reverse() {}, onfinish: null, finished: Promise.resolve(a), ready: Promise.resolve(a) }); setTimeout(() => a.onfinish && a.onfinish({}), typeof o === 'number' ? o : (o && o.duration) || 0); return a; }
  getAnimations() { return []; }
}
def(Element.prototype, ParentNode); def(Element.prototype, ChildNode);

class Attr extends Node {
  constructor() { super(); throw new TypeError('Illegal constructor'); }
  get nodeType() { return 2; } get nodeName() { return this[P].n; } get name() { return this[P].n; } get localName() { const q = this[P].q; return q ? q.local : this[P].n; } get prefix() { const q = this[P].q; return q ? q.prefix : null; } get namespaceURI() { const q = this[P].q; return q ? q.ns : /^xlink:/.test(this[P].n) ? 'http://www.w3.org/1999/xlink' : null; }
  get ownerElement() { return this[P].el; } get specified() { return true; } get ownerDocument() { return this[P].el ? ownerOf(this[P].el) : document; }
  get value() { const { el, n, v } = this[P]; return el ? H.attr(el[I], n) || '' : v || ''; } set value(v) { const p = this[P]; if (p.el) setAttr(p.el, p.n, String(v)); else p.v = String(v); }
  get nodeValue() { return this.value; } set nodeValue(v) { this.value = v === null ? '' : v; } get textContent() { return this.value; } set textContent(v) { this.value = v === null ? '' : v; }
  get parentNode() { return null; } get childNodes() { return new NodeList([]); } get firstChild() { return null; } get lastChild() { return null; } get nextSibling() { return null; } get previousSibling() { return null; } get isConnected() { return !!this[P].el && this[P].el.isConnected; } hasChildNodes() { return false; }
  appendChild() { throw err('HierarchyRequestError'); } insertBefore() { throw err('HierarchyRequestError'); } contains(o) { return o === this; } getRootNode() { return this[P].el ? this[P].el.getRootNode() : this; } cloneNode() { const a = Object.create(Attr.prototype); hide(a, P, { el: null, n: this.name, v: this.value, q: this[P].q }); return a; } isEqualNode(o) { return !!o && o.nodeType === 2 && o.name === this.name && o.value === this.value && o.namespaceURI === this.namespaceURI; }
}
const styleOf = el => (el[P] || hide(el, P, {})[P]).st || (el[P].st = (() => {
  let src = null, cur = [];
  return styleProxy(() => { const a = H.attr(el[I], 'style') || ''; if (a !== src) { src = a; cur = splitDecls(a); } return cur; }, l => {
    setAttr(el, 'style', l.map(([n, v, i]) => `${n}: ${v}${i ? ' !important' : ''};`).join(' ')); });
})());
const datasetOf = el => new Proxy({}, {
  get(_, k) { if (typeof k !== 'string') return undefined; const v = H.attr(el[I], 'data-' + k.replace(/[A-Z]/g, c => '-' + c.toLowerCase())); return v === null ? undefined : v; },
  set(_, k, v) { setAttr(el, 'data-' + k.replace(/[A-Z]/g, c => '-' + c.toLowerCase()), String(v)); return true; },
  has(_, k) { return typeof k === 'string' && H.attr(el[I], 'data-' + k.replace(/[A-Z]/g, c => '-' + c.toLowerCase())) !== null; },
  deleteProperty(_, k) { el.removeAttribute('data-' + k.replace(/[A-Z]/g, c => '-' + c.toLowerCase())); return true; },
  ownKeys() { return H.attrs(el[I]).filter(n => n.startsWith('data-')).map(n => n.slice(5).replace(/-([a-z])/g, (_, c) => c.toUpperCase())); },
  getOwnPropertyDescriptor(t, k) { const v = this.get(t, k); return v === undefined ? undefined : { value: v, enumerable: true, configurable: true, writable: true }; },
});
// Reflected attributes: s = string, b = boolean, n = number, u = URL.
const reflect = (C, spec) => {
  for (const x of spec.split(' ')) {
    const [prop, kind = 's', attr = prop.toLowerCase(), d] = x.split(':');
    Object.defineProperty(C.prototype, prop, { configurable: true, enumerable: true,
      get() { const v = H.attr(this[I], attr); return kind === 'b' ? v !== null : kind === 'n' ? (v === null || isNaN(parseInt(v)) ? +(d || 0) : parseInt(v)) : kind === 'u' ? (v === null ? '' : H.url(v, null) || v) : v === null ? d || '' : v; },
      set(v) { if (kind === 'b') { if (v) setAttr(this, attr, ''); else this.removeAttribute(attr); } else setAttr(this, attr, String(v)); } });
  }
};
const creating = []; let upgrading = false; // custom elements under construction
class HTMLElement extends Element {
  constructor() {
    super();
    const d = [...registry.values()].find(d => d.C === new.target);
    if (!d) throw new TypeError('Illegal constructor');
    if (creating.length && creating[creating.length - 1]) { const e = creating[creating.length - 1]; creating[creating.length - 1] = null; Object.setPrototypeOf(e, new.target.prototype); return e; }
    const save = upgrading; upgrading = true;
    const e = wrap(H.create(d.name, 0)); upgrading = save;
    Object.setPrototypeOf(e, new.target.prototype);
    (e[P] || hide(e, P, {})[P]).ce = d;
    return e;
  }
  get style() { return styleOf(this); } set style(v) { styleOf(this).cssText = v; }
  get dataset() { return (this[P] || hide(this, P, {})[P]).ds || (this[P].ds = datasetOf(this)); }
  get innerText() { return H.innerText(this[I]); }
  set innerText(v) { clear(this); String(v).split('\n').forEach((l, i) => { if (i) this.appendChild(document.createElement('br')); if (l) this.appendChild(document.createTextNode(l)); }); }
  get outerText() { return this.innerText; }
  get offsetWidth() { return Math.round(H.box(this[I])[2]); } get offsetHeight() { return Math.round(H.box(this[I])[3]); }
  get offsetParent() { if (!H.rect(this[I])[4]) return null; for (let p = this.parentElement; p; p = p.parentElement) { if (p.localName === 'body' || H.style(p[I], 'position') !== 'static' || /^(td|th|table)$/.test(p.localName)) return p; } return null; }
  get offsetLeft() { return this.off(0); } get offsetTop() { return this.off(1); }
  off(i) { const p = this.offsetParent, r = H.box(this[I]); return Math.round(!p || p.localName === 'body' ? r[i] : r[i] - H.box(p[I])[i] - H.client(p[I])[i]); }
  get isContentEditable() { return !!this.closest('[contenteditable]:not([contenteditable=false])'); }
  get contentEditable() { return this.getAttribute('contenteditable') || 'inherit'; } set contentEditable(v) { this.setAttribute('contenteditable', v); }
  get tabIndex() { const v = parseInt(this.getAttribute('tabindex')); return isNaN(v) ? (/^(a|button|input|select|textarea|iframe)$/.test(this.localName) ? 0 : -1) : v; } set tabIndex(v) { this.setAttribute('tabindex', v); }
  get draggable() { return this.getAttribute('draggable') === 'true'; } set draggable(v) { this.setAttribute('draggable', !!v); }
  get hidden() { return this.hasAttribute('hidden'); } set hidden(v) { this.toggleAttribute('hidden', !!v); }
  get inert() { return this.hasAttribute('inert'); } set inert(v) { this.toggleAttribute('inert', !!v); }
  click() { if (this.disabled) return; const e = new PointerEvent('click', { bubbles: true, cancelable: true, composed: true, view: G }); clickWith(this, e); }
  focus() { focus(this); } blur() { if (document.activeElement === this) focus(null); }
  attachInternals() { return { setFormValue() {}, setValidity() {}, states: new Set(), form: null }; }
  popTurn(on) { if (this.getAttribute('popover') === null) throw err('NotSupportedError', 'Not a popover.'); if (!this.isConnected) throw err('InvalidStateError'); if (H.isOver(this[I]) === on) return on; const s = on ? ['closed', 'open'] : ['open', 'closed'], o = { oldState: s[0], newState: s[1], cancelable: on }; if (!fire(this, new ToggleEvent('beforetoggle', o))) return !on; if (on) { if (this.getAttribute('popover') !== 'manual') for (const p of document.querySelectorAll('[popover]:popover-open')) if (p !== this && p.getAttribute('popover') !== 'manual' && !p.contains(this)) p.hidePopover(); H.raise(this[I], false); } else H.lower(this[I], false); setTimeout(() => fire(this, new ToggleEvent('toggle', { ...o, cancelable: false })), 0); return on; }
  showPopover() { this.popTurn(true); } hidePopover() { this.popTurn(false); } togglePopover(f) { const w = typeof f === 'boolean' ? f : f && typeof f === 'object' && 'force' in f ? !!f.force : !H.isOver(this[I]); return this.popTurn(w); }
}
reflect(HTMLElement, 'title lang dir accessKey autocapitalize nonce enterKeyHint inputMode role');
handlers(HTMLElement.prototype, HANDLERS);
for (const a of 'atomic autoComplete busy checked controls:controls current describedBy disabled expanded hasPopup hidden invalid label labelledBy level live modal orientation placeholder pressed readOnly required selected sort valueMax valueMin valueNow valueText'.split(' ')) { const n = a.split(':')[0], at = 'aria-' + n.toLowerCase(); Object.defineProperty(Element.prototype, 'aria' + n[0].toUpperCase() + n.slice(1), { get() { return this.getAttribute(at); }, set(v) { v == null ? this.removeAttribute(at) : this.setAttribute(at, v); }, configurable: true }); }
class HTMLUnknownElement extends HTMLElement {}
let focused = null;
const focus = (el, fromHost) => {
  if (el === focused) return;
  const old = focused; focused = el;
  if (!fromHost) H.focus(el ? el[I] : -1);
  if (old) { if (old[P] && old[P].dirty) { old[P].dirty = false; fire(old, new Event('change', { bubbles: true })); } fire(old, new FocusEvent('blur', { relatedTarget: el })); fire(old, new FocusEvent('focusout', { bubbles: true, relatedTarget: el })); }
  if (el) { fire(el, new FocusEvent('focus', { relatedTarget: old })); fire(el, new FocusEvent('focusin', { bubbles: true, relatedTarget: old })); }
};

const cls = (name, tags, base = HTMLElement, spec, proto) => {
  const C = { [name]: class extends base {} }[name];
  if (spec) reflect(C, spec);
  if (proto) def(C.prototype, proto);
  for (const t of tags.split(' ')) if (t) classes[t] = C;
  G[name] = C; return C;
};
// Elements with no interface of their own.
for (const t of 'abbr address article aside b bdi bdo cite code dd dfn dt em figcaption figure footer header hgroup i kbd main mark nav noscript rp rt ruby s samp search section small strong sub summary sup u var wbr center tt big strike noembed noframes nobr acronym basefont plaintext rb rtc'.split(' ')) classes[t] = HTMLElement;
const urlParts = {}; for (const k of ['protocol', 'host', 'hostname', 'port', 'pathname', 'search', 'hash', 'username', 'password']) Object.defineProperty(urlParts, k, { enumerable: true, configurable: true, get() { try { return new URL(this.href)[k]; } catch { return k === 'protocol' ? ':' : ''; } }, set(v) { let u; try { u = new URL(this.href); } catch { return; } u[k] = v; this.href = u.href; } });
Object.defineProperty(urlParts, 'origin', { enumerable: true, get() { try { return new URL(this.href).origin; } catch { return ''; } } });
const A = cls('HTMLAnchorElement', 'a', HTMLElement, 'href:u target rel download ping hreflang type name referrerPolicy', urlParts);
def(A.prototype, { get text() { return this.textContent; }, set text(v) { this.textContent = v; }, get relList() { return new DOMTokenList(this, 'rel'); }, toString() { return this.href; } });
cls('HTMLAreaElement', 'area', HTMLElement, 'href:u target alt coords shape', urlParts);
cls('HTMLDivElement', 'div', HTMLElement, 'align'); cls('HTMLSpanElement', 'span'); cls('HTMLParagraphElement', 'p', HTMLElement, 'align');
cls('HTMLHeadingElement', 'h1 h2 h3 h4 h5 h6', HTMLElement, 'align'); cls('HTMLBRElement', 'br'); cls('HTMLHRElement', 'hr');
cls('HTMLUListElement', 'ul'); cls('HTMLOListElement', 'ol', HTMLElement, 'start:n:start:1 reversed:b type'); cls('HTMLLIElement', 'li', HTMLElement, 'value:n'); cls('HTMLDListElement', 'dl'); cls('HTMLMenuElement', 'menu');
cls('HTMLPreElement', 'pre listing xmp'); cls('HTMLQuoteElement', 'blockquote q', HTMLElement, 'cite:u'); cls('HTMLModElement', 'ins del', HTMLElement, 'cite:u dateTime'); cls('HTMLTimeElement', 'time', HTMLElement, 'dateTime'); cls('HTMLDataElement', 'data', HTMLElement, 'value');
cls('HTMLHtmlElement', 'html'); cls('HTMLHeadElement', 'head'); cls('HTMLBodyElement', 'body', HTMLElement, 'text bgColor:s:bgcolor'); cls('HTMLTitleElement', 'title', HTMLElement, '', { get text() { return this.textContent; }, set text(v) { this.textContent = v; } });
cls('HTMLBaseElement', 'base', HTMLElement, 'href:u target'); cls('HTMLMetaElement', 'meta', HTMLElement, 'name content httpEquiv:s:http-equiv media charset'); cls('HTMLMapElement', 'map', HTMLElement, 'name'); cls('HTMLFontElement', 'font', HTMLElement, 'color face size');
cls('HTMLLinkElement', 'link', HTMLElement, 'href:u rel media type as sizes integrity crossOrigin disabled:b hreflang', { get relList() { return new DOMTokenList(this, 'rel'); }, get sheet() { return /\bstylesheet\b/i.test(this.rel) ? sheetOf(this) : null; } });
cls('HTMLStyleElement', 'style', HTMLElement, 'media type', { get sheet() { return this.isConnected ? sheetOf(this) : null; }, get disabled() { return false; } });
cls('HTMLScriptElement', 'script', HTMLElement, 'src:u type defer:b noModule:b crossOrigin integrity charset event', { get text() { return H.text(this[I]); }, set text(v) { this.textContent = v; }, get async() { return this[P] && this[P].async !== undefined ? this[P].async : this.hasAttribute('async'); }, set async(v) { (this[P] || hide(this, P, {})[P]).async = !!v; this.toggleAttribute('async', !!v); } });
G.HTMLScriptElement.supports = t => t === 'classic' || t === 'module' || t === 'importmap';
const Img = cls('HTMLImageElement', 'img', HTMLElement, 'src:u alt srcset sizes loading decoding crossOrigin useMap:s:usemap isMap:b:ismap referrerPolicy fetchPriority name', {
  get width() { const r = H.box(this[I]); return r[4] ? Math.round(r[2]) : parseInt(this.getAttribute('width')) || this.naturalWidth; }, set width(v) { this.setAttribute('width', v); },
  get height() { const r = H.box(this[I]); return r[4] ? Math.round(r[3]) : parseInt(this.getAttribute('height')) || this.naturalHeight; }, set height(v) { this.setAttribute('height', v); },
  get naturalWidth() { return H.imgState(this[I])[1]; }, get naturalHeight() { return H.imgState(this[I])[2]; },
  get complete() { return H.imgState(this[I])[0] !== 0; }, get currentSrc() { return this.src; },
  decode() { return new Promise((ok, no) => { const s = H.imgState(this[I])[0]; if (s === 1) return ok(); if (s === 2) return no(err('EncodingError')); this.addEventListener('load', () => ok(), { once: true }); this.addEventListener('error', () => no(err('EncodingError')), { once: true }); }); },
});
G.Image = function (w, h) { const i = document.createElement('img'); if (w !== undefined) i.width = w; if (h !== undefined) i.height = h; return i; }; G.Image.prototype = Img.prototype;
cls('HTMLPictureElement', 'picture'); cls('HTMLSourceElement', 'source', HTMLElement, 'src:u srcset sizes media type'); cls('HTMLTrackElement', 'track', HTMLElement, 'src:u');
const iframe = { get contentWindow() { const n = H.frameNo(this[I]); return n < 0 ? null : X.winOf(n); }, get contentDocument() { const n = H.frameNo(this[I]), w = n < 0 ? null : H.frameWin(n); return w && w.document; }, getSVGDocument() { return this.contentDocument; } };
cls('HTMLIFrameElement', 'iframe', HTMLElement, 'src:u srcdoc name width height allow loading sandbox referrerPolicy', iframe); cls('HTMLEmbedElement', 'embed', HTMLElement, 'src:u type'); cls('HTMLObjectElement', 'object', HTMLElement, 'data:u type name', iframe); cls('HTMLParamElement', 'param'); cls('HTMLFrameSetElement', 'frameset'); cls('HTMLFrameElement', 'frame');
// The rest of these is in media.js.
const Media = cls('HTMLMediaElement', '', HTMLElement, 'src:u autoplay:b loop:b controls:b'); cls('HTMLVideoElement', 'video', Media, 'poster:u width:n height:n playsInline:b'); cls('HTMLAudioElement', 'audio', Media);
G.Audio = function Audio(s) { if (!new.target) throw new TypeError('Illegal constructor'); const a = document.createElement('audio'); a.setAttribute('preload', 'auto'); if (s !== undefined) a.src = s; return a; }; G.Audio.prototype = G.HTMLAudioElement.prototype;
cls('HTMLTemplateElement', 'template', HTMLElement, '', { get content() { return wrap(H.content(this[I])); } });
cls('HTMLSlotElement', 'slot', HTMLElement, 'name', { assignedNodes() { return []; }, assignedElements() { return []; } });
cls('HTMLDetailsElement', 'details', HTMLElement, 'open:b name'); cls('HTMLDialogElement', 'dialog', HTMLElement, 'open:b', { show() { this.open = true; }, showModal() { if (this.open && !this.hasAttribute('open')) return; if (!this.isConnected) throw err('InvalidStateError', 'The dialog is not in a document.'); this.open = true; H.raise(this[I], true); const f = this.querySelector('[autofocus]') || this.querySelector('button, input, select, textarea, a[href], [tabindex]'); if (f) f.focus(); }, close(v) { if (!this.open) return; if (v !== undefined) this.returnValue = v; this.open = false; H.lower(this[I], true); setTimeout(() => fire(this, new Event('close')), 0); } });
// tables
const rowsOf = n => [...n.children].filter(c => c.localName === 'tr');
const mk = (p, t, before) => { const e = document.createElement(t); insert(p, e, before || null); return e; };
const at = (l, i) => i === -1 || i === undefined || i >= l.length ? null : l[i];
cls('HTMLTableElement', 'table', HTMLElement, 'align border cellPadding:s:cellpadding cellSpacing:s:cellspacing width', {
  get rows() { return live(() => { const s = [...this.children], f = t => s.filter(c => c.localName === t).flatMap(rowsOf); return [...f('thead'), ...s.flatMap(c => c.localName === 'tr' ? [c] : c.localName === 'tbody' ? rowsOf(c) : []), ...f('tfoot')]; }); },
  get tBodies() { return live(() => [...this.children].filter(c => c.localName === 'tbody')); },
  get tHead() { return this.querySelector(':scope > thead'); }, set tHead(v) { if (v !== null && !(v instanceof HTMLElement)) throw new TypeError('not a table section'); if (v && v.localName !== 'thead') throw err('HierarchyRequestError'); const o = this.tHead; if (o === v) return; if (o) o.remove(); if (v) insert(this, v, [...this.children].find(c => c.localName !== 'caption' && c.localName !== 'colgroup') || null); },
  get tFoot() { return this.querySelector(':scope > tfoot'); }, set tFoot(v) { if (v !== null && !(v instanceof HTMLElement)) throw new TypeError('not a table section'); if (v && v.localName !== 'tfoot') throw err('HierarchyRequestError'); const o = this.tFoot; if (o === v) return; if (o) o.remove(); if (v) insert(this, v, null); },
  get caption() { return this.querySelector(':scope > caption'); }, set caption(v) { if (v !== null && !(v instanceof HTMLElement && v.localName === 'caption')) throw new TypeError('not a caption'); const o = this.caption; if (o === v) return; if (o) o.remove(); if (v) insert(this, v, this.firstChild); },
  createTHead() { return this.tHead || mk(this, 'thead', [...this.children].find(c => c.localName !== 'caption' && c.localName !== 'colgroup')); }, createTFoot() { return this.tFoot || mk(this, 'tfoot'); }, createTBody() { const b = [...this.tBodies].pop(); return mk(this, 'tbody', b && b.nextSibling); }, createCaption() { return this.caption || mk(this, 'caption', this.firstChild); },
  deleteTHead() { const h = this.tHead; h && h.remove(); }, deleteTFoot() { const h = this.tFoot; h && h.remove(); }, deleteCaption() { const h = this.caption; h && h.remove(); }, insertRow(i) { const r = at(this.rows, i); if (r) return mk(r.parentNode, 'tr', r); const b = [...this.tBodies].pop() || mk(this, 'tbody'); return mk(b, 'tr'); }, deleteRow(i) { const r = this.rows; (i === -1 ? r[r.length - 1] : r[i]).remove(); },
});
cls('HTMLTableSectionElement', 'thead tbody tfoot', HTMLElement, '', { get rows() { return live(() => rowsOf(this)); }, insertRow(i) { return mk(this, 'tr', at(this.rows, i)); }, deleteRow(i) { const r = this.rows; (i === -1 ? r[r.length - 1] : r[i]).remove(); } });
cls('HTMLTableRowElement', 'tr', HTMLElement, '', { get cells() { return live(() => [...this.children].filter(c => /^t[dh]$/.test(c.localName))); }, get rowIndex() { const t = this.closest('table'); return t ? [...t.rows].indexOf(this) : -1; }, get sectionRowIndex() { return rowsOf(this.parentNode).indexOf(this); }, insertCell(i) { return mk(this, 'td', at(this.cells, i)); }, deleteCell(i) { const r = this.cells; (i === -1 ? r[r.length - 1] : r[i]).remove(); } });
cls('HTMLTableCellElement', 'td th', HTMLElement, 'colSpan:n:colspan:1 rowSpan:n:rowspan:1 headers scope abbr', { get cellIndex() { return this.parentNode ? [...this.parentNode.cells].indexOf(this) : -1; } }); cls('HTMLTableColElement', 'col colgroup', HTMLElement, 'span:n:span:1'); cls('HTMLTableCaptionElement', 'caption');

// forms
const formOf = e => { const f = e.getAttribute('form'); return f ? document.getElementById(f) : e.closest('form'); };
const isField = e => /^(input|select|textarea|button|fieldset|output|object)$/.test(e.localName);
const labelsOf = e => new NodeList(e.id ? [...document.querySelectorAll(`label[for="${CSS.escape(e.id)}"]`), ...(e.closest('label') ? [e.closest('label')] : [])] : e.closest('label') ? [e.closest('label')] : []);
const valid = {
  get validity() {
    const v = this.value || '', t = this.type, s = { valueMissing: false, typeMismatch: false, patternMismatch: false, tooLong: false, tooShort: false, rangeUnderflow: false, rangeOverflow: false, stepMismatch: false, badInput: false, customError: !!(this[P] && this[P].cv) };
    if (!this.disabled) {
      if (this.required) s.valueMissing = t === 'checkbox' ? !this.checked : t === 'radio' ? !(this.form || document).querySelector(`input[type=radio][name="${CSS.escape(this.name)}"]:checked`) : !v;
      if (v && t === 'email') s.typeMismatch = !/^[^\s@]+@[^\s@]+$/.test(v); if (v && t === 'url') s.typeMismatch = !URL.canParse(v);
      const p = this.getAttribute('pattern'); if (v && p) try { s.patternMismatch = !new RegExp(`^(?:${p})$`, 'v').test(v); } catch {}
      if (v && t === 'number') { const n = +v, a = this.getAttribute('min'), b = this.getAttribute('max'); s.rangeUnderflow = a !== null && a !== '' && n < +a; s.rangeOverflow = b !== null && b !== '' && n > +b; }
      const ml = this.getAttribute('minlength'); if (v && ml && this[P] && this[P].dirty !== undefined) s.tooShort = v.length < +ml;
    }
    s.valid = !Object.values(s).some(Boolean); return s;
  },
  get validationMessage() { const v = this.validity; return v.valid ? '' : (this[P] && this[P].cv) || (v.valueMissing ? 'Please fill out this field.' : 'Please match the requested format.'); },
  get willValidate() { return !this.disabled; },
  checkValidity() { const ok = this.validity.valid; if (!ok) fire(this, new Event('invalid', { cancelable: true })); return ok; },
  reportValidity() { return this.checkValidity(); },
  setCustomValidity(m) { (this[P] || hide(this, P, {})[P]).cv = String(m); },
};
const field = { get form() { return formOf(this); }, get labels() { return labelsOf(this); } };
const sel = {
  get selectionStart() { return H.sel(this[I])[0]; }, set selectionStart(v) { this.setSelectionRange(v, Math.max(v, this.selectionEnd)); }, get selectionEnd() { return H.sel(this[I])[1]; }, set selectionEnd(v) { this.setSelectionRange(Math.min(v, this.selectionStart), v); }, get selectionDirection() { return 'none'; },
  setSelectionRange(a, b) { H.setSel(this[I], a, b); }, select() { this.setSelectionRange(0, this.value.length); },
  setRangeText(t, a = this.selectionStart, b = this.selectionEnd) { const v = this.value; this.value = v.slice(0, a) + t + v.slice(b); },
};
const toggleTypes = /^(checkbox|radio)$/;
const Input = cls('HTMLInputElement', 'input', HTMLElement, 'name placeholder defaultValue:s:value defaultChecked:b:checked disabled:b readOnly:b:readonly required:b multiple:b autofocus:b min max step pattern accept alt src:u autocomplete size:n:size:20 maxLength:n:maxlength:-1 minLength:n:minlength:-1 formAction:u:formaction formMethod:s:formmethod', {
  get type() { const t = (this.getAttribute('type') || 'text').toLowerCase(); return /^(button|checkbox|color|date|datetime-local|email|file|hidden|image|month|number|password|radio|range|reset|search|submit|tel|text|time|url|week)$/.test(t) ? t : 'text'; }, set type(v) { this.setAttribute('type', v); },
  get value() { const t = this.type; if (toggleTypes.test(t)) return this.hasAttribute('value') ? this.getAttribute('value') : 'on'; if (t === 'file') return ''; return H.value(this[I]); },
  set value(v) { const t = this.type; if (/^(checkbox|radio|hidden|submit|button|reset|image)$/.test(t)) this.setAttribute('value', v); else H.setValue(this[I], v == null ? '' : String(v)); },
  get checked() { return H.checked(this[I]); }, set checked(v) { H.setChecked(this[I], !!v); if (v && this.type === 'radio') radioOff(this); },
  get indeterminate() { return !!(this[P] && this[P].ind); }, set indeterminate(v) { (this[P] || hide(this, P, {})[P]).ind = !!v; },
  get valueAsNumber() { return this.value === '' ? NaN : +this.value; }, set valueAsNumber(v) { this.value = String(v); }, get valueAsDate() { return this.value ? new Date(this.value) : null; },
  get files() { const l = (this[P] && this[P].files) || []; l.item = i => l[i] || null; return l; }, set files(v) { (this[P] || hide(this, P, {})[P]).files = v; }, get list() { return document.getElementById(this.getAttribute('list')); },
  stepUp(n = 1) { this.value = String((+this.value || 0) + n * (+this.step || 1)); }, stepDown(n = 1) { this.stepUp(-n); }, showPicker() {},
});
const radioOff = r => { for (const o of (r.form || document).querySelectorAll(`input[type=radio][name="${CSS.escape(r.name)}"]`)) if (o !== r && H.checked(o[I])) H.setChecked(o[I], false); };
def(Input.prototype, field); def(Input.prototype, valid); def(Input.prototype, sel);
const TA = cls('HTMLTextAreaElement', 'textarea', HTMLElement, 'name placeholder disabled:b readOnly:b:readonly required:b autofocus:b rows:n:rows:2 cols:n:cols:20 wrap maxLength:n:maxlength:-1 autocomplete', { get type() { return 'textarea'; }, get value() { return H.value(this[I]); }, set value(v) { H.setValue(this[I], v == null ? '' : String(v)); }, get defaultValue() { return this.textContent; }, set defaultValue(v) { this.textContent = v; }, get textLength() { return this.value.length; } });
def(TA.prototype, field); def(TA.prototype, valid); def(TA.prototype, sel);
const Btn = cls('HTMLButtonElement', 'button', HTMLElement, 'name value disabled:b autofocus:b formAction:u:formaction formMethod:s:formmethod', { get type() { const t = (this.getAttribute('type') || '').toLowerCase(); return t === 'button' || t === 'reset' ? t : 'submit'; }, set type(v) { this.setAttribute('type', v); } });
def(Btn.prototype, field); def(Btn.prototype, valid);
const Sel = cls('HTMLSelectElement', 'select', HTMLElement, 'name disabled:b required:b multiple:b size:n autofocus:b autocomplete', {
  get type() { return this.multiple ? 'select-multiple' : 'select-one'; }, get options() { const l = live(() => wrapAll(H.byTag(this[I], 'option'))); return l; }, get length() { return this.options.length; }, item(i) { return this.options[i]; },
  get selectedIndex() { const o = [...this.options]; const i = o.findIndex(x => x.selected); return i; }, set selectedIndex(i) { const o = this.options[i]; H.setValue(this[I], o ? o.value : '\u0001none'); },
  get value() { const o = this.selectedOptions[0]; return o ? o.value : ''; }, set value(v) { H.setValue(this[I], String(v)); },
  get selectedOptions() { return [...this.options].filter(o => o.selected); }, add(o, b) { insert(this, o, typeof b === 'number' ? this.options[b] || null : b || null); }, remove(i) { if (i === undefined) remove(this); else { const o = this.options[i]; o && remove(o); } },
}); def(Sel.prototype, field); def(Sel.prototype, valid);
cls('HTMLOptionElement', 'option', HTMLElement, 'disabled:b defaultSelected:b:selected', {
  get value() { const v = this.getAttribute('value'); return v === null ? this.text : v; }, set value(v) { this.setAttribute('value', v); }, get text() { return this.textContent.trim().replace(/\s+/g, ' '); }, set text(v) { this.textContent = v; }, get label() { return this.getAttribute('label') || this.text; }, set label(v) { this.setAttribute('label', v); },
  get selected() { return H.selected(this[I]); }, set selected(v) { const s = this.closest('select'); if (!s) return void this.toggleAttribute('selected', !!v); if (s.multiple) this.toggleAttribute('selected', !!v); else H.setValue(s[I], v ? this.value : ''); }, get index() { const s = this.closest('select'); return s ? [...s.options].indexOf(this) : 0; }, get form() { const s = this.closest('select'); return s && s.form; },
});
G.Option = function (t, v, d, s) { const o = document.createElement('option'); if (t !== undefined) o.textContent = t; if (v !== undefined) o.value = v; if (d || s) o.setAttribute('selected', ''); return o; };
cls('HTMLOptGroupElement', 'optgroup', HTMLElement, 'label disabled:b'); cls('HTMLLabelElement', 'label', HTMLElement, 'htmlFor:s:for', { get control() { return this.htmlFor ? document.getElementById(this.htmlFor) : this.querySelector('input,select,textarea,button'); }, get form() { return formOf(this); } });
cls('HTMLFieldSetElement', 'fieldset', HTMLElement, 'name disabled:b', { get elements() { return live(() => [...this.querySelectorAll('input,select,textarea,button')]); }, ...{} }); cls('HTMLLegendElement', 'legend'); cls('HTMLDataListElement', 'datalist', HTMLElement, '', { get options() { return live(() => wrapAll(H.byTag(this[I], 'option'))); } }); cls('HTMLOutputElement', 'output', HTMLElement, 'name', { get value() { return this.textContent; }, set value(v) { this.textContent = v; } });
cls('HTMLProgressElement', 'progress', HTMLElement, '', { get value() { return parseFloat(this.getAttribute('value')) || 0; }, set value(v) { this.setAttribute('value', v); }, get max() { return parseFloat(this.getAttribute('max')) || 1; }, set max(v) { this.setAttribute('max', v); }, get position() { return this.hasAttribute('value') ? this.value / this.max : -1; } });
cls('HTMLMeterElement', 'meter', HTMLElement, '', { get value() { return parseFloat(this.getAttribute('value')) || 0; }, set value(v) { this.setAttribute('value', v); } });
cls('HTMLFormElement', 'form', HTMLElement, 'name target enctype acceptCharset:s:accept-charset noValidate:b:novalidate autocomplete', {
  get action() { const a = this.getAttribute('action'); return H.url(a || '', null) || H.docUrl(); }, set action(v) { this.setAttribute('action', v); }, get method() { return (this.getAttribute('method') || 'get').toLowerCase(); }, set method(v) { this.setAttribute('method', v); },
  get elements() { return live(() => { const id = this.id; return [...(id ? document : this).querySelectorAll('input,select,textarea,button,fieldset,output')].filter(e => formOf(e) === this); }); }, get length() { return this.elements.length; },
  submit() { H.submit(this[I], -1); }, requestSubmit(b) { submitForm(this, b || null); }, reset() { if (!fire(this, new Event('reset', { bubbles: true, cancelable: true }))) return; for (const e of this.elements) H.resetValue(e[I]); }, checkValidity() { return [...this.elements].every(e => !e.checkValidity || e.checkValidity()); }, reportValidity() { return this.checkValidity(); },
});
const submitForm = (f, by) => { if (!f.noValidate && !(by && by.hasAttribute('formnovalidate')) && !f.checkValidity()) return false; if (fire(f, new SubmitEvent('submit', { bubbles: true, cancelable: true, submitter: by }))) H.submit(f[I], by ? by[I] : -1); return true; };

// canvas
const ctxProps = { fillStyle: '#000000', strokeStyle: '#000000', globalAlpha: 1, lineWidth: 1, lineCap: 'butt', lineJoin: 'miter', miterLimit: 10, lineDashOffset: 0, font: '10px sans-serif', textAlign: 'start', textBaseline: 'alphabetic', shadowColor: 'rgba(0, 0, 0, 0)', shadowBlur: 0, shadowOffsetX: 0, shadowOffsetY: 0, globalCompositeOperation: 'source-over', imageSmoothingEnabled: true };
class CanvasGradient { constructor(k, g) { hide(this, P, { k, g, s: [] }); } addColorStop(o, c) { if (!(o >= 0 && o <= 1)) throw err('IndexSizeError'); this[P].s.push(`${o} ${c}`); } toSpec() { return `\u0001${this[P].k}${this[P].g.join(',')}${this[P].s.map(x => '|' + x).join('')}`; } }
class CanvasPattern { setTransform() {} }
class ImageData { constructor(a, b, c) { if (typeof a === 'number') { this.width = a; this.height = b; this.data = new Uint8ClampedArray(a * b * 4); } else { this.data = a; this.width = b; this.height = c || a.length / 4 / b; } this.colorSpace = 'srgb'; } }
class DOMMatrix { constructor(m) { [this.a, this.b, this.c, this.d, this.e, this.f] = m || [1, 0, 0, 1, 0, 0]; this.is2D = true; } multiply(o) { return new DOMMatrix(mul(this, o)); } translate(x, y = 0) { return this.multiply({ a: 1, b: 0, c: 0, d: 1, e: x, f: y }); } scale(x, y = x) { return this.multiply({ a: x, b: 0, c: 0, d: y, e: 0, f: 0 }); } rotate(d) { const r = d * Math.PI / 180, c = Math.cos(r), s = Math.sin(r); return this.multiply({ a: c, b: s, c: -s, d: c, e: 0, f: 0 }); } inverse() { const { a, b, c, d, e, f } = this, k = a * d - b * c; return new DOMMatrix([d / k, -b / k, -c / k, a / k, (c * f - d * e) / k, (b * e - a * f) / k]); } transformPoint(p) { return { x: this.a * p.x + this.c * p.y + this.e, y: this.b * p.x + this.d * p.y + this.f }; } get isIdentity() { return this.a === 1 && !this.b && !this.c && this.d === 1 && !this.e && !this.f; } toString() { return `matrix(${[this.a, this.b, this.c, this.d, this.e, this.f].join(', ')})`; } }
const mul = (m, o) => [m.a * o.a + m.c * o.b, m.b * o.a + m.d * o.b, m.a * o.c + m.c * o.d, m.b * o.c + m.d * o.d, m.a * o.e + m.c * o.f + m.e, m.b * o.e + m.d * o.f + m.f];
class Path2D { constructor(p) { this.ops = p instanceof Path2D ? p.ops.slice() : p ? [['path', [], String(p)]] : []; } addPath(p) { this.ops.push(...p.ops); } }
class CanvasRenderingContext2D {
  constructor(c) { hide(this, P, { c, id: c[I], s: { ...ctxProps }, st: [], m: [1, 0, 0, 1, 0, 0], ms: [], dash: [] }); }
  get canvas() { return this[P].c; }
  save() { const p = this[P]; p.st.push([{ ...p.s }, p.m, p.dash]); H.c2d(p.id, 'save', [], ''); }
  restore() { const p = this[P], s = p.st.pop(); if (s) { [p.s, p.m, p.dash] = s; H.c2d(p.id, 'restore', [], ''); } }
  t(a) { const p = this[P], [A, B, C, D, E, F] = p.m; p.m = mul({ a: A, b: B, c: C, d: D, e: E, f: F }, { a: a[0], b: a[1], c: a[2], d: a[3], e: a[4], f: a[5] }); H.c2d(p.id, 'transform', a, ''); }
  scale(x, y) { this.t([x, 0, 0, y, 0, 0]); } translate(x, y) { this.t([1, 0, 0, 1, x, y]); } rotate(r) { const c = Math.cos(r), s = Math.sin(r); this.t([c, s, -s, c, 0, 0]); } transform(a, b, c, d, e, f) { this.t([a, b, c, d, e, f]); }
  setTransform(a, b, c, d, e, f) { const m = a === undefined ? [1, 0, 0, 1, 0, 0] : typeof a === 'object' ? [a.a, a.b, a.c, a.d, a.e, a.f] : [a, b, c, d, e, f]; this[P].m = m; H.c2d(this[P].id, 'setTransform', m, ''); }
  resetTransform() { this.setTransform(); } getTransform() { return new DOMMatrix(this[P].m); }
  reset() { this[P].c.width = this[P].c.width; }
  fill(p, r) { this.pathOp('fill', p, r); } stroke(p) { this.pathOp('stroke', p); } clip(p, r) { this.pathOp('clip', p, r); }
  pathOp(n, p, r) { const id = this[P].id; if (p instanceof Path2D) { H.c2d(id, 'beginPath', [], ''); for (const [a, b, s] of p.ops) H.c2d(id, a, b, s || ''); } else r = p; H.c2d(id, n, [], r || ''); }
  isPointInPath(a, b, c, d) { if (a instanceof Path2D) { this.pathOp('nop', a); [a, b, c] = [b, c, d]; } return H.c2dHit(this[P].id, a, b, c === 'evenodd'); }
  setLineDash(a) { this[P].dash = [...a]; H.c2d(this[P].id, 'setLineDash', [...a], ''); } getLineDash() { return this[P].dash.slice(); }
  roundRect(x, y, w, h, r = 0) { roundRect(this, x, y, w, h, r); }
  fillText(t, x, y, m) { H.c2d(this[P].id, 'fillText', m === undefined ? [x, y] : [x, y, m], String(t)); } strokeText(t, x, y, m) { H.c2d(this[P].id, 'strokeText', m === undefined ? [x, y] : [x, y, m], String(t)); }
  measureText(t) { const [w, a, d] = H.c2dMeasure(this[P].id, String(t)); return { width: w, actualBoundingBoxLeft: 0, actualBoundingBoxRight: w, actualBoundingBoxAscent: a * 0.8, actualBoundingBoxDescent: d * 0.5, fontBoundingBoxAscent: a, fontBoundingBoxDescent: d }; }
  drawImage(im, ...a) { const w = im.videoWidth || im.naturalWidth || im.width, h = im.videoHeight || im.naturalHeight || im.height; const r = a.length <= 2 ? [0, 0, w, h, a[0], a[1], w, h] : a.length <= 4 ? [0, 0, w, h, ...a] : a; const src = im instanceof ImageBitmap ? im[P][I] : im[I]; if (src !== undefined) H.c2dImage(this[P].id, src, r); }
  createLinearGradient(...g) { return new CanvasGradient('L', g); } createRadialGradient(x0, y0, r0, x1, y1, r1) { return new CanvasGradient('R', [x0, y0, r0, x1, y1, r1]); } createConicGradient(a, x, y) { return new CanvasGradient('C', [a, x, y]); } createPattern() { return new CanvasPattern(); }
  createImageData(w, h) { return typeof w === 'object' ? new ImageData(w.width, w.height) : new ImageData(w, h); }
  getImageData(x, y, w, h) { return new ImageData(new Uint8ClampedArray(H.c2dGet(this[P].id, x, y, w, h)), w, h); }
  putImageData(d, x, y) { H.c2dPut(this[P].id, d.data, d.width, x, y); }
  getContextAttributes() { return { alpha: true }; }
}
const pathMethods = ['beginPath', 'closePath', 'moveTo', 'lineTo', 'bezierCurveTo', 'quadraticCurveTo', 'arc', 'arcTo', 'ellipse', 'rect'];
const num = a => a.map(x => x === true ? 1 : +x || 0);
for (const m of [...pathMethods, 'fillRect', 'strokeRect', 'clearRect']) hide(CanvasRenderingContext2D.prototype, m, function (...a) { H.c2d(this[P].id, m, num(a), ''); });
for (const m of pathMethods.slice(1)) hide(Path2D.prototype, m, function (...a) { this.ops.push([m, num(a)]); });
const roundRect = (o, x, y, w, h, r) => { r = Array.isArray(r) ? r : [r]; r = r.map(v => typeof v === 'object' ? v.x : v); const q = r.length === 1 ? [r[0], r[0], r[0], r[0]] : r.length === 2 ? [r[0], r[1], r[0], r[1]] : r.length === 3 ? [r[0], r[1], r[2], r[1]] : r; const a = [x, y, w, h, ...q]; if (o.ops) o.ops.push(['roundRect', a]); else H.c2d(o[P].id, 'roundRect', a, ''); };
hide(Path2D.prototype, 'roundRect', function (x, y, w, h, r = 0) { roundRect(this, x, y, w, h, r); });
for (const k in ctxProps) Object.defineProperty(CanvasRenderingContext2D.prototype, k, { enumerable: true, configurable: true, get() { return this[P].s[k]; }, set(v) { const d = ctxProps[k]; if (typeof d === 'number') { v = +v; if (!isFinite(v)) return; H.c2d(this[P].id, k, [v], ''); } else if (typeof d === 'boolean') { v = !!v; H.c2d(this[P].id, k, [v ? 1 : 0], ''); } else H.c2d(this[P].id, k, [], v instanceof CanvasGradient ? v.toSpec() : String(v)); this[P].s[k] = v; } });
class ImageBitmap { get width() { return this[P].width; } get height() { return this[P].height; } close() {} }
G.createImageBitmap = async s => { let c = s; if (s instanceof Blob) { const i = new Image(); i.src = URL.createObjectURL(s); await i.decode(); c = i; } if (s instanceof ImageData) { c = document.createElement('canvas'); c.width = s.width; c.height = s.height; c.getContext('2d').putImageData(s, 0, 0); } const b = Object.create(ImageBitmap.prototype); hide(b, P, c); return b; };
const Canvas = cls('HTMLCanvasElement', 'canvas', HTMLElement, '', {
  get width() { const v = parseInt(this.getAttribute('width')); return v >= 0 ? v : 300; }, set width(v) { this.setAttribute('width', v >>> 0); this.rs(); }, get height() { const v = parseInt(this.getAttribute('height')); return v >= 0 ? v : 150; }, set height(v) { this.setAttribute('height', v >>> 0); this.rs(); },
  rs() { const c = this[P] && this[P].ctx; if (c) { H.c2dNew(this[I], this.width, this.height); Object.assign(c[P], { s: { ...ctxProps }, st: [], m: [1, 0, 0, 1, 0, 0], dash: [] }); } },
  getContext(t) { if (t !== '2d') return null; const p = this[P] || hide(this, P, {})[P]; if (!p.ctx) { H.c2dNew(this[I], this.width, this.height); p.ctx = new CanvasRenderingContext2D(this); } return p.ctx; },
  toDataURL() { this.getContext('2d'); return 'data:image/png;base64,' + H.b64(H.c2dPng(this[I])); }, toBlob(f, t) { this.getContext('2d'); const b = new Blob([H.c2dPng(this[I])], { type: 'image/png' }); setTimeout(() => f(b), 0); },
});
G.OffscreenCanvas = function (w, h) { const c = document.createElement('canvas'); c.width = w; c.height = h; c.convertToBlob = () => new Promise(r => c.toBlob(r)); c.transferToImageBitmap = () => { const b = Object.create(ImageBitmap.prototype); hide(b, P, c); return b; }; return c; };
Object.assign(G, { CanvasRenderingContext2D, CanvasGradient, CanvasPattern, Path2D, ImageData, ImageBitmap, DOMMatrix, DOMMatrixReadOnly: DOMMatrix, DOMRect, DOMRectReadOnly });

// svg
class SVGElement extends Element { get style() { return styleOf(this); } set style(v) { styleOf(this).cssText = v; } get dataset() { return datasetOf(this); } get className() { const el = this; return { get baseVal() { return el.getAttribute('class') || ''; }, set baseVal(v) { el.setAttribute('class', v); }, toString() { return this.baseVal; } }; } get ownerSVGElement() { return this.parentElement && this.parentElement.closest('svg'); } get tabIndex() { return -1; } focus() { focus(this); } blur() {} getBBox() { return this.getBoundingClientRect(); } getTotalLength() { return 0; } getScreenCTM() { return new DOMMatrix(); } }
handlers(SVGElement.prototype, HANDLERS);
class SVGGraphicsElement extends SVGElement {} class SVGSVGElement extends SVGGraphicsElement { createSVGPoint() { return { x: 0, y: 0, matrixTransform() { return this; } }; } createSVGRect() { return new DOMRect(); } } class SVGPathElement extends SVGGraphicsElement {}
svgClasses.svg = SVGSVGElement; svgClasses.path = SVGPathElement; for (const t of ['g', 'rect', 'circle', 'ellipse', 'line', 'polyline', 'polygon', 'text', 'use', 'image']) svgClasses[t] = SVGGraphicsElement;

// ---------- style sheets ----------
const splitRules = t => { const out = []; let d = 0, s = 0, q = ''; for (let i = 0; i < t.length; i++) { const c = t[i]; if (q) { if (c === '\\') i++; else if (c === q) q = ''; continue; } if (c === '/' && t[i + 1] === '*') { const e = t.indexOf('*/', i + 2); i = e < 0 ? t.length : e + 1; continue; } if (c === '"' || c === "'") q = c; else if (c === '{') d++; else if (c === '}') { if (--d === 0) { out.push(t.slice(s, i + 1).trim()); s = i + 1; } } else if (c === ';' && d === 0) { const r = t.slice(s, i + 1).trim(); if (r.length > 1) out.push(r); s = i + 1; } } return out; };
class CSSRule { get type() { return 0; } get parentStyleSheet() { return this[P].sheet; } get parentRule() { return null; } }
class CSSStyleRule extends CSSRule { get type() { return 1; } get selectorText() { const t = this[P].text; return t.slice(0, t.indexOf('{')).trim(); } set selectorText(v) { const p = this[P]; p.text = v + ' ' + p.text.slice(p.text.indexOf('{')); p.sheet.flush(); } get cssText() { return this[P].text; } get style() { const p = this[P]; return p.st || (p.st = styleProxy(() => splitDecls(p.text.slice(p.text.indexOf('{') + 1, p.text.lastIndexOf('}'))), l => { p.text = `${this.selectorText} { ${l.map(([n, v, i]) => `${n}: ${v}${i ? ' !important' : ''};`).join(' ')} }`; p.sheet.flush(); })); } }
class CSSGroupingRule extends CSSRule { get cssText() { return this[P].text; } get cssRules() { const t = this[P].text; return splitRules(t.slice(t.indexOf('{') + 1, t.lastIndexOf('}'))).map(x => mkRule(x, this[P].sheet)); } insertRule(r, i = 0) { const p = this[P], l = this.cssRules.map(x => x.cssText); l.splice(i, 0, r); p.text = `${p.text.slice(0, p.text.indexOf('{'))}{ ${l.join('\n')} }`; p.sheet.flush(); return i; } deleteRule(i) { const p = this[P], l = this.cssRules.map(x => x.cssText); l.splice(i, 1); p.text = `${p.text.slice(0, p.text.indexOf('{'))}{ ${l.join('\n')} }`; p.sheet.flush(); } }
class CSSMediaRule extends CSSGroupingRule { get type() { return 4; } get conditionText() { const t = this[P].text; return t.slice(6, t.indexOf('{')).trim(); } get media() { return { mediaText: this.conditionText }; } }
class CSSSupportsRule extends CSSGroupingRule { get type() { return 12; } } class CSSKeyframesRule extends CSSGroupingRule { get type() { return 7; } get name() { return this[P].text.replace(/^@\S+\s+/, '').split(/[\s{]/)[0]; } } class CSSFontFaceRule extends CSSRule { get type() { return 5; } get cssText() { return this[P].text; } } class CSSImportRule extends CSSFontFaceRule { get type() { return 3; } }
const mkRule = (text, sheet) => { const C = text[0] !== '@' ? CSSStyleRule : /^@media/i.test(text) ? CSSMediaRule : /^@(-webkit-)?keyframes/i.test(text) ? CSSKeyframesRule : /^@font-face/i.test(text) ? CSSFontFaceRule : /^@import/i.test(text) ? CSSImportRule : CSSSupportsRule; const r = Object.create(C.prototype); hide(r, P, { text, sheet }); return r; };
class CSSStyleSheet {
  constructor(o) { hide(this, P, { rules: [], owner: null }); }
  get type() { return 'text/css'; } get ownerNode() { return this[P].owner; } get href() { const o = this[P].owner; return o && o.localName === 'link' ? o.href : null; } get title() { return null; } get media() { return { mediaText: '', length: 0 }; } get disabled() { return false; } set disabled(_) {}
  get cssRules() { const r = this.load(); r.item = i => r[i] || null; return r; } get rules() { return this.cssRules; }
  load() { const p = this[P]; if (p.owner && p.src !== H.sheetText(p.owner[I])) { p.src = H.sheetText(p.owner[I]); if (p.src === null) throw err('SecurityError', 'Cannot access rules'); p.rules = splitRules(p.src).map(t => mkRule(t, this)); } return p.rules; }
  insertRule(t, i = 0) { const r = this.load(); if (i > r.length) throw err('IndexSizeError'); t = String(t).trim(); if (!t.includes('{') && t[0] !== '@') throw err('SyntaxError'); r.splice(i, 0, mkRule(t, this)); this.flush(); return i; }
  deleteRule(i) { const r = this.load(); if (i >= r.length) throw err('IndexSizeError'); r.splice(i, 1); this.flush(); } addRule(s, d, i) { return this.insertRule(`${s} { ${d} }`, i === undefined ? this.cssRules.length : i); } removeRule(i = 0) { this.deleteRule(i); }
  replaceSync(t) { this[P].rules = splitRules(String(t)).map(x => mkRule(x, this)); this.flush(); } replace(t) { this.replaceSync(t); return Promise.resolve(this); }
  flush() { const p = this[P]; if (p.t) return; p.t = true; const go = () => { p.t = false; const s = p.rules.map(r => r.cssText).join('\n'); if (p.owner) { p.src = s; H.setSheet(p.owner[I], s); } else if (adopted.includes(this)) pushAdopted(); }; flushes.add(go); }
}
const flushes = new Set(); // delayed so a run of insertRule calls costs one update
G.__flushSheets = () => { if (flushes.size) { const f = [...flushes]; flushes.clear(); f.forEach(g => g()); } };
H.onFlush(G.__flushSheets); delete G.__flushSheets;
let adopted = []; const pushAdopted = () => H.adopt(adopted.map(s => s[P].rules.map(r => r.cssText).join('\n')));
const sheetOf = el => { const p = el[P] || hide(el, P, {})[P]; if (!p.sheet) { p.sheet = new CSSStyleSheet(); p.sheet[P].owner = el; } return p.sheet; };
Object.assign(G, { CSSStyleDeclaration, CSSRule, CSSStyleRule, CSSGroupingRule, CSSMediaRule, CSSSupportsRule, CSSKeyframesRule, CSSFontFaceRule, CSSImportRule, CSSStyleSheet, StyleSheet: CSSStyleSheet, DOMTokenList, Attr });
G.CSS = { supports: (p, v) => v === undefined ? H.cssSupports(String(p)) : H.cssOk(String(p), String(v)), escape: s => String(s).replace(/[\0-\x1f\x7f]|^-?\d|^-$|[^\x80-\uFFFF\w-]/g, (c, i) => c === '\0' ? '\uFFFD' : /[\0-\x1f\x7f\d]/.test(c) ? (c[0] === '-' ? '-\\' + c.charCodeAt(1).toString(16) + ' ' : '\\' + c.charCodeAt(0).toString(16) + ' ') : '\\' + c) };

// ---------- document ----------
const evTypes = {}; for (const [C, n] of [['Event', 'event events htmlevents svgevents'], ['CustomEvent', 'customevent'], ['UIEvent', 'uievent uievents'], ['MouseEvent', 'mouseevent mouseevents'], ['KeyboardEvent', 'keyboardevent'], ['FocusEvent', 'focusevent'], ['CompositionEvent', 'compositionevent'], ['TextEvent', 'textevent'], ['MessageEvent', 'messageevent'], ['HashChangeEvent', 'hashchangeevent'], ['StorageEvent', 'storageevent'], ['DragEvent', 'dragevent'], ['BeforeUnloadEvent', 'beforeunloadevent'], ['DeviceMotionEvent', 'devicemotionevent'], ['DeviceOrientationEvent', 'deviceorientationevent']]) for (const k of n.split(' ')) evTypes[k] = C;
for (const [n, B] of [['CompositionEvent', UIEvent], ['TextEvent', UIEvent], ['DragEvent', MouseEvent], ['BeforeUnloadEvent', Event], ['DeviceMotionEvent', Event], ['DeviceOrientationEvent', Event]]) if (!G[n]) hide(G, n, { [n]: class extends B {} }[n]);
const nsId = n => n === SVGNS ? 1 : n === MATHNS ? 2 : n === HTMLNS || n == null ? 0 : 3;
class Document extends Node {
  get documentElement() { return this === document ? wrap(H.root()) : this.firstElementChild; } get head() { const r = this.documentElement; return r && [...r.children].find(c => c.localName === 'head') || null; }
  get body() { if (this === document) return wrap(H.body()); const r = this.documentElement; return r && [...r.children].find(c => /^(body|frameset)$/.test(c.localName)) || null; } set body(b) { const o = this.body; if (o) o.replaceWith(b); else this.documentElement.appendChild(b); }
  get doctype() { return [...this.childNodes].find(n => n.nodeType === 10) || null; }
  get title() { if (this === document) return H.title(); const t = this.querySelector('title'); return t ? t.textContent.trim().replace(/[\t\n\f\r ]+/g, ' ') : ''; } set title(v) { let t = this.querySelector('title'); if (!t) { t = this.createElement('title'); (this.head || this.documentElement).appendChild(t); } t.textContent = v; H.titleChanged(); }
  get URL() { return this === document ? H.docUrl() : this[P].url; } get documentURI() { return this.URL; } get domain() { return location.hostname; } set domain(_) {} get referrer() { return H.referrer(); }
  get location() { return this === document ? location : null; } set location(v) { location.href = v; } get defaultView() { return this === document ? G : null; }
  get compatMode() { return (this === document ? H.quirks() : this[P].quirks) ? 'BackCompat' : 'CSS1Compat'; } get characterSet() { return this === document ? H.docKind(1) : 'UTF-8'; } get charset() { return this === document ? H.docKind(1) : 'UTF-8'; } get inputEncoding() { return this === document ? H.docKind(1) : 'UTF-8'; } get contentType() { return this === document ? H.docKind(0) : this[P].ct; }
  get readyState() { return this === document ? ready : 'complete'; } get hidden() { return H.hidden(); } get visibilityState() { return H.hidden() ? 'hidden' : 'visible'; } get cookie() { return this === document ? H.cookie() : ''; } set cookie(v) { H.setCookie(String(v)); }
  get activeElement() { return focused && focused.isConnected ? focused : this.body; } hasFocus() { return !H.hidden(); } get currentScript() { return curScript; } get lastModified() { return new Date().toLocaleString(); } get designMode() { return 'off'; } set designMode(_) {} get dir() { return this.documentElement.dir; }
  get forms() { return live(() => wrapAll(H.byTag(0, 'form'))); } get images() { return live(() => wrapAll(H.byTag(0, 'img'))); } get scripts() { return live(() => wrapAll(H.byTag(0, 'script'))); } get links() { return live(() => [...this.querySelectorAll('a[href],area[href]')]); } get anchors() { return live(() => [...this.querySelectorAll('a[name]')]); } get embeds() { return live(() => wrapAll(H.byTag(0, 'embed'))); } get all() { return live(() => wrapAll(H.byTag(0, '*'))); }
  get scrollingElement() { return this.documentElement; } get pictureInPictureEnabled() { return false; }
  get styleSheets() { const a = [...this.querySelectorAll('style,link[rel~=stylesheet]')].map(sheetOf); a.item = i => a[i] || null; return a; } get adoptedStyleSheets() { return adopted; } set adoptedStyleSheets(v) { adopted = [...v]; const push = adopted.push; hide(adopted, 'push', (...x) => { const n = push.apply(adopted, x); pushAdopted(); return n; }); pushAdopted(); }
  get fonts() { return fontSet; } get implementation() { const p = this[P] || hide(this, P, {})[P]; if (!p.im) { p.im = Object.create(DOMImplementation.prototype); hide(p.im, P, this); } return p.im; }
  getElementById(id) { id = String(id); return this === document ? wrap(H.byId(id)) : id && this.querySelector('#' + CSS.escape(id)) || null; } getElementsByName(n) { return new NodeList([...this.querySelectorAll(`[name="${CSS.escape(n)}"]`)]); }
  createElement(n, o) { n = String(n); if (!okName(n)) throw err('InvalidCharacterError', `'${n}' is not a valid name`); if (this[XML]) { const e = wrap(H.create(n, this.contentType === 'application/xhtml+xml' ? 0 : 3)); if (this.contentType !== 'application/xhtml+xml') (e[P] || hide(e, P, {})[P]).q = { ns: null, prefix: null, local: n, q: n }; return owned(e, this); } n = low(n); if (this !== document) return owned(wrap(H.create(n, 0)), this); const d = registry.size && registry.get(n); if (d && !d.ext) { try { return new d.C(); } catch (e) { report(e); } } loosen(1); return wrap(H.create(n, 0)); }
  createElementNS(ns, n) { const q = qname(ns, n), id = q.ns === null ? 3 : nsId(q.ns); if (id === 0 && q.prefix === null && q.local === low(q.local) && !this[XML] && this === document) return this.createElement(q.local); const e = wrap(H.create(q.local, id)); if (q.prefix !== null || id === 3) (e[P] || hide(e, P, {})[P]).q = q; return owned(e, this); }
  createTextNode(d) { loosen(1); return owned(wrap(H.createText(String(d), 3)), this); } createComment(d) { return owned(wrap(H.createText(String(d), 8)), this); } createDocumentFragment() { return owned(wrap(H.createText('', 11)), this); }
  createAttribute(n) { n = String(n); if (!okAttr(n)) throw err('InvalidCharacterError'); const a = Object.create(Attr.prototype); hide(a, P, { el: null, n: this[XML] ? n : low(n), v: '' }); return a; } createAttributeNS(ns, n) { const q = qname(ns, n, true), a = Object.create(Attr.prototype); hide(a, P, { el: null, n: q.q, v: '', q }); return a; }
  createCDATASection(d) { if (!this[XML]) throw err('NotSupportedError'); if (String(d).includes(']]>')) throw err('InvalidCharacterError'); return this.createTextNode(d); } createProcessingInstruction(t, d) { t = String(t); d = String(d); if (!/^[A-Za-z_:\x80-\uffff][-.\w:\x80-\uffff]*$/.test(t) || d.includes('?>')) throw err('InvalidCharacterError'); return owned(wrap(H.createText(t + '\0' + d, 7)), this); }
  createEvent(t) { const C = G[evTypes[low(String(t))]]; if (!C) throw err('NotSupportedError'); const e = new C(''); e[P].init = false; return e; } createRange() { return mkRange(this, 0, this, 0); } createNodeIterator(r, w = 0xFFFFFFFF, f = null) { return new NodeIterator(I, r, w, f); } createTreeWalker(r, w = 0xFFFFFFFF, f = null) { return new TreeWalker(I, r, w, f); }
  importNode(n, d) { if (alien(n) && n.nodeType !== 9) return bring(n.cloneNode(!!d), this); if (!(n instanceof Node)) throw new TypeError('not a Node'); if (n.nodeType === 9) throw err('NotSupportedError'); return owned(n.cloneNode(!!d), this); } adoptNode(n) { if (alien(n) && n.nodeType !== 9) return settle(n, this); if (!(n instanceof Node)) throw new TypeError('not a Node'); if (n.nodeType === 9) throw err('NotSupportedError'); remove(n); if (this === document) { if (n[P]) n[P].od = undefined; } else owned(n, this); return n; }
  write(...s) { H.write(s.join('')); } writeln(...s) { H.write(s.join('') + '\n'); } open() { if (this === document) H.docOpen(); return this; } close() { if (this === document) H.docClose(); }
  execCommand(c) { if (c === 'copy') { const s = String(getSelection()) || (focused && focused.value ? focused.value.slice(focused.selectionStart, focused.selectionEnd) : ''); if (s) { H.clip(s); return true; } } return false; } queryCommandSupported(c) { return c === 'copy'; }
  elementFromPoint(x, y) { return wrap(H.hit(x, y)); } elementsFromPoint(x, y) { const r = []; for (let e = this.elementFromPoint(x, y); e; e = e.parentElement) r.push(e); return r; } getSelection() { return getSelection(); } exitFullscreen() { return Promise.resolve(); } getAnimations() { return []; } startViewTransition(f) { const p = Promise.resolve().then(f); return { finished: p, ready: p, updateCallbackDone: p, skipTransition() {} }; }
}
def(Document.prototype, ParentNode); handlers(Document.prototype, [...HANDLERS, 'readystatechange', 'visibilitychange', 'selectionchange', 'DOMContentLoaded']);
class HTMLDocument extends Document {}
class XMLDocument extends Document {}
const docFrom = ([id, quirks], ct, url) => { const d = wrap(id); Object.setPrototypeOf(d, ct === 'text/html' ? Document.prototype : XMLDocument.prototype); hide(d, P, { ct, quirks: !!quirks, url: url || H.docUrl() }); if (ct !== 'text/html') hide(d, XML, true); return d; };
class DOMImplementation {
  hasFeature() { return true; }
  createHTMLDocument(t) { const d = docFrom(H.parseDoc('<!DOCTYPE html><html><head></head><body></body></html>', 'text/html'), 'text/html', 'about:blank'); if (t !== undefined) { const e = d.createElement('title'); e.appendChild(d.createTextNode(String(t))); d.head.appendChild(e); } return d; }
  createDocumentType(n, p, s) { n = String(n); if (/[\0\t\n\f\r >]/.test(n)) throw err('InvalidCharacterError'); return owned(wrap(H.createText([n, String(p), String(s)].join('\0'), 10)), this[P]); }
  createDocument(ns, q, dt = null) { if (arguments.length < 2) throw new TypeError('2 arguments required'); if (dt !== null && !(dt instanceof DocumentType)) throw new TypeError('not a DocumentType'); const u = ns == null || ns === '' ? null : String(ns); const d = docFrom(H.parseDoc('', 'empty'), u === HTMLNS ? 'application/xhtml+xml' : u === SVGNS ? 'image/svg+xml' : 'application/xml', 'about:blank'); q = q === null ? '' : String(q); const e = q ? d.createElementNS(ns, q) : null; if (dt) d.appendChild(dt); if (e) d.appendChild(e); return d; }
}
G.DOMParser = class DOMParser { parseFromString(s, t) { t = String(t); if (!/^(text\/html|text\/xml|application\/xml|application\/xhtml\+xml|image\/svg\+xml)$/.test(t)) throw new TypeError(`'${t}' is not a supported type`); return docFrom(H.parseDoc(String(s), t), t); } }; G.XMLSerializer = class XMLSerializer { serializeToString(n) { return n.outerHTML || H.html(n[I], true); } };
const fontSet = new EventTarget(); Object.assign(fontSet, { ready: Promise.resolve(fontSet), status: 'loaded', check: () => true, load: () => Promise.resolve([]), add() {}, delete() {}, clear() {}, forEach() {}, size: 0 }); G.FontFace = class FontFace { constructor(f, s) { this.family = f; this.status = 'loaded'; this.loaded = Promise.resolve(this); } load() { return Promise.resolve(this); } };

const NodeFilter = { FILTER_ACCEPT: 1, FILTER_REJECT: 2, FILTER_SKIP: 3, SHOW_ALL: 0xFFFFFFFF, SHOW_ELEMENT: 1, SHOW_ATTRIBUTE: 2, SHOW_TEXT: 4, SHOW_CDATA_SECTION: 8, SHOW_ENTITY_REFERENCE: 16, SHOW_ENTITY: 32, SHOW_PROCESSING_INSTRUCTION: 64, SHOW_COMMENT: 128, SHOW_DOCUMENT: 256, SHOW_DOCUMENT_TYPE: 512, SHOW_DOCUMENT_FRAGMENT: 1024, SHOW_NOTATION: 2048 };
class Walker {
  constructor(k, r, w, f) { if (k !== I) throw new TypeError('Illegal constructor'); if (!(r instanceof Node) && !alien(r)) throw new TypeError('root is not a Node'); if (f !== null && f !== undefined && typeof f !== 'function' && typeof f !== 'object') throw new TypeError('filter is not an object'); hide(this, P, { root: r, what: w >>> 0, f: f == null ? null : f, busy: false }); }
  get root() { return this[P].root; } get whatToShow() { return this[P].what; } get filter() { return this[P].f; }
}
const accept = (w, n) => { const p = w[P]; if (p.busy) throw err('InvalidStateError', 'The filter is already running'); if (!(p.what >>> n.nodeType - 1 & 1)) return 3; if (!p.f) return 1; p.busy = true; try { return Number(typeof p.f === 'function' ? p.f(n) : p.f.acceptNode(n)) & 0xffff; } finally { p.busy = false; } };
class TreeWalker extends Walker {
  constructor(k, r, w, f) { super(k, r, w, f); this[P].cur = r; }
  get currentNode() { return this[P].cur; } set currentNode(n) { if (!(n instanceof Node)) throw new TypeError('not a Node'); this[P].cur = n; }
  parentNode() { let n = this[P].cur; while (n && n !== this.root) { n = n.parentNode; if (n && accept(this, n) === 1) return this[P].cur = n; } return null; }
  firstChild() { return walkKids(this, 'firstChild', 'nextSibling'); } lastChild() { return walkKids(this, 'lastChild', 'previousSibling'); }
  nextSibling() { return walkSibs(this, 'firstChild', 'nextSibling'); } previousSibling() { return walkSibs(this, 'lastChild', 'previousSibling'); }
  previousNode() { let n = this[P].cur; while (n !== this.root) { let s = n.previousSibling; while (s) { n = s; let r = accept(this, n); while (r !== 2 && n.lastChild) { n = n.lastChild; r = accept(this, n); } if (r === 1) return this[P].cur = n; s = n.previousSibling; } if (n === this.root || !n.parentNode) return null; n = n.parentNode; if (accept(this, n) === 1) return this[P].cur = n; } return null; }
  nextNode() { let n = this[P].cur, r = 1; for (;;) { while (r !== 2 && n.firstChild) { n = n.firstChild; r = accept(this, n); if (r === 1) return this[P].cur = n; } let s = null, t = n; while (t) { if (t === this.root) return null; s = t.nextSibling; if (s) { n = s; break; } t = t.parentNode; } if (!s) return null; r = accept(this, n); if (r === 1) return this[P].cur = n; } }
}
const walkKids = (w, a, b) => { let n = w[P].cur[a]; while (n) { const r = accept(w, n); if (r === 1) return w[P].cur = n; if (r === 3 && n[a]) { n = n[a]; continue; } while (n) { const s = n[b]; if (s) { n = s; break; } const p = n.parentNode; if (!p || p === w.root || p === w[P].cur) return null; n = p; } } return null; };
const walkSibs = (w, a, b) => { let n = w[P].cur; if (n === w.root) return null; for (;;) { let s = n[b]; while (s) { n = s; const r = accept(w, n); if (r === 1) return w[P].cur = n; s = n[a]; if (r === 2 || !s) s = n[b]; } n = n.parentNode; if (!n || n === w.root || accept(w, n) === 1) return null; } };
const after = (n, root) => { if (n.firstChild) return n.firstChild; for (; n && n !== root; n = n.parentNode) if (n.nextSibling) return n.nextSibling; return null; };
const past = (n, root) => { for (; n && n !== root; n = n.parentNode) if (n.nextSibling) return n.nextSibling; return null; };
const before = (n, root) => { if (n === root) return null; let s = n.previousSibling; if (!s) return n.parentNode; while (s.lastChild) s = s.lastChild; return s; };
class NodeIterator extends Walker {
  constructor(k, r, w, f) { super(k, r, w, f); this[P].at = r; this[P].pre = true; this[P].cand = null; iters.add(new WeakRef(this)); }
  get referenceNode() { return this[P].at; } get pointerBeforeReferenceNode() { return this[P].pre; }
  nextNode() { return step(this, true); } previousNode() { return step(this, false); } detach() {}
}
const step = (it, fwd) => { const p = it[P], c = { root: p.root, at: p.at, pre: p.pre }; p.cand = c; try { for (;;) { if (fwd) { if (c.pre) c.pre = false; else { const n = after(c.at, c.root); if (!n) return null; c.at = n; } } else if (!c.pre) c.pre = true; else { const n = before(c.at, c.root); if (!n) return null; c.at = n; } const n = c.at; if (accept(it, n) === 1) { p.at = c.at; p.pre = c.pre; return n; } } } finally { p.cand = null; } };

// Boundary points follow the tree: every change goes through one of these before or after it happens.
const each = (set, f) => { for (const r of set) { const x = r.deref(); if (x) f(x[P]); else set.delete(r); } };
Object.assign(track, {
  inserted(parent, at, n) { each(lively, r => { if (r.sc === parent && r.so > at) r.so += n; if (r.ec === parent && r.eo > at) r.eo += n; }); },
  removing(node, parent) {
    const at = idx(node);
    each(lively, r => { if (node.contains(r.sc)) { r.sc = parent; r.so = at; } else if (r.sc === parent && r.so > at) r.so--; if (node.contains(r.ec)) { r.ec = parent; r.eo = at; } else if (r.ec === parent && r.eo > at) r.eo--; });
    const shift = p => {
      if (!node.contains(p.at) || node.contains(p.root)) return;
      if (p.pre) { const n = past(node, p.root); if (n) { p.at = n; return; } p.pre = false; }
      let s = node.previousSibling; if (!s) p.at = parent; else { while (s.lastChild) s = s.lastChild; p.at = s; }
    };
    each(iters, p => { shift(p); if (p.cand) shift(p.cand); });
  },
  replaced(node, o, n, len) { each(lively, r => { if (r.sc === node) r.so = r.so > o + n ? r.so + len - n : r.so > o ? o : r.so; if (r.ec === node) r.eo = r.eo > o + n ? r.eo + len - n : r.eo > o ? o : r.eo; }); },
  split(node, o, t, parent) { const at = idx(node); each(lively, r => { if (r.sc === node && r.so > o) { r.sc = t; r.so -= o; } if (r.ec === node && r.eo > o) { r.ec = t; r.eo -= o; } if (r.sc === parent && r.so === at + 1) r.so++; if (r.ec === parent && r.eo === at + 1) r.eo++; }); },
});
const isData = n => { const t = n.nodeType; return t === 3 || t === 4 || t === 7 || t === 8; };
const lenOf = n => n.nodeType === 10 ? 0 : isData(n) ? n.data.length : H.kids(n[I]).length;
const idx = n => H.kids(H.parent(n[I])).indexOf(n[I]);
const rootOf = n => { while (n.parentNode) n = n.parentNode; return n; };
const kidOf = (a, n) => { while (n.parentNode !== a) n = n.parentNode; return n; };
// Order of two boundary points of one tree: -1, 0 or 1.
const order = (a, i, b, j) => { if (a === b) return Math.sign(i - j); if (a.contains(b)) return idx(kidOf(a, b)) < i ? 1 : -1; if (b.contains(a)) return idx(kidOf(b, a)) < j ? -1 : 1; return a.compareDocumentPosition(b) & 4 ? -1 : 1; };
const point = (n, o) => { if (!(n instanceof Node)) throw new TypeError('not a Node'); if (n.nodeType === 10) throw err('InvalidNodeTypeError'); o >>>= 0; if (o > lenOf(n)) throw err('IndexSizeError', 'The offset is larger than the length of the node'); return o; };
const parentFor = n => { if (!(n instanceof Node)) throw new TypeError('not a Node'); const p = n.parentNode; if (!p) throw err('InvalidNodeTypeError', 'The node has no parent'); return p; };
class AbstractRange {
  constructor(k) { if (k !== I) throw new TypeError('Illegal constructor'); }
  get startContainer() { return this[P].sc; } get startOffset() { return this[P].so; } get endContainer() { return this[P].ec; } get endOffset() { return this[P].eo; }
  get collapsed() { const r = this[P]; return r.sc === r.ec && r.so === r.eo; }
}
class StaticRange extends AbstractRange { constructor(o) { super(I); const { startContainer: sc, startOffset: so, endContainer: ec, endOffset: eo } = o; if (!(sc instanceof Node) || !(ec instanceof Node)) throw new TypeError('not a Node'); if (sc.nodeType === 10 || ec.nodeType === 10 || sc.nodeType === 2 || ec.nodeType === 2) throw err('InvalidNodeTypeError'); hide(this, P, { sc, so: so >>> 0, ec, eo: eo >>> 0 }); } }
const mkRange = (sc, so, ec, eo) => { const r = Object.create(Range.prototype); hide(r, P, { sc, so, ec, eo }); lively.add(new WeakRef(r)); return r; };
class Range extends AbstractRange {
  constructor() { super(I); return mkRange(document, 0, document, 0); }
  get commonAncestorContainer() { let a = this[P].sc; while (!a.contains(this[P].ec)) a = a.parentNode; return a; }
  setStart(n, o) { o = point(n, o); const r = this[P]; if (rootOf(n) !== rootOf(r.sc) || order(n, o, r.ec, r.eo) > 0) { r.ec = n; r.eo = o; } r.sc = n; r.so = o; }
  setEnd(n, o) { o = point(n, o); const r = this[P]; if (rootOf(n) !== rootOf(r.sc) || order(n, o, r.sc, r.so) < 0) { r.sc = n; r.so = o; } r.ec = n; r.eo = o; }
  setStartBefore(n) { this.setStart(parentFor(n), idx(n)); } setStartAfter(n) { this.setStart(parentFor(n), idx(n) + 1); } setEndBefore(n) { this.setEnd(parentFor(n), idx(n)); } setEndAfter(n) { this.setEnd(parentFor(n), idx(n) + 1); }
  collapse(s = false) { const r = this[P]; if (s) { r.ec = r.sc; r.eo = r.so; } else { r.sc = r.ec; r.so = r.eo; } }
  selectNode(n) { const p = parentFor(n), i = idx(n), r = this[P]; r.sc = r.ec = p; r.so = i; r.eo = i + 1; }
  selectNodeContents(n) { if (!(n instanceof Node)) throw new TypeError('not a Node'); if (n.nodeType === 10) throw err('InvalidNodeTypeError'); const r = this[P]; r.sc = r.ec = n; r.so = 0; r.eo = lenOf(n); }
  cloneRange() { const r = this[P]; return mkRange(r.sc, r.so, r.ec, r.eo); } detach() {}
  compareBoundaryPoints(how, o) { if (arguments.length < 2 || !(o instanceof Range)) throw new TypeError('not a Range'); how = how & 0xffff; if (how > 3) throw err('NotSupportedError'); const a = this[P], b = o[P]; if (rootOf(a.sc) !== rootOf(b.sc)) throw err('WrongDocumentError'); const [x, i] = how === 0 || how === 3 ? [a.sc, a.so] : [a.ec, a.eo], [y, j] = how === 0 || how === 1 ? [b.sc, b.so] : [b.ec, b.eo]; return order(x, i, y, j); }
  comparePoint(n, o) { if (!(n instanceof Node)) throw new TypeError('not a Node'); const r = this[P]; if (rootOf(n) !== rootOf(r.sc)) throw err('WrongDocumentError'); o = point(n, o); return order(n, o, r.sc, r.so) < 0 ? -1 : order(n, o, r.ec, r.eo) > 0 ? 1 : 0; }
  isPointInRange(n, o) { if (!(n instanceof Node)) throw new TypeError('not a Node'); const r = this[P]; if (rootOf(n) !== rootOf(r.sc)) return false; o = point(n, o); return order(n, o, r.sc, r.so) >= 0 && order(n, o, r.ec, r.eo) <= 0; }
  intersectsNode(n) { if (!(n instanceof Node)) throw new TypeError('not a Node'); const r = this[P]; if (rootOf(n) !== rootOf(r.sc)) return false; const p = n.parentNode; if (!p) return true; const i = idx(n); return order(p, i, r.ec, r.eo) < 0 && order(p, i + 1, r.sc, r.so) > 0; }
  cloneContents() { return contents(this[P], false); }
  extractContents() { const r = this[P], [n, o] = landing(r), f = contents({ ...r }, true); r.sc = r.ec = n; r.so = r.eo = o; return f; }
  deleteContents() {
    const r = this[P]; if (this.collapsed) return; const { sc, so, ec, eo } = r;
    if (sc === ec && isData(sc)) { sc.replaceData(so, eo - so, ''); return; }
    const gone = [], look = a => { for (const c of [...a.childNodes]) { const i = idx(c); if (order(a, i, sc, so) >= 0 && order(a, i + 1, ec, eo) <= 0) gone.push(c); else if (c.contains(sc) || c.contains(ec)) look(c); } };
    look(this.commonAncestorContainer); const [n, o] = landing(r);
    if (isData(sc)) sc.replaceData(so, lenOf(sc) - so, ''); for (const g of gone) remove(g); if (isData(ec)) ec.replaceData(0, eo, ''); r.sc = r.ec = n; r.so = r.eo = Math.min(o, lenOf(n));
  }
  insertNode(n) {
    if (!(n instanceof Node)) throw new TypeError('not a Node'); const r = this[P], s = r.sc;
    if (s.nodeType === 7 || s.nodeType === 8 || s.nodeType === 3 && !s.parentNode || s === n) throw err('HierarchyRequestError');
    let ref = s.nodeType === 3 ? s : s.childNodes[r.so] || null; const p = ref ? ref.parentNode : s; checkInsert(p, n, ref, false);
    if (s.nodeType === 3) ref = s.splitText(r.so); if (n === ref) ref = ref.nextSibling; if (n.parentNode) remove(n);
    let o = ref ? idx(ref) : lenOf(p); o += n.nodeType === 11 ? lenOf(n) : 1; const was = this.collapsed; insert(p, n, ref); if (was) { r.ec = p; r.eo = o; }
  }
  surroundContents(n) { if (!(n instanceof Node)) throw new TypeError('not a Node'); const r = this[P]; for (const [a, b] of [[r.sc, r.ec], [r.ec, r.sc]]) for (let x = a; x && !x.contains(b); x = x.parentNode) if (x.nodeType !== 3) throw err('InvalidStateError', 'The range covers part of an element'); if (n.nodeType === 9 || n.nodeType === 10 || n.nodeType === 11) throw err('InvalidNodeTypeError'); const f = this.extractContents(); while (n.firstChild) remove(n.firstChild); this.insertNode(n); n.appendChild(f); this.selectNode(n); }
  toString() { const { sc, so, ec, eo } = this[P]; if (sc === ec && sc.nodeType === 3) return sc.data.slice(so, eo); let s = sc.nodeType === 3 ? sc.data.slice(so) : ''; const end = ec.nodeType === 3 ? ec : ec.childNodes[eo] || past(ec, null); for (let n = sc.nodeType === 3 ? past(sc, null) : sc.childNodes[so] || past(sc, null); n && n !== end; n = after(n, null)) if (n.nodeType === 3 || n.nodeType === 4) s += n.data; if (ec.nodeType === 3) s += ec.data.slice(0, eo); return s; }
  createContextualFragment(h) { const c = this.startContainer; return fragFrom((c.nodeType === 1 ? c : c.parentElement || document.body)[I], String(h)); }
  getBoundingClientRect() { const c = this.commonAncestorContainer; return (c.nodeType === 1 ? c : c.parentElement || document.body).getBoundingClientRect(); } getClientRects() { return [this.getBoundingClientRect()]; }
}
['START_TO_START', 'START_TO_END', 'END_TO_END', 'END_TO_START'].forEach((k, i) => { hide(Range, k, i); hide(Range.prototype, k, i); });
// Where a range ends up once what it covers is gone.
const landing = ({ sc, so, ec }) => { if (sc.contains(ec)) return [sc, so]; let n = sc; while (n.parentNode && !n.parentNode.contains(ec)) n = n.parentNode; return [n.parentNode, idx(n) + 1]; };
const contents = ({ sc, so, ec, eo }, take) => {
  const f = ownerOf(sc).createDocumentFragment(); if (sc === ec && so === eo) return f;
  const part = (n, a, b) => { const c = n.cloneNode(false); c.data = n.data.slice(a, b); insert(f, c, null); if (take) n.replaceData(a, b - a, ''); };
  if (sc === ec && isData(sc)) { part(sc, so, eo); return f; }
  let ca = sc; while (!ca.contains(ec)) ca = ca.parentNode;
  const first = sc.contains(ec) ? null : kidOf(ca, sc), last = ec.contains(sc) ? null : kidOf(ca, ec);
  const whole = [...ca.childNodes].slice(first ? idx(first) + 1 : so, last ? idx(last) : eo);
  if (whole.some(n => n.nodeType === 10)) throw err('HierarchyRequestError');
  const half = (n, r) => { const c = n.cloneNode(false); insert(f, c, null); const g = contents(r, take); if (g.firstChild) insert(c, g, null); };
  if (first) isData(first) ? part(sc, so, lenOf(sc)) : half(first, { sc, so, ec: first, eo: lenOf(first) });
  for (const n of whole) insert(f, take ? n : n.cloneNode(true), null);
  if (last) isData(last) ? part(ec, 0, eo) : half(last, { sc: last, so: 0, ec, eo });
  return f;
};
let ranges = [], backward = false;
const pick = (a, i, b, j) => { const r = new Range(), back = rootOf(a) === rootOf(b) && order(a, i, b, j) > 0; if (back) { r.setStart(b, j); r.setEnd(a, i); } else { r.setStart(a, i); r.setEnd(b, j); } ranges = [r]; backward = back; };
class Selection {
  get rangeCount() { return ranges.length; } getRangeAt(i) { if (!ranges[i >>> 0]) throw err('IndexSizeError'); return ranges[i >>> 0]; }
  addRange(r) { if (!(r instanceof Range)) throw new TypeError('not a Range'); if (ranges.length || rootOf(r.startContainer) !== document) return; ranges = [r]; backward = false; } removeRange(r) { if (!(r instanceof Range)) throw new TypeError('not a Range'); if (ranges[0] !== r) throw err('NotFoundError'); ranges = []; } removeAllRanges() { ranges = []; } empty() { ranges = []; }
  get isCollapsed() { return !ranges.length || ranges[0].collapsed; } get type() { return !ranges.length ? 'None' : ranges[0].collapsed ? 'Caret' : 'Range'; } get direction() { return this.isCollapsed ? 'none' : backward ? 'backward' : 'forward'; }
  get anchorNode() { const r = ranges[0]; return r ? backward ? r.endContainer : r.startContainer : null; } get anchorOffset() { const r = ranges[0]; return r ? backward ? r.endOffset : r.startOffset : 0; } get focusNode() { const r = ranges[0]; return r ? backward ? r.startContainer : r.endContainer : null; } get focusOffset() { const r = ranges[0]; return r ? backward ? r.startOffset : r.endOffset : 0; }
  collapse(n, o = 0) { if (n === null) { ranges = []; return; } o = point(n, o); if (rootOf(n) === document) pick(n, o, n, o); } setPosition(n, o) { this.collapse(n, o); }
  collapseToStart() { const r = ranges[0]; if (!r) throw err('InvalidStateError'); this.collapse(r.startContainer, r.startOffset); } collapseToEnd() { const r = ranges[0]; if (!r) throw err('InvalidStateError'); this.collapse(r.endContainer, r.endOffset); }
  extend(n, o = 0) { if (!(n instanceof Node)) throw new TypeError('not a Node'); if (rootOf(n) !== document) return; if (!ranges.length) throw err('InvalidStateError'); o = point(n, o); pick(this.anchorNode, this.anchorOffset, n, o); }
  setBaseAndExtent(a, i, b, j) { i = point(a, i); j = point(b, j); if (rootOf(a) === document && rootOf(b) === document) pick(a, i, b, j); } selectAllChildren(n) { if (!(n instanceof Node)) throw new TypeError('not a Node'); if (n.nodeType === 10) throw err('InvalidNodeTypeError'); if (rootOf(n) === document) pick(n, 0, n, H.kids(n[I]).length); }
  deleteFromDocument() { if (ranges[0]) ranges[0].deleteContents(); } containsNode(n, partly = false) { const r = ranges[0]; if (!r || rootOf(n) !== document) return false; if (partly) return r.intersectsNode(n); const p = n.parentNode; if (!p) return false; const i = idx(n); return order(p, i, r.startContainer, r.startOffset) >= 0 && order(p, i + 1, r.endContainer, r.endOffset) <= 0; }
  modify() {} toString() { return ranges[0] ? ranges[0].toString() : H.selection(); }
}
const selection = Object.create(Selection.prototype); G.Selection = Selection;
G.getSelection = () => selection;
Object.assign(G, { Node, Element, HTMLElement, HTMLUnknownElement, CharacterData, Text, Comment, ProcessingInstruction, CDATASection, NamedNodeMap, DOMImplementation, XMLDocument, DocumentType, DocumentFragment, Document, HTMLDocument, SVGElement, SVGGraphicsElement, SVGSVGElement, SVGPathElement, NodeFilter, TreeWalker, NodeIterator, AbstractRange, StaticRange, Range });
hide(G, 'getComputedStyle', (el, ps) => { if (!(el instanceof Element)) throw new TypeError('not an Element'); const t = Object.create(CSSStyleDeclaration.prototype), get = n => H.style(el[I], n); return new Proxy(t, { get(_, k) { if (typeof k !== 'string') return undefined; if (k === 'getPropertyValue') return n => get(String(n)); if (k === 'getPropertyPriority') return () => ''; if (k === 'length') return 0; if (k === 'cssText') return ''; if (k === 'item') return () => ''; if (k === 'setProperty' || k === 'removeProperty') return () => { throw err('NoModificationAllowedError'); }; const n = kebab(k); return H.cssKnown(n) ? get(n) : undefined; }, has(_, k) { return H.cssKnown(kebab(String(k))); } }); });

// ---------- custom elements ----------
const registry = new Map(), waiting = new Map();
const upgrade = (el, d) => { const p = el[P] || hide(el, P, {})[P]; if (p.ce) return; p.ce = d; creating.push(el); try { new d.C(); } catch (e) { report(e); return; } finally { creating.pop(); } for (const n of d.observed) { const v = H.attr(el[I], n); if (v !== null) react(el, 'attributeChangedCallback', n, null, v, null); } if (el.isConnected) react(el, 'connectedCallback'); };
class CustomElementRegistry {
  define(n, C, o) { n = String(n); if (!/^[a-z][^A-Z\s\/>]*-[^A-Z\s\/>]*$/.test(n)) throw err('SyntaxError', `'${n}' is not a valid custom element name`); if (registry.has(n) || [...registry.values()].some(d => d.C === C)) throw err('NotSupportedError', `'${n}' has already been defined`); const d = { name: n, C, observed: [...(C.observedAttributes || [])].map(String), ext: o && o.extends }; registry.set(n, d); if (ready !== 'none' && !d.ext) for (const id of H.byTag(0, n)) { const w = wrap(id); upgrade(w, d); } const w = waiting.get(n); if (w) { w.ok(C); waiting.delete(n); } }
  get(n) { const d = registry.get(n); return d && d.C; } getName(C) { for (const d of registry.values()) if (d.C === C) return d.name; return null; } whenDefined(n) { const d = registry.get(n); if (d) return Promise.resolve(d.C); let w = waiting.get(n); if (!w) { w = {}; w.p = new Promise(r => { w.ok = r; }); waiting.set(n, w); } return w.p; } upgrade(r) { for (const id of H.custom(r[I])) { const d = registry.get(H.name(id)); d && upgrade(wrap(id), d); } }
}
G.CustomElementRegistry = CustomElementRegistry; G.customElements = new CustomElementRegistry();

// ---------- scripts and load events ----------
let curScript = null, ready = 'loading';
const isJs = t => { t = (t || '').trim().toLowerCase(); return t === '' || /^(text|application)\/(x-)?(java|ecma)script$/.test(t) || t === 'text/jscript'; };
const evalScript = (el, code, url) => { const save = curScript; curScript = el; try { H.run(code, url); } catch (e) { report(e); } finally { curScript = save; } };
const runScript = el => { // inserted by script
  const p = el[P] || hide(el, P, {})[P]; if (p.ran || !H.startScript(el[I])) return;
  const type = el.getAttribute('type'), src = el.getAttribute('src');
  if ((type || '').trim() === 'module') { p.ran = true; H.module(src !== null ? H.url(src, null) : '', src !== null ? '' : el.text).then(() => src !== null && fire(el, new Event('load')), e => { report(e); fire(el, new Event('error')); }); return; }
  if (!isJs(type)) return;
  if (src === null) { const t = el.text; if (!t) { H.unstart(el[I]); return; } p.ran = true; evalScript(el, t, H.docUrl()); return; }
  p.ran = true; const u = H.url(src, null);
  if (!u) return void setTimeout(() => fire(el, new Event('error')), 0);
  H.loadScript(u, (code, final) => { if (code === null) return void fire(el, new Event('error')); evalScript(el, code, final); fire(el, new Event('load')); }, el.async === false);
};
const pendingLoads = new Map();
const watchLoad = el => { const n = el.localName; if (n === 'img' && el.hasAttribute('src') || n === 'link' && el.isConnected && /\bstylesheet\b/i.test(el.rel)) { pendingLoads.set(el[I], el); if (n === 'img') H.wantImg(el[I]); } };
let anims = [];

// ---------- entry points for the host ----------
Object.defineProperty(G, 'document', { value: (() => { const d = Object.create(HTMLDocument.prototype); hide(d, I, 0); if (H.docKind(0) !== 'text/html') hide(d, XML, true); strong.set(0, d); return d; })(), enumerable: true });
handlers(G, [...HANDLERS, 'hashchange', 'popstate', 'beforeunload', 'unload', 'message', 'online', 'offline', 'storage', 'pageshow', 'pagehide', 'unhandledrejection', 'rejectionhandled', 'DOMContentLoaded', 'afterprint', 'beforeprint', 'languagechange', 'messageerror']);
for (const k of ['addEventListener', 'removeEventListener', 'dispatchEvent']) hide(G, k, function (...a) { return EventTarget.prototype[k].apply(this === undefined ? G : this, a); });
// Elements by id (and some by name) as globals, below everything else on the prototype chain.
const Named = Object.create(EventTarget.prototype), Win = Object.create(Named); hide(Win, 'constructor', function Window() { throw new TypeError('Illegal constructor'); }); Win.constructor.prototype = Win; hide(Win, Symbol.toStringTag, 'Window'); hide(G, 'Window', Win.constructor); Object.setPrototypeOf(G, Win);
const named = () => { for (const n of H.newIds()) if (!(n in G)) Object.defineProperty(Named, n, { configurable: true, get() { const e = wrap(H.byId(n)) || document.querySelector(`[name="${CSS.escape(n)}"]`); return e && e.localName === 'iframe' && e.getAttribute('name') === n ? e.contentWindow : e || undefined; }, set(v) { Object.defineProperty(G, n, { value: v, writable: true, configurable: true, enumerable: true }); } }); };
const X = {
  wrap, fire, report, focus, hide, def, err, handlers, live, I, P, src: MSRC,
  dispatch(id, C, type, o, trusted) { const t = id < 0 ? G : wrap(id); if (!t) return true; const e = new G[C](type, o); e[P].trusted = trusted !== false; if (id >= 0 && o && o.view === undefined && 'view' in e) e.view = G; return fire(t, e); },
  wants: t => (byType[t] || 0) > 0,
  reset() { for (const id of [...strong.keys()]) if (id !== 0) strong.delete(id); weak.clear(); pendingLoads.clear(); },
  runParser(id, code, url) { named(); evalScript(wrap(id), code, url); },
  fireOn(id, t) { fire(id < 0 ? G : wrap(id), new Event(t)); },
  setReady(s) { ready = s; named(); fire(document, new Event('readystatechange')); if (s === 'complete') { const e = new Event('load'); e[P].target = document; fire(G, e); fire(G, new PageTransitionEvent('pageshow')); } },
  dcl() { fire(document, new Event('DOMContentLoaded', { bubbles: true })); },
  moduleDone(id, p) { const el = wrap(id); p.then(() => fire(el, new Event('load')), e => { report(e); fire(el, new Event('error')); }); },
  submit(f, b) { return submitForm(wrap(f), b < 0 ? null : wrap(b)); }, hostFocus(id) { focus(id < 0 ? null : wrap(id), true); }, edited(id) { const w = wrap(id); (w[P] || hide(w, P, {})[P]).dirty = true; },
  clip(id, type, text) { const m = new Map(text === null ? [] : [['text/plain', text]]); const key = t => t === 'text' || t === 'Text' ? 'text/plain' : t; const dt = { items: [], files: [], types: [...m.keys()], getData: t => m.get(key(t)) || '', setData(t, v) { m.set(key(t), String(v)); }, clearData() { m.clear(); } }; const ok = fire(id < 0 ? document : wrap(id), new ClipboardEvent(type, { bubbles: true, cancelable: true, composed: true, clipboardData: dt })); return ok ? null : m.get('text/plain') || ''; },
  commit(id) { const w = wrap(id); if (w[P] && w[P].dirty) { w[P].dirty = false; fire(w, new Event('change', { bubbles: true })); } },
  setFiles(id, files) { const w = wrap(id); w.files = files.map(f => new File([f.data], f.name, { type: f.type })); fire(w, new Event('input', { bubbles: true })); fire(w, new Event('change', { bubbles: true })); },
  loads() { if (pendingLoads.size) for (const [id, el] of [...pendingLoads]) { const s = H.loadState(id); if (s) { pendingLoads.delete(id); fire(el, new Event(s === 1 ? 'load' : 'error')); } } },
  initial(ids) { for (const id of ids) { const n = H.name(id); if (n === 'img' ? H.handlers(id).some(h => h === 'onload' || h === 'onerror') || strong.has(id) : n === 'link') watchLoad(wrap(id)); } }, handlersOn(ids) { for (const id of ids) wrap(id); }, sweep,
};
return X;
})
