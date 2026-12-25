// Web platform APIs that are not part of the DOM tree.
(function (H, G, X) {
'use strict';
const { fire, report, hide, err, handlers, P } = X;
const hides = o => { for (const k of Object.keys(o)) hide(G, k, o[k]); };
const me = H.no();
for (const k of ['window', 'self', 'frames']) Object.defineProperty(G, k, { value: G, writable: k !== 'window', enumerable: true });
Object.defineProperties(G, { closed: { value: false }, opener: { value: null, writable: true }, name: { value: '', writable: true }, status: { value: '', writable: true }, isSecureContext: { get: () => /^(https:|file:|about:|http:\/\/(localhost|127\.))/.test(H.docUrl()) }, origin: { get: () => H.key() }, crossOriginIsolated: { value: false } });
// Other documents of the tab. Those of this origin are reached directly, the rest only through a stand-in that knows a few harmless things.
const outs = new Map(), winNo = new WeakMap();
const outside = no => {
  if (outs.has(no)) return outs.get(no);
  const deny = () => { throw err('SecurityError', 'Blocked a frame from accessing a cross-origin frame.'); };
  const go = (u, r) => { const x = H.url(String(u), null); if (!x) throw err('SyntaxError', 'Invalid URL'); H.steer(no, x, r); };
  const loc = new Proxy({}, { get(_, k) { return k === 'replace' ? u => go(u, true) : k === 'then' || typeof k === 'symbol' ? undefined : deny(); }, set(_, k, v) { k === 'href' ? go(v, false) : deny(); return true; }, has: deny, ownKeys: () => [], getPrototypeOf: () => null, defineProperty: deny, deleteProperty: deny, getOwnPropertyDescriptor: () => undefined, setPrototypeOf: () => false });
  const own = { postMessage: (d, o, t) => post(no, d, o, t), focus() {}, blur() {}, close() {} };
  const w = new Proxy({}, {
    get(_, k) {
      if (typeof k === 'symbol' || k === 'then') return undefined;
      if (Object.hasOwn(own, k)) return own[k];
      switch (k) { case 'window': case 'self': case 'frames': return w; case 'closed': return false; case 'opener': return null; case 'location': return loc; case 'length': return H.frameList(no).length; case 'parent': return winOf(H.parentNo(no)); case 'top': return winOf(H.topNo()); }
      if (/^\d+$/.test(k)) { const l = H.frameList(no); if (+k < l.length) return winOf(l[+k]); }
      return deny();
    },
    set(_, k, v) { if (k !== 'location') deny(); go(v, false); return true; }, has: (_, k) => k === 'then' ? false : deny(), ownKeys: () => [], getPrototypeOf: () => null, setPrototypeOf: () => false, defineProperty: deny, deleteProperty: deny, getOwnPropertyDescriptor: () => undefined,
  });
  outs.set(no, w); winNo.set(w, no); return w;
};
const winOf = X.winOf = no => no === me ? G : H.frameWin(no) || outside(no);
Object.defineProperties(G, {
  top: { get: () => winOf(H.topNo()), enumerable: true },
  parent: { get: () => winOf(H.parentNo(me)), set(v) { Object.defineProperty(G, 'parent', { value: v, writable: true, configurable: true, enumerable: true }); }, enumerable: true, configurable: true },
  length: { get: () => H.frameList(me).length, set(v) { Object.defineProperty(G, 'length', { value: v, writable: true, configurable: true, enumerable: true }); }, enumerable: true, configurable: true },
  frameElement: { get: () => H.frameEl(), enumerable: true, configurable: true },
});
{ const N = Object.getPrototypeOf(Object.getPrototypeOf(G)); for (let i = 0; i < 24; i++) Object.defineProperty(N, i, { get() { const l = H.frameList(me); return i < l.length ? winOf(l[i]) : undefined; }, set(v) { Object.defineProperty(G, i, { value: v, writable: true, configurable: true, enumerable: true }); }, configurable: true }); }

// ---------- console ----------
const show = (v, d = 0, seen = new Set()) => {
  if (typeof v === 'string') return d ? JSON.stringify(v) : v;
  if (typeof v === 'function') return `ƒ ${v.name || 'anonymous'}`;
  if (typeof v === 'bigint') return v + 'n';
  if (v === null || typeof v !== 'object') return String(v);
  if (v instanceof Error) return `${v.name}: ${v.message}${v.stack ? '\n' + v.stack.trimEnd() : ''}`;
  if (v instanceof Element) return v.cloneNode(false).outerHTML;
  if (seen.has(v)) return '[Circular]';
  if (d > 2) return Array.isArray(v) ? '[…]' : '{…}';
  seen.add(v);
  try {
    if (Array.isArray(v) || ArrayBuffer.isView(v) && !(v instanceof DataView)) { const a = Array.from(v).slice(0, 100).map(x => show(x, d + 1, seen)); return `[${a.join(', ')}${v.length > 100 ? ', …' : ''}]`; }
    if (v instanceof Map) return `Map(${v.size}) {${[...v].slice(0, 50).map(([k, x]) => `${show(k, d + 1, seen)} => ${show(x, d + 1, seen)}`).join(', ')}}`;
    if (v instanceof Set) return `Set(${v.size}) {${[...v].slice(0, 50).map(x => show(x, d + 1, seen)).join(', ')}}`;
    if (v instanceof Date || v instanceof RegExp) return String(v);
    if (v instanceof Promise) return 'Promise {}';
    const n = v.constructor && v.constructor !== Object ? v.constructor.name + ' ' : '';
    return `${n}{${Object.keys(v).slice(0, 50).map(k => `${k}: ${show(v[k], d + 1, seen)}`).join(', ')}}`;
  } catch { return '[object]'; } finally { seen.delete(v); }
};
const fmt = a => { if (typeof a[0] === 'string' && a[0].includes('%')) { let i = 1; const s = a[0].replace(/%([sdifoOc%])/g, (m, c) => c === '%' ? '%' : i >= a.length ? m : c === 'c' ? (i++, '') : c === 's' ? show(a[i++]) : c === 'd' || c === 'i' ? String(parseInt(a[i++])) : c === 'f' ? String(+a[i++]) : show(a[i++], 1)); return [s, ...a.slice(i).map(x => show(x))].join(' '); } return a.map(x => show(x)).join(' '); };
const timersC = {}, counts = {}; let ind = '';
const out = l => (...a) => H.log(l, ind + fmt(a));
G.console = { log: out(1), info: out(1), debug: out(0), warn: out(2), error: out(3), trace: out(0), dir: o => H.log(1, show(o)), dirxml: out(1), table: out(1), assert: (c, ...a) => { if (!c) H.log(3, 'Assertion failed: ' + fmt(a)); }, group: (...a) => { if (a.length) H.log(1, ind + fmt(a)); ind += '  '; }, groupCollapsed: (...a) => G.console.group(...a), groupEnd: () => { ind = ind.slice(2); }, time: (l = 'default') => { timersC[l] = performance.now(); }, timeLog: (l = 'default') => H.log(1, `${l}: ${(performance.now() - timersC[l]).toFixed(2)} ms`), timeEnd: (l = 'default') => { H.log(1, `${l}: ${(performance.now() - timersC[l]).toFixed(2)} ms`); delete timersC[l]; }, count: (l = 'default') => H.log(1, `${l}: ${counts[l] = (counts[l] || 0) + 1}`), countReset: l => { counts[l] = 0; }, clear() {} };

// ---------- timers ----------
const timers = new Map(); let nest = 0;
const setT = (f, ms, a, rep) => { ms = Math.max(0, +ms || 0); if (nest > 4 && ms < 4) ms = 4; const id = H.timer(ms); timers.set(id, { f: typeof f === 'function' ? f : new Function(String(f)), a, ms, rep, n: nest + 1 }); return id; };
hides({ setTimeout: (f, ms, ...a) => setT(f, ms, a, false), setInterval: (f, ms, ...a) => setT(f, ms, a, true), clearTimeout: id => { if (timers.delete(id)) H.untimer(id); }, clearInterval: id => { if (timers.delete(id)) H.untimer(id); } });
let raf = new Map(), rafId = 0, cancelled = new Set();
hides({ requestAnimationFrame: f => { raf.set(++rafId, f); H.wantFrame(); return rafId; }, cancelAnimationFrame: id => { raf.delete(id); cancelled.add(id); }, requestIdleCallback: (f, o) => setTimeout(() => f({ didTimeout: false, timeRemaining: () => 10 }), 1), cancelIdleCallback: id => clearTimeout(id) });
const mc = [];
hide(G, 'queueMicrotask', f => { if (typeof f !== 'function') throw new TypeError('not a function'); Promise.resolve().then(() => { try { f(); } catch (e) { report(e); } }); });
class Performance extends EventTarget { now() { return H.now(); } get timeOrigin() { return H.origin(); } mark(n) { const m = { name: n, entryType: 'mark', startTime: H.now(), duration: 0 }; mc.push(m); return m; } measure(n, a, b) { const f = x => (mc.find(m => m.name === x) || {}).startTime || 0; const s = typeof a === 'string' ? f(a) : 0, m = { name: n, entryType: 'measure', startTime: s, duration: (typeof b === 'string' ? f(b) : H.now()) - s }; mc.push(m); return m; } getEntries() { return mc.slice(); } getEntriesByName(n) { return mc.filter(m => m.name === n); } getEntriesByType(t) { return mc.filter(m => m.entryType === t); } clearMarks() { mc.length = 0; } clearMeasures() {} clearResourceTimings() {} setResourceTimingBufferSize() {} toJSON() { return {}; } get timing() { const o = Math.round(H.origin()); return { navigationStart: o, fetchStart: o, domLoading: o, domInteractive: o, domContentLoadedEventEnd: o, domComplete: o, loadEventEnd: o, responseEnd: o, requestStart: o, responseStart: o }; } get navigation() { return { type: 0, redirectCount: 0 }; } }
G.Performance = Performance; G.performance = Object.create(Performance.prototype);
G.PerformanceObserver = class PerformanceObserver { constructor() {} observe() {} disconnect() {} takeRecords() { return []; } }; G.PerformanceObserver.supportedEntryTypes = [];

// ---------- encoding ----------
G.TextEncoder = class TextEncoder { get encoding() { return 'utf-8'; } encode(s = '') { return new Uint8Array(H.utf8(String(s))); } encodeInto(s, d) { const b = this.encode(s), n = Math.min(b.length, d.length); d.set(b.subarray(0, n)); return { read: s.length, written: n }; } };
const bytes = b => b == null ? new Uint8Array(0) : b instanceof ArrayBuffer || (typeof SharedArrayBuffer !== 'undefined' && b instanceof SharedArrayBuffer) ? new Uint8Array(b) : new Uint8Array(b.buffer, b.byteOffset, b.byteLength);
G.TextDecoder = class TextDecoder { constructor(l = 'utf-8', o = {}) { this.encoding = H.encName(String(l)); if (!this.encoding) throw new RangeError('unknown encoding'); this.fatal = !!o.fatal; this.ignoreBOM = !!o.ignoreBOM; hide(this, P, new Uint8Array(0)); } decode(b, o) { let u = bytes(b); if (this[P].length) { const j = new Uint8Array(this[P].length + u.length); j.set(this[P]); j.set(u, this[P].length); u = j; this[P] = new Uint8Array(0); } if (o && o.stream && this.encoding === 'utf-8') { let k = u.length; for (let i = 1; i <= 3 && i <= u.length; i++) { const c = u[u.length - i]; if (c >= 0xC0) { if ((c >= 0xF0 ? 4 : c >= 0xE0 ? 3 : 2) > i) k = u.length - i; break; } if (c < 0x80) break; } this[P] = u.slice(k); u = u.subarray(0, k); } const s = H.decode(this.encoding, u, this.fatal); if (s === null) throw new TypeError('invalid data'); return s; } };
hides({ atob: s => { const r = H.atob(String(s)); if (r === null) throw err('InvalidCharacterError', 'The string to be decoded is not correctly encoded.'); return Array.from(new Uint8Array(r), c => String.fromCharCode(c)).join(''); }, btoa: s => { s = String(s); const b = new Uint8Array(s.length); for (let i = 0; i < s.length; i++) { const c = s.charCodeAt(i); if (c > 255) throw err('InvalidCharacterError'); b[i] = c; } return H.b64(b.buffer); } });

// ---------- URL ----------
class URLSearchParams {
  constructor(i = '') { let l = []; if (typeof i === 'object' && i !== null) { l = typeof i[Symbol.iterator] === 'function' ? [...i].map(([a, b]) => [String(a), String(b)]) : Object.keys(i).map(k => [k, String(i[k])]); } else { i = String(i); if (i[0] === '?') i = i.slice(1); l = parseQ(i); } hide(this, P, { l, u: null }); }
  up() { const u = this[P].u; if (u) u.setQ(this.toString()); }
  append(k, v) { this[P].l.push([String(k), String(v)]); this.up(); } delete(k, v) { this[P].l = this[P].l.filter(x => x[0] !== String(k) || v !== undefined && x[1] !== String(v)); this.up(); } get(k) { const e = this[P].l.find(x => x[0] === String(k)); return e ? e[1] : null; } getAll(k) { return this[P].l.filter(x => x[0] === String(k)).map(x => x[1]); } has(k, v) { return this[P].l.some(x => x[0] === String(k) && (v === undefined || x[1] === String(v))); }
  set(k, v) { k = String(k); const l = this[P].l, i = l.findIndex(x => x[0] === k); if (i < 0) l.push([k, String(v)]); else { l[i][1] = String(v); this[P].l = l.filter((x, j) => j <= i || x[0] !== k); } this.up(); } sort() { this[P].l.sort((a, b) => a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0); this.up(); }
  forEach(f, t) { for (const [k, v] of this[P].l) f.call(t, v, k, this); } keys() { return this[P].l.map(x => x[0])[Symbol.iterator](); } values() { return this[P].l.map(x => x[1])[Symbol.iterator](); } entries() { return this[P].l.map(x => [x[0], x[1]])[Symbol.iterator](); } [Symbol.iterator]() { return this.entries(); } get size() { return this[P].l.length; } toString() { return this[P].l.map(([k, v]) => encQ(k) + '=' + encQ(v)).join('&'); }
}
const encQ = s => encodeURIComponent(s.toWellFormed ? s.toWellFormed() : s).replace(/[!'()~]/g, c => '%' + c.charCodeAt(0).toString(16).toUpperCase()).replace(/%20/g, '+');
const decQ = s => { s = s.replace(/\+/g, ' '); try { return decodeURIComponent(s); } catch { return H.percent(s); } };
const parseQ = s => s.split('&').filter(Boolean).map(x => { const i = x.indexOf('='); return i < 0 ? [decQ(x), ''] : [decQ(x.slice(0, i)), decQ(x.slice(i + 1))]; });
const URLK = ['href', 'origin', 'protocol', 'username', 'password', 'host', 'hostname', 'port', 'pathname', 'search', 'hash'];
class URL {
  constructor(u, b) { const r = H.urlParse(String(u), b === undefined ? null : String(b)); if (!r) throw new TypeError(`Invalid URL: ${u}`); hide(this, P, { r, q: null }); }
  setQ(s) { this[P].r = H.urlSet(this[P].r[0], 'search', s) || this[P].r; } get searchParams() { const p = this[P]; if (!p.q) { p.q = new URLSearchParams(p.r[9]); p.q[P].u = this; } return p.q; } toString() { return this[P].r[0]; } toJSON() { return this[P].r[0]; }
  static canParse(u, b) { return !!H.urlParse(String(u), b === undefined ? null : String(b)); } static parse(u, b) { try { return new URL(u, b); } catch { return null; } } static createObjectURL(b) { const u = `blob:${location.origin}/${crypto.randomUUID()}`; blobs.set(u, b); H.blobUrl(u, b[P].b, b.type); return u; } static revokeObjectURL(u) { blobs.delete(u); H.blobUrl(u, null, ''); }
}
URLK.forEach((k, i) => Object.defineProperty(URL.prototype, k, { enumerable: true, configurable: true, get() { return this[P].r[i]; }, set: k === 'origin' ? undefined : function (v) { const r = k === 'href' ? H.urlParse(String(v), null) : H.urlSet(this[P].r[0], k, String(v)); if (!r) { if (k === 'href') throw new TypeError('Invalid URL'); return; } this[P].r = r; if (this[P].q) this[P].q[P].l = parseQ(r[9].slice(1)); } }));
const blobs = new Map(); G.URL = URL; G.webkitURL = URL; G.URLSearchParams = URLSearchParams;

// ---------- blobs and files ----------
const joinB = parts => { const l = parts.map(p => p instanceof Blob ? new Uint8Array(p[P].b) : typeof p === 'object' && p !== null && (p instanceof ArrayBuffer || ArrayBuffer.isView(p)) ? bytes(p) : new TextEncoder().encode(String(p))); const n = l.reduce((a, x) => a + x.length, 0), o = new Uint8Array(n); let i = 0; for (const x of l) { o.set(x, i); i += x.length; } return o.buffer; };
class Blob { constructor(p = [], o = {}) { hide(this, P, { b: joinB([...p]), t: String(o.type || '').toLowerCase() }); } get size() { return this[P].b.byteLength; } get type() { return this[P].t; } slice(a = 0, b = this.size, t = '') { return new Blob([this[P].b.slice(a, b)], { type: t }); } arrayBuffer() { return Promise.resolve(this[P].b.slice(0)); } bytes() { return Promise.resolve(new Uint8Array(this[P].b.slice(0))); } text() { return Promise.resolve(new TextDecoder().decode(this[P].b)); } stream() { return streamOf(new Uint8Array(this[P].b)); } }
class File extends Blob { constructor(p, n, o = {}) { super(p, o); hide(this, 'name', String(n)); hide(this, 'lastModified', o.lastModified || Date.now()); hide(this, 'webkitRelativePath', ''); } }
G.Blob = Blob; G.File = File; G.FileList = class FileList {};
G.FileReader = class FileReader extends EventTarget { constructor() { super(); this.readyState = 0; this.result = null; this.error = null; } go(b, f) { this.readyState = 1; setTimeout(() => { this.readyState = 2; this.result = f(b[P].b); fire(this, new ProgressEvent('load')); fire(this, new ProgressEvent('loadend')); }, 0); } readAsText(b) { this.go(b, x => new TextDecoder().decode(x)); } readAsArrayBuffer(b) { this.go(b, x => x.slice(0)); } readAsDataURL(b) { this.go(b, x => `data:${b.type || 'application/octet-stream'};base64,${H.b64(x)}`); } readAsBinaryString(b) { this.go(b, x => Array.from(new Uint8Array(x), c => String.fromCharCode(c)).join('')); } abort() {} };
handlers(G.FileReader.prototype, ['load', 'loadend', 'loadstart', 'error', 'progress', 'abort']);
class FormData {
  constructor(f, by) { hide(this, P, []); if (f) for (const e of f.elements) { if (!e.name || e.disabled || e.closest('fieldset[disabled]')) continue; const t = e.type; if (/^(button|reset|submit|image)$/.test(t)) { if (e === by) this.append(e.name, e.value); continue; } if (/^(checkbox|radio)$/.test(t)) { if (e.checked) this.append(e.name, e.value); continue; } if (t === 'file') { const l = [...e.files]; if (!l.length) this.append(e.name, new File([], '')); for (const x of l) this.append(e.name, x); continue; } if (e.localName === 'select') { for (const o of e.selectedOptions) this.append(e.name, o.value); continue; } if (e.localName !== 'fieldset') this.append(e.name, e.value); } }
  append(k, v, n) { this[P].push([String(k), v instanceof Blob ? (v instanceof File && n === undefined ? v : new File([v], n || 'blob', { type: v.type })) : String(v)]); } delete(k) { const l = this[P].filter(x => x[0] !== k); this[P].length = 0; this[P].push(...l); } get(k) { const e = this[P].find(x => x[0] === k); return e ? e[1] : null; } getAll(k) { return this[P].filter(x => x[0] === k).map(x => x[1]); } has(k) { return this[P].some(x => x[0] === k); } set(k, v, n) { this.delete(k); this.append(k, v, n); }
  forEach(f, t) { for (const [k, v] of this[P]) f.call(t, v, k, this); } entries() { return this[P].map(x => [...x])[Symbol.iterator](); } keys() { return this[P].map(x => x[0])[Symbol.iterator](); } values() { return this[P].map(x => x[1])[Symbol.iterator](); } [Symbol.iterator]() { return this.entries(); }
}
G.FormData = FormData;
const multipart = fd => { const b = '----plume' + crypto.randomUUID().replace(/-/g, ''), p = []; const q = s => s.replace(/"/g, '%22').replace(/\r?\n/g, '%0D%0A'); for (const [k, v] of fd) { if (typeof v === 'string') p.push(`--${b}\r\nContent-Disposition: form-data; name="${q(k)}"\r\n\r\n${v}\r\n`); else p.push(`--${b}\r\nContent-Disposition: form-data; name="${q(k)}"; filename="${q(v.name)}"\r\nContent-Type: ${v.type || 'application/octet-stream'}\r\n\r\n`, v, '\r\n'); } p.push(`--${b}--\r\n`); return [joinB(p), `multipart/form-data; boundary=${b}`]; };
X.formBody = (id, by, multi) => { const fd = new FormData(X.wrap(id), by < 0 ? null : X.wrap(by)); if (multi) return multipart(fd); const u = new URLSearchParams(); for (const [k, v] of fd) u.append(k, typeof v === 'string' ? v : v.name); return u.toString(); };

// ---------- abort, streams ----------
class AbortSignal extends EventTarget { constructor() { super(); this.aborted = false; this.reason = undefined; } throwIfAborted() { if (this.aborted) throw this.reason; } static abort(r) { const s = new AbortSignal(); s.aborted = true; s.reason = r === undefined ? err('AbortError', 'signal is aborted without reason') : r; return s; } static timeout(ms) { const c = new AbortController(); setTimeout(() => c.abort(err('TimeoutError', 'signal timed out')), ms); return c.signal; } static any(l) { const c = new AbortController(); for (const s of l) { if (s.aborted) { c.abort(s.reason); break; } s.addEventListener('abort', () => c.abort(s.reason), { once: true }); } return c.signal; } }
handlers(AbortSignal.prototype, ['abort']);
class AbortController { constructor() { this.signal = new AbortSignal(); } abort(r) { const s = this.signal; if (s.aborted) return; s.aborted = true; s.reason = r === undefined ? err('AbortError', 'signal is aborted without reason') : r; fire(s, new Event('abort')); } }
G.AbortSignal = AbortSignal; G.AbortController = AbortController;
class ReadableStream {
  constructor(src = {}, st = {}) { const s = this, q = [], w = []; let done = false, fail, busy = false; const hw = st.highWaterMark === undefined ? 1 : st.highWaterMark;
    const pull = () => { if (busy || done || !src.pull) return; busy = true; Promise.resolve().then(() => src.pull(c)).then(() => { busy = false; if (w.length && !done) pull(); }, e => c.error(e)); };
    const c = { enqueue(v) { if (w.length) w.shift().ok({ value: v, done: false }); else q.push(v); }, close() { done = true; while (w.length) w.shift().ok({ value: undefined, done: true }); }, error(e) { done = true; fail = { e }; while (w.length) w.shift().no(e); }, get desiredSize() { return hw - q.length; }, byobRequest: null };
    hide(this, P, { locked: false, read: () => q.length ? Promise.resolve({ value: q.shift(), done: false }) : fail ? Promise.reject(fail.e) : done ? Promise.resolve({ value: undefined, done: true }) : new Promise((ok, no) => { w.push({ ok, no }); pull(); }), cancel: r => { done = true; q.length = 0; return Promise.resolve(src.cancel && src.cancel(r)); } }); if (src.start) { const r = src.start(c); if (r && r.catch) r.catch(e => c.error(e)); } }
  get locked() { return this[P].locked; } getReader() { if (this[P].locked) throw new TypeError('stream is locked'); this[P].locked = true; const p = this[P]; return { read: () => p.read(), cancel: r => p.cancel(r), releaseLock() { p.locked = false; }, closed: new Promise(() => {}) }; } cancel(r) { return this[P].cancel(r); }
  async *[Symbol.asyncIterator]() { const r = this.getReader(); for (;;) { const { value, done } = await r.read(); if (done) return; yield value; } }
  tee() { const r = this.getReader(), cs = []; let on = false; const pump = async () => { if (on) return; on = true; for (;;) { const { value, done } = await r.read(); if (done) { cs.forEach(c => c.close()); return; } cs.forEach(c => c.enqueue(value)); } }; return [0, 1].map(() => new ReadableStream({ start(c) { cs.push(c); }, pull: pump })); }
  async pipeTo(w) { const r = this.getReader(), x = w.getWriter(); for (;;) { const { value, done } = await r.read(); if (done) break; await x.write(value); } await x.close(); } pipeThrough(t) { this.pipeTo(t.writable); return t.readable; }
}
class WritableStream { constructor(s = {}) { hide(this, P, s); if (s.start) s.start({ error() {} }); } getWriter() { const s = this[P]; return { write: async v => s.write && s.write(v, {}), close: async () => s.close && s.close(), abort: async r => s.abort && s.abort(r), releaseLock() {}, ready: Promise.resolve(), closed: Promise.resolve(), desiredSize: 1 }; } }
class TransformStream { constructor(t = {}) { let c; this.readable = new ReadableStream({ start(x) { c = x; } }); const k = { enqueue: v => c.enqueue(v), terminate: () => c.close(), error: e => c.error(e) }; if (t.start) t.start(k); this.writable = new WritableStream({ write: v => t.transform ? t.transform(v, k) : k.enqueue(v), close: async () => { if (t.flush) await t.flush(k); c.close(); } }); } }
G.TextDecoderStream = class { constructor(l) { const d = new TextDecoder(l); const t = new TransformStream({ transform(v, c) { const s = d.decode(v, { stream: true }); if (s) c.enqueue(s); } }); this.readable = t.readable; this.writable = t.writable; } }; G.TextEncoderStream = class { constructor() { const e = new TextEncoder(), t = new TransformStream({ transform(v, c) { c.enqueue(e.encode(v)); } }); this.readable = t.readable; this.writable = t.writable; } };
const streamOf = u => new ReadableStream({ start(c) { if (u.length) c.enqueue(u); c.close(); } }); Object.assign(G, { ReadableStream, WritableStream, TransformStream });

// ---------- fetch ----------
class Headers {
  constructor(h) { hide(this, P, new Map()); if (h) { const l = h instanceof Headers || Array.isArray(h) || typeof h[Symbol.iterator] === 'function' ? [...h] : Object.entries(h); for (const [k, v] of l) this.append(k, v); } }
  chk(k) { k = String(k).toLowerCase(); if (!/^[!#$%&'*+\-.^_`|~0-9a-z]+$/.test(k)) throw new TypeError(`Invalid header name: ${k}`); return k; } append(k, v) { k = this.chk(k); v = String(v).trim(); const o = this[P].get(k); this[P].set(k, o === undefined ? v : o + ', ' + v); } set(k, v) { this[P].set(this.chk(k), String(v).trim()); } get(k) { const v = this[P].get(this.chk(k)); return v === undefined ? null : v; } has(k) { return this[P].has(this.chk(k)); } delete(k) { this[P].delete(this.chk(k)); }
  forEach(f, t) { for (const [k, v] of this) f.call(t, v, k, this); } entries() { return [...this[P]].sort((a, b) => a[0] < b[0] ? -1 : 1)[Symbol.iterator](); } keys() { return [...this.entries()].map(x => x[0])[Symbol.iterator](); } values() { return [...this.entries()].map(x => x[1])[Symbol.iterator](); } getSetCookie() { return []; } [Symbol.iterator]() { return this.entries(); }
}
const bodyOf = (b, h) => { if (b == null) return null; let t = null, r; if (typeof b === 'string') { r = joinB([b]); t = 'text/plain;charset=UTF-8'; } else if (b instanceof URLSearchParams) { r = joinB([b.toString()]); t = 'application/x-www-form-urlencoded;charset=UTF-8'; } else if (b instanceof FormData) [r, t] = multipart(b); else if (b instanceof Blob) { r = b[P].b; t = b.type || null; } else if (b instanceof ArrayBuffer || ArrayBuffer.isView(b)) r = joinB([b]); else if (b instanceof ReadableStream) return b; else { r = joinB([String(b)]); t = 'text/plain;charset=UTF-8'; } if (t && !h.has('content-type')) h.set('content-type', t); return r; };
const drain = async s => { const l = []; for await (const c of s) l.push(typeof c === 'string' ? c : bytes(c)); return joinB(l); };
const mixBody = C => { const take = async t => { const p = t[P]; if (p.used) throw new TypeError('body stream already read'); if (p.body !== null) p.used = true; return p.body instanceof ReadableStream ? drain(p.body) : p.body || new ArrayBuffer(0); };
  X.def(C.prototype, { get bodyUsed() { return this[P].used; }, get body() { const p = this[P]; if (p.body === null) return null; if (!(p.body instanceof ReadableStream)) p.body = streamOf(new Uint8Array(p.body)); return p.body; }, async arrayBuffer() { return take(this); }, async bytes() { return new Uint8Array(await take(this)); }, async text() { return new TextDecoder().decode(await take(this)); }, async json() { return JSON.parse(new TextDecoder().decode(await take(this))); }, async blob() { return new Blob([await take(this)], { type: this.headers.get('content-type') || '' }); }, async formData() { const f = new FormData(); for (const [k, v] of parseQ(new TextDecoder().decode(await take(this)))) f.append(k, v); return f; } }); };
class Request { constructor(i, o = {}) { const r = i instanceof Request ? i : null; const u = r ? r.url : H.url(String(i), null); if (!u) throw new TypeError(`Failed to parse URL from ${i}`); this.url = u; this.method = (o.method || (r ? r.method : 'GET')).toUpperCase().replace(/^PATCH$/i, 'PATCH'); this.headers = new Headers(o.headers || (r ? r.headers : undefined)); this.mode = o.mode || (r ? r.mode : 'cors'); this.credentials = o.credentials || (r ? r.credentials : 'same-origin'); this.cache = o.cache || 'default'; this.redirect = o.redirect || (r ? r.redirect : 'follow'); this.referrer = 'about:client'; this.integrity = ''; this.keepalive = !!o.keepalive; this.signal = o.signal || (r ? r.signal : new AbortSignal()); if (o.body != null && /^(GET|HEAD)$/.test(this.method)) throw new TypeError('Request with GET/HEAD method cannot have body.'); hide(this, P, { used: false, body: o.body !== undefined ? bodyOf(o.body, this.headers) : r ? r[P].body : null }); } clone() { return new Request(this); } }
class Response { constructor(b = null, o = {}) { this.status = o.status === undefined ? 200 : o.status; if (this.status !== 0 && (this.status < 200 || this.status > 599) && !o[P]) throw new RangeError('Invalid status'); this.statusText = o.statusText || ''; this.headers = new Headers(o.headers); this.url = o.url || ''; this.type = o.type || 'default'; this.redirected = !!o.redirected; hide(this, P, { used: false, body: bodyOf(b, this.headers) }); } get ok() { return this.status >= 200 && this.status < 300; } clone() { const p = this[P]; if (p.used) throw new TypeError('body already used'); let b = p.body; if (b instanceof ReadableStream) [p.body, b] = b.tee(); const r = new Response(null, { status: this.status, statusText: this.statusText, headers: this.headers, url: this.url, type: this.type, redirected: this.redirected, [P]: 1 }); r[P].body = b; return r; } static json(d, o = {}) { const r = new Response(JSON.stringify(d), o); if (!(o.headers && new Headers(o.headers).has('content-type'))) r.headers.set('content-type', 'application/json'); return r; } static error() { return new Response(null, { status: 0, type: 'error', [P]: 1 }); } static redirect(u, s = 302) { return new Response(null, { status: s, headers: { location: u } }); } }
mixBody(Request); mixBody(Response); Object.assign(G, { Headers, Request, Response });
const flying = new Map();
const send = (q, body, done) => { const id = H.fetch(q.url, q.method, [...q.headers].flat(), body, q.mode, q.credentials, q.redirect || 'follow'); flying.set(id, done); return id; };
X.netDone = (id, ok, status, text, url, headers, body, opaque) => { const f = flying.get(id); flying.delete(id); if (!f) return; const h = []; if (ok) for (let i = 0; i < headers.length; i += 2) h.push([headers[i], headers[i + 1]]); f(ok ? { status, text, url, h, body, opaque } : null, text); };
hide(G, 'fetch', async function fetch(i, o) {
  const q = new Request(i, o), s = q.signal; if (s.aborted) throw s.reason;
  let body = q[P].body; if (body instanceof ReadableStream) body = await drain(body);
  if (q.url.startsWith('blob:')) { const b = blobs.get(q.url); if (!b) throw new TypeError('Failed to fetch'); return new Response(b, { url: q.url, headers: { 'content-type': b.type } }); }
  return new Promise((ok, no) => { const id = send(q, body, (r, e) => { if (!r) return no(new TypeError(`Failed to fetch${e ? ': ' + e : ''}`)); const x = new Response(null, { status: r.opaque ? 0 : r.status, statusText: r.text, headers: r.opaque ? [] : r.h, url: r.opaque ? '' : r.url, type: r.opaque ? 'opaque' : 'basic', redirected: r.url !== q.url, [P]: 1 }); x[P].body = r.opaque || [204, 205, 304].includes(r.status) ? null : r.body; ok(x); }); s.addEventListener('abort', () => { if (flying.delete(id)) { H.abortFetch(id); no(s.reason); } }, { once: true }); });
});
class XMLHttpRequestEventTarget extends EventTarget {} handlers(XMLHttpRequestEventTarget.prototype, ['load', 'loadend', 'loadstart', 'error', 'progress', 'abort', 'timeout']);
class XMLHttpRequest extends XMLHttpRequestEventTarget {
  constructor() { super(); hide(this, P, { h: new Headers(), st: 0, r: null, id: -1 }); this.responseType = ''; this.timeout = 0; this.withCredentials = false; hide(this, 'upload', new XMLHttpRequestEventTarget()); }
  get readyState() { return this[P].st; } get status() { const r = this[P].r; return r ? r.status : 0; } get statusText() { const r = this[P].r; return r ? r.text : ''; } get responseURL() { const r = this[P].r; return r ? r.url : ''; }
  set st(v) { this[P].st = v; fire(this, new Event('readystatechange')); }
  open(m, u, a = true) { const p = this[P]; p.m = String(m).toUpperCase(); p.u = H.url(String(u), null); if (!p.u) throw err('SyntaxError'); p.a = a !== false; p.h = new Headers(); p.r = null; this.st = 1; } setRequestHeader(k, v) { if (this[P].st !== 1) throw err('InvalidStateError'); this[P].h.append(k, v); } overrideMimeType() {}
  send(b) { const p = this[P]; if (p.st !== 1) throw err('InvalidStateError'); if (/^(GET|HEAD)$/.test(p.m)) b = null; const body = b instanceof Document ? joinB([b.documentElement.outerHTML]) : bodyOf(b, p.h), q = { url: p.u, method: p.m, headers: p.h, mode: 'cors', credentials: this.withCredentials ? 'include' : 'same-origin' };
    const end = (r, e) => { p.id = -1; p.r = r; if (r) { this.st = 2; this.st = 3; this.st = 4; const o = { loaded: r.body.byteLength, total: r.body.byteLength, lengthComputable: true }; fire(this, new ProgressEvent('progress', o)); fire(this, new ProgressEvent('load', o)); } else { this.st = 4; fire(this, new ProgressEvent(e === 'timeout' ? 'timeout' : 'error')); } fire(this, new ProgressEvent('loadend')); };
    if (!p.a) { const r = H.fetchSync(q.url, q.method, [...q.headers].flat(), body, q.credentials); if (!r) { p.st = 4; throw err('NetworkError', 'Failed to load'); } const h = []; for (let i = 0; i < r[3].length; i += 2) h.push([r[3][i], r[3][i + 1]]); return end({ status: r[0], text: r[1], url: r[2], h, body: r[4] }); }
    fire(this, new ProgressEvent('loadstart')); p.id = send(q, body, end); if (this.timeout) { const id = p.id; setTimeout(() => { if (p.id === id && flying.delete(id)) { H.abortFetch(id); end(null, 'timeout'); } }, this.timeout); } }
  abort() { const p = this[P]; if (p.id >= 0 && flying.delete(p.id)) { H.abortFetch(p.id); p.id = -1; this.st = 4; fire(this, new ProgressEvent('abort')); fire(this, new ProgressEvent('loadend')); } p.st = 0; }
  getResponseHeader(k) { const r = this[P].r; if (!r) return null; const h = r.h.filter(x => x[0].toLowerCase() === String(k).toLowerCase()); return h.length ? h.map(x => x[1]).join(', ') : null; } getAllResponseHeaders() { const r = this[P].r; return r ? r.h.map(([k, v]) => `${k.toLowerCase()}: ${v}\r\n`).join('') : ''; }
  get responseText() { const p = this[P]; return p.r ? (p.txt = p.r === p.tr ? p.txt : (p.tr = p.r, new TextDecoder().decode(p.r.body))) : ''; } get responseXML() { return this[P].r ? new DOMParser().parseFromString(this.responseText, 'text/xml') : null; }
  get response() { const r = this[P].r; switch (this.responseType) { case '': case 'text': return this.responseText; case 'json': try { return r && JSON.parse(this.responseText); } catch { return null; } case 'arraybuffer': return r && r.body; case 'blob': return r && new Blob([r.body], { type: this.getResponseHeader('content-type') || '' }); case 'document': return this.responseXML; } return null; }
}
for (const [i, k] of ['UNSENT', 'OPENED', 'HEADERS_RECEIVED', 'LOADING', 'DONE'].entries()) { XMLHttpRequest[k] = i; hide(XMLHttpRequest.prototype, k, i); }
handlers(XMLHttpRequest.prototype, ['readystatechange']); Object.assign(G, { XMLHttpRequest, XMLHttpRequestEventTarget });

// ---------- WebSocket, EventSource, messaging ----------
const socks = new Map();
class WebSocket extends EventTarget {
  constructor(u, pr) { super(); const url = (H.url(String(u), null) || '').replace(/^http/, 'ws'); if (!/^wss?:/.test(url)) throw err('SyntaxError', 'Invalid WebSocket URL'); hide(this, P, { st: 0, pr: '' }); this.url = url; this.binaryType = 'blob'; this.bufferedAmount = 0; this.extensions = ''; const id = this[P].id = H.wsOpen(url, pr === undefined ? [] : [].concat(pr).map(String)); socks.set(id, this); }
  get readyState() { return this[P].st; } get protocol() { return this[P].pr; } send(d) { if (this[P].st === 0) throw err('InvalidStateError'); if (this[P].st !== 1) return; if (typeof d === 'string') H.wsSend(this[P].id, d, null); else H.wsSend(this[P].id, null, d instanceof Blob ? d[P].b : joinB([d])); } close(c = 1000, r = '') { if (this[P].st > 1) return; this[P].st = 2; H.wsClose(this[P].id, c, String(r)); }
}
['CONNECTING', 'OPEN', 'CLOSING', 'CLOSED'].forEach((k, i) => { WebSocket[k] = i; hide(WebSocket.prototype, k, i); }); handlers(WebSocket.prototype, ['open', 'message', 'close', 'error']); G.WebSocket = WebSocket;
X.wsEvent = (id, k, d, code) => { const s = socks.get(id); if (!s) return; if (k === 'open') { s[P].st = 1; s[P].pr = d || ''; fire(s, new Event('open')); } else if (k === 'message') fire(s, new MessageEvent('message', { data: typeof d === 'string' ? d : s.binaryType === 'arraybuffer' ? d : new Blob([d]), origin: new URL(s.url).origin })); else { s[P].st = 3; socks.delete(id); if (k === 'error') fire(s, new Event('error')); fire(s, new CloseEvent('close', { code: code || 1006, reason: d || '', wasClean: k === 'close' })); } };
const clone = (v, m = new Map()) => { if (typeof v === 'function' || typeof v === 'symbol') throw err('DataCloneError', 'value could not be cloned'); if (v === null || typeof v !== 'object') return v; if (m.has(v)) return m.get(v); let r; const put = x => { m.set(v, x); return x; }; if (v instanceof Date) return put(new Date(+v)); if (v instanceof RegExp) return put(new RegExp(v.source, v.flags)); if (v instanceof Map) { r = put(new Map()); for (const [a, b] of v) r.set(clone(a, m), clone(b, m)); return r; } if (v instanceof Set) { r = put(new Set()); for (const a of v) r.add(clone(a, m)); return r; } if (v instanceof ArrayBuffer) return put(v.slice(0)); if (ArrayBuffer.isView(v)) return put(v instanceof DataView ? new DataView(v.buffer.slice(0), v.byteOffset, v.byteLength) : new v.constructor(v)); if (v instanceof Error) { r = put(new (G[v.name] || Error)(v.message)); return r; } if (v instanceof Blob || v instanceof ImageData || v instanceof MessagePort) return put(v); if (v instanceof Node) throw err('DataCloneError', 'Node could not be cloned'); if (v instanceof Boolean || v instanceof Number || v instanceof String) return put(Object(v.valueOf())); r = put(Array.isArray(v) ? new Array(v.length) : {}); for (const k of Object.keys(v)) r[k] = clone(v[k], m); return r; };
hides({ structuredClone: v => clone(v), postMessage: (d, o, t) => { const from = H.caller(); if (from !== me) return post(me, d, o, t, from); const want = o && typeof o === 'object' ? o.targetOrigin : o; if (want !== undefined && want !== '*' && want !== '/') { const u = H.urlParse(String(want), null); if (!u) throw err('SyntaxError', `Invalid target origin '${want}'`); if (new URL(want).origin !== H.key()) return; } const ports = Array.isArray(o) ? o : o && o.transfer || t || [], c = clone(d); setTimeout(() => fire(G, new MessageEvent('message', { data: c, origin: H.key(), source: G, ports: ports.filter(p => p instanceof MessagePort) })), 0); } });
// Values on their way to another document travel as text: no object is ever shared across origins.
const tag = v => Object.prototype.toString.call(v).slice(8, -1);
const pack = (v, ports) => {
  const seen = new Map(), put = v => {
    if (v === null || typeof v === 'boolean' || typeof v === 'string') return v;
    if (typeof v === 'number') return Number.isFinite(v) && !Object.is(v, -0) ? v : { n: Object.is(v, -0) ? '-0' : String(v) };
    if (v === undefined) return { u: 1 };
    if (typeof v === 'bigint') return { b: String(v) };
    if (typeof v !== 'object') throw err('DataCloneError', 'value could not be cloned');
    if (seen.has(v)) return { r: seen.get(v) };
    if (v instanceof MessagePort) { const i = ports.indexOf(v); if (i < 0) throw err('DataCloneError', 'A MessagePort could not be cloned because it was not transferred.'); return { p: i }; }
    if (winNo.has(v) || v instanceof Node || v === G) throw err('DataCloneError', 'object could not be cloned');
    seen.set(v, seen.size);
    const bytes = b => H.b64(new Uint8Array(b));
    switch (tag(v)) {
      case 'Date': return { d: +v };
      case 'RegExp': return { x: [v.source, v.flags] };
      case 'Map': return { m: [...v].map(([a, b]) => [put(a), put(b)]) };
      case 'Set': return { s: [...v].map(put) };
      case 'ArrayBuffer': return { a: bytes(v) };
      case 'Error': return { e: [String(v.name), String(v.message)] };
      case 'Boolean': case 'Number': case 'String': return { w: put(v.valueOf()) };
      case 'WeakMap': case 'WeakSet': case 'Promise': case 'Symbol': case 'WeakRef': throw err('DataCloneError', 'object could not be cloned');
    }
    if (ArrayBuffer.isView(v)) return { t: [tag(v), bytes(v.buffer.slice(v.byteOffset, v.byteOffset + v.byteLength))] };
    if (v instanceof Blob) throw err('DataCloneError', 'Blobs cannot be sent to another document yet');
    if (Array.isArray(v)) return { l: Array.from(v, put) };
    return { o: Object.keys(v).map(k => [k, put(v[k])]) };
  };
  const body = put(v);
  return JSON.stringify([body, ports.map(ship)]);
};
const VIEWS = { Uint8Array, Int8Array, Uint8ClampedArray, Uint16Array, Int16Array, Uint32Array, Int32Array, Float32Array, Float64Array, BigInt64Array, BigUint64Array, DataView };
const unpack = j => {
  const [body, sent] = JSON.parse(j), ports = sent.map(receive), all = [];
  const get = v => {
    if (v === null || typeof v !== 'object') return v;
    const keep = x => { all.push(x); return x; };
    if ('n' in v) return Number(v.n); if ('u' in v) return undefined; if ('b' in v) return BigInt(v.b); if ('r' in v) return all[v.r]; if ('p' in v) return ports[v.p];
    if ('d' in v) return keep(new Date(v.d)); if ('x' in v) return keep(new RegExp(...v.x)); if ('a' in v) return keep(H.atob(v.a)); if ('w' in v) return keep(Object(get(v.w)));
    if ('e' in v) { const E = { EvalError, RangeError, ReferenceError, SyntaxError, TypeError, URIError }[v.e[0]] || Error; return keep(new E(v.e[1])); }
    if ('t' in v) return keep(new (VIEWS[v.t[0]] || Uint8Array)(H.atob(v.t[1])));
    if ('m' in v) { const m = keep(new Map()); for (const [a, b] of v.m) m.set(get(a), get(b)); return m; }
    if ('s' in v) { const s = keep(new Set()); for (const a of v.s) s.add(get(a)); return s; }
    if ('l' in v) { const l = keep([]); for (const a of v.l) l.push(get(a)); return l; }
    const o = keep({}); for (const [k, a] of v.o) Object.defineProperty(o, k, { value: get(a), writable: true, enumerable: true, configurable: true }); return o;
  };
  return [get(body), ports];
};
const post = (no, d, o, t, from) => {
  const opt = o && typeof o === 'object' && !Array.isArray(o), want = opt ? o.targetOrigin === undefined ? '/' : String(o.targetOrigin) : Array.isArray(o) || o === undefined ? '/' : String(o);
  if (want !== '*' && want !== '/' && !H.urlParse(want, null)) throw err('SyntaxError', `Invalid target origin '${want}'`);
  const list = [...(opt ? o.transfer || [] : Array.isArray(o) ? o : t || [])].filter(p => p instanceof MessagePort);
  H.post(no, pack(d, list), want, from === undefined ? me : from);
};
X.mail = (j, origin, from) => { const [data, ports] = unpack(j); fire(G, new MessageEvent('message', { data, origin, source: winOf(from), ports })); };
// A port either points at its partner here (o) or, once one of the two has moved, at a channel (k) and the side (i) it is on.
const moved = new Map();
const settlePort = (p, k, i) => { p[P].o = null; p[P].k = k; p[P].i = i; moved.set(k + ':' + i, p); };
const ship = p => { const s = p[P]; if (s.k === undefined) { const k = H.chan(), o = s.o; if (o) settlePort(o, k, 1); s.k = k; s.i = 0; } moved.delete(s.k + ':' + s.i); const r = [s.k, s.i, s.q.map(d => pack(d, []))]; s.gone = true; s.o = null; return r; };
const receive = ([k, i, q]) => { const p = new MessagePort(); settlePort(p, k, i); H.portHome(k, i); p[P].q = q.map(j => unpack(j)[0]); return p; };
const take = (p, data, ports = []) => { if (p[P].on) fire(p, new MessageEvent('message', { data, ports })); else p[P].q.push(data); };
X.portMail = (k, i, j) => { const p = moved.get(k + ':' + i); if (p) take(p, ...unpack(j)); };
class MessagePort extends EventTarget { constructor() { super(); hide(this, P, { o: null, q: [], on: false }); } postMessage(d, t) { const s = this[P], list = [...(Array.isArray(t) ? t : t && t.transfer || [])].filter(p => p instanceof MessagePort); if (s.gone) return; if (s.k !== undefined) return H.portPost(s.k, 1 - s.i, pack(d, list)); const o = s.o; if (!o) return; const c = list.length ? unpack(pack(d, list)) : [clone(d), []]; setTimeout(() => o[P].k === undefined || !o[P].gone ? take(o, ...c) : 0, 0); } start() { if (this[P].on) return; this[P].on = true; for (const d of this[P].q.splice(0)) setTimeout(() => fire(this, new MessageEvent('message', { data: d })), 0); } close() { const s = this[P]; if (s.k !== undefined) { moved.delete(s.k + ':' + s.i); H.portEnd(s.k); } s.o = null; s.gone = true; } }
handlers(MessagePort.prototype, ['message', 'messageerror']); { const d = Object.getOwnPropertyDescriptor(MessagePort.prototype, 'onmessage'), s = d.set; d.set = function (f) { s.call(this, f); this.start(); }; Object.defineProperty(MessagePort.prototype, 'onmessage', d); }
G.MessagePort = MessagePort; G.MessageChannel = class MessageChannel { constructor() { this.port1 = new MessagePort(); this.port2 = new MessagePort(); this.port1[P].o = this.port2; this.port2[P].o = this.port1; } };
const chans = new Map(); G.BroadcastChannel = class BroadcastChannel extends EventTarget { constructor(n) { super(); this.name = n; (chans.get(n) || chans.set(n, new Set()).get(n)).add(this); } postMessage(d) { const c = clone(d); for (const o of chans.get(this.name)) if (o !== this) setTimeout(() => fire(o, new MessageEvent('message', { data: c })), 0); } close() { chans.get(this.name).delete(this); } }; handlers(G.BroadcastChannel.prototype, ['message']);
G.EventSource = class EventSource extends EventTarget { constructor(u) { super(); this.url = H.url(String(u), null); this.readyState = 0; this.go(); } async go() { try { const r = await fetch(this.url, { headers: { accept: 'text/event-stream' } }); this.readyState = 1; fire(this, new Event('open')); let ev = 'message', d = []; for (const l of (await r.text()).split(/\r?\n/)) { if (l === '') { if (d.length) fire(this, new MessageEvent(ev, { data: d.join('\n') })); ev = 'message'; d = []; } else if (l.startsWith('data:')) d.push(l.slice(5).replace(/^ /, '')); else if (l.startsWith('event:')) ev = l.slice(6).trim(); } if (this.readyState !== 2) { this.readyState = 0; setTimeout(() => this.readyState !== 2 && this.go(), 3000); } } catch { fire(this, new Event('error')); } } close() { this.readyState = 2; } }; handlers(G.EventSource.prototype, ['open', 'message', 'error']);

// ---------- storage, location, history ----------
class Storage { getItem(k) { return H.store(this[P], 0, String(k), null); } setItem(k, v) { if (H.store(this[P], 1, String(k), String(v)) === '!') throw err('QuotaExceededError'); } removeItem(k) { H.store(this[P], 2, String(k), null); } clear() { H.store(this[P], 3, '', null); } key(i) { const k = H.storeKeys(this[P])[i]; return k === undefined ? null : k; } get length() { return H.storeKeys(this[P]).length; } }
const storage = s => { const t = Object.create(Storage.prototype); hide(t, P, s); return new Proxy(t, { get(o, k) { if (typeof k !== 'string' || k in Storage.prototype) { const v = Reflect.get(o, k, o); return typeof v === 'function' ? v.bind(o) : v; } const v = o.getItem(k); return v === null ? undefined : v; }, set(o, k, v) { o.setItem(k, v); return true; }, has(o, k) { return k in Storage.prototype || o.getItem(k) !== null; }, deleteProperty(o, k) { o.removeItem(k); return true; }, ownKeys() { return H.storeKeys(s); }, getOwnPropertyDescriptor(o, k) { const v = typeof k === 'string' ? o.getItem(k) : null; return v === null ? undefined : { value: v, enumerable: true, configurable: true, writable: true }; } }); };
G.Storage = Storage; for (const [k, s] of [['localStorage', false], ['sessionStorage', true]]) { const v = storage(s); Object.defineProperty(G, k, { get: () => v, configurable: true, enumerable: true }); }
class Location { get href() { return H.docUrl(); } set href(u) { this.go(u, false); } go(u, r) { const x = H.url(String(u), null); if (!x) throw err('SyntaxError', 'Invalid URL'); H.navigate(x, r); } assign(u) { this.go(u, false); } replace(u) { this.go(u, true); } reload() { H.reload(); } toString() { return this.href; } get ancestorOrigins() { return []; } }
URLK.slice(1).forEach(k => Object.defineProperty(Location.prototype, k, { enumerable: true, configurable: true, get() { return new URL(H.docUrl())[k]; }, set(v) { if (k === 'origin') return; const u = new URL(H.docUrl()); u[k] = v; if (u.href !== H.docUrl() || k === 'hash') this.go(u.href, false); } }));
const loc = Object.create(Location.prototype); Object.defineProperty(G, 'location', { get: () => loc, set: v => { loc.href = v; }, enumerable: true }); G.Location = Location;
let state = null; class History { get state() { return state; } get length() { return H.histLen(); } get scrollRestoration() { return 'auto'; } set scrollRestoration(_) {} set(s, u, r) { const x = u == null ? H.docUrl() : H.url(String(u), null); if (!x || new URL(x).origin !== location.origin) throw err('SecurityError', 'A history state object with that URL cannot be created'); state = clone(s === undefined ? null : s); let j = 'null'; try { j = JSON.stringify(state) || 'null'; } catch {} H.pushState(x, j, r); } pushState(s, _, u) { this.set(s, u, false); } replaceState(s, _, u) { this.set(s, u, true); } go(n = 0) { n ? H.histGo(n) : H.reload(); } back() { H.histGo(-1); } forward() { H.histGo(1); } }
G.History = History; Object.defineProperty(G, 'history', { value: Object.create(History.prototype), enumerable: true });
X.popState = (j, old, now, pop) => { if (pop) { state = JSON.parse(j); fire(G, new PopStateEvent('popstate', { state })); } if (old.split('#')[0] === now.split('#')[0] && old !== now) fire(G, new HashChangeEvent('hashchange', { oldURL: old, newURL: now })); };

// ---------- window ----------
const vp = i => ({ get: () => H.viewport()[i], set(v) { Object.defineProperty(G, this, { value: v }); }, configurable: true, enumerable: true });
const ro = (k, g) => Object.defineProperty(G, k, { get: g, set(v) { Object.defineProperty(G, k, { value: v, writable: true, configurable: true, enumerable: true }); }, configurable: true, enumerable: true });
for (const [k, i] of Object.entries({ innerWidth: 0, innerHeight: 1, outerWidth: 0, outerHeight: 1, scrollX: 2, scrollY: 3, pageXOffset: 2, pageYOffset: 3, devicePixelRatio: 4 })) ro(k, () => H.viewport()[i]); for (const k of ['screenX', 'screenY', 'screenLeft', 'screenTop']) ro(k, () => 0);
G.screen = { get width() { return H.viewport()[0]; }, get height() { return H.viewport()[1]; }, get availWidth() { return H.viewport()[0]; }, get availHeight() { return H.viewport()[1]; }, colorDepth: 24, pixelDepth: 24, orientation: { type: 'landscape-primary', angle: 0, addEventListener() {}, removeEventListener() {} } };
const scr = rel => (x, y) => { if (x && typeof x === 'object') { y = x.top; x = x.left; } const v = H.viewport(); H.scrollTo(rel ? v[2] + (+x || 0) : x == null ? v[2] : +x || 0, rel ? v[3] + (+y || 0) : y == null ? v[3] : +y || 0); };
hides({ scrollTo: scr(false), scroll: scr(false), scrollBy: scr(true), alert: m => { H.dialog(0, m === undefined ? '' : String(m), ''); }, confirm: m => H.dialog(1, String(m === undefined ? '' : m), '') !== null, prompt: (m, d = '') => H.dialog(2, String(m === undefined ? '' : m), String(d)), open: (u = 'about:blank', t = '_blank') => { const x = u === '' ? 'about:blank' : H.url(String(u), null); if (!x) throw err('SyntaxError', `Unable to open '${u}'`); { if (t === '_self') H.navigate(x, false); else if (t === '_top') H.steer(H.topNo(), x, false); else if (t === '_parent') H.steer(H.parentNo(me), x, false); else { H.open(x); return { closed: false, opener: null, location: { href: x }, close() { this.closed = true; }, focus() {}, blur() {}, postMessage() {} }; } } return t === '_self' ? G : null; }, close: () => H.close(), stop() {}, focus() {}, blur() {}, print() {}, moveTo() {}, resizeTo() {}, moveBy() {}, resizeBy() {}, find: () => false });
class MediaQueryList extends EventTarget { get media() { return this[P].q; } get matches() { return H.media(this[P].q); } addListener(f) { this.addEventListener('change', f); } removeListener(f) { this.removeEventListener('change', f); } } handlers(MediaQueryList.prototype, ['change']); const mqls = [];
G.MediaQueryList = MediaQueryList; hide(G, 'matchMedia', q => { const m = Object.create(MediaQueryList.prototype); hide(m, P, { q: String(q) }); m[P].last = m.matches; mqls.push(new WeakRef(m)); return m; });
X.media = () => { for (const r of mqls) { const m = r.deref(); if (!m) continue; const v = m.matches; if (v !== m[P].last) { m[P].last = v; fire(m, new MediaQueryListEvent('change', { matches: v, media: m.media })); } } };
class Navigator {} for (const [k, v] of Object.entries({ userAgent: H.ua(), appVersion: H.ua().slice(8), appName: 'Netscape', appCodeName: 'Mozilla', product: 'Gecko', productSub: '20030107', platform: 'Win32', vendor: '', vendorSub: '', language: H.lang(), languages: Object.freeze([H.lang(), 'en']), onLine: true, cookieEnabled: true, doNotTrack: '1', globalPrivacyControl: true, hardwareConcurrency: 4, deviceMemory: 4, maxTouchPoints: 0, webdriver: false, pdfViewerEnabled: false, plugins: Object.assign([], { item: () => null, namedItem: () => null, refresh() {} }), mimeTypes: Object.assign([], { item: () => null, namedItem: () => null }) })) Object.defineProperty(Navigator.prototype, k, { get: () => v, enumerable: true, configurable: true });
Object.assign(Navigator.prototype, { javaEnabled: () => false, sendBeacon: (u, b) => { if (!/^https?:/.test(H.url(String(u), null) || '')) throw new TypeError('sendBeacon: invalid URL'); fetch(u, { method: 'POST', body: b, credentials: 'include', mode: 'no-cors' }).catch(() => {}); return true; }, vibrate: () => false, registerProtocolHandler() {}, clipboard: { writeText: async t => { H.clip(String(t)); }, readText: () => Promise.reject(err('NotAllowedError')), write: () => Promise.reject(err('NotAllowedError')) }, permissions: { query: async d => ({ name: d.name, state: 'denied', onchange: null, addEventListener() {} }) }, storage: { estimate: async () => ({ usage: 0, quota: 5 << 20 }), persist: async () => false, persisted: async () => false }, geolocation: { getCurrentPosition: (_, e) => e && setTimeout(() => e({ code: 1, message: 'denied' }), 0), watchPosition: () => 0, clearWatch() {} } });
G.Navigator = Navigator; Object.defineProperty(G, 'navigator', { value: Object.create(Navigator.prototype), enumerable: true });

// ---------- crypto ----------
class SubtleCrypto { async digest(a, d) { const n = (typeof a === 'string' ? a : a.name).toUpperCase(), r = H.digest(n, joinB([d])); if (!r) throw err('NotSupportedError', n); return r; } }
const hexb = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, '0'));
class Crypto { get subtle() { return subtle; } getRandomValues(a) { if (!ArrayBuffer.isView(a) || a instanceof Float32Array || a instanceof Float64Array) throw err('TypeMismatchError'); if (a.byteLength > 65536) throw err('QuotaExceededError'); bytes(a).set(new Uint8Array(H.random(a.byteLength))); return a; } randomUUID() { const b = new Uint8Array(H.random(16)); b[6] = b[6] & 15 | 64; b[8] = b[8] & 63 | 128; const h = Array.from(b, x => hexb[x]).join(''); return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`; } }
const subtle = Object.create(SubtleCrypto.prototype); G.Crypto = Crypto; G.SubtleCrypto = SubtleCrypto; Object.defineProperty(G, 'crypto', { value: Object.create(Crypto.prototype), enumerable: true });

// ---------- observers ----------
const watch = new Set();
class ResizeObserver { constructor(f) { hide(this, P, { f, m: new Map() }); } observe(e) { this[P].m.set(e, null); watch.add(this); H.wantFrame(); } unobserve(e) { this[P].m.delete(e); } disconnect() { this[P].m.clear(); watch.delete(this); } }
class IntersectionObserver { constructor(f, o = {}) { hide(this, P, { f, m: new Map() }); this.root = o.root || null; this.rootMargin = o.rootMargin || '0px 0px 0px 0px'; this.thresholds = [].concat(o.threshold === undefined ? 0 : o.threshold); const v = this.rootMargin.trim().split(/\s+/); hide(this, 'mg', [0, 1, 2, 3].map(i => v[i] || v[i - 2] || v[0])); } observe(e) { this[P].m.set(e, -2); watch.add(this); H.wantFrame(); } unobserve(e) { this[P].m.delete(e); } disconnect() { this[P].m.clear(); watch.delete(this); } takeRecords() { return []; } }
Object.assign(G, { ResizeObserver, IntersectionObserver, IntersectionObserverEntry: class {}, ResizeObserverEntry: class {} });
const observe = () => { let more = false; for (const o of [...watch]) { const p = o[P], rec = []; for (const [e, last] of p.m) { const r = e.getBoundingClientRect();
  if (o instanceof ResizeObserver) { const c = e.clientWidth !== undefined && e instanceof HTMLElement ? H.contentRect(e[X.I]) : [0, 0, r.width, r.height], k = `${c[2]}x${c[3]}`; if (k !== last) { p.m.set(e, k); const s = [{ inlineSize: c[2], blockSize: c[3] }], b = [{ inlineSize: r.width, blockSize: r.height }]; rec.push({ target: e, contentRect: new DOMRectReadOnly(c[0], c[1], c[2], c[3]), contentBoxSize: s, borderBoxSize: b, devicePixelContentBoxSize: s }); } }
  else { const v = H.viewport(), rt = o.root && o.root.getBoundingClientRect ? o.root.getBoundingClientRect() : new DOMRectReadOnly(0, 0, v[0], v[1]), g = o.mg.map((m, i) => m.endsWith('%') ? parseFloat(m) / 100 * (i % 2 ? rt.width : rt.height) : parseFloat(m) || 0), x0 = Math.max(r.left, rt.left - g[3]), y0 = Math.max(r.top, rt.top - g[0]), x1 = Math.min(r.right, rt.right + g[1]), y1 = Math.min(r.bottom, rt.bottom + g[2]), vis = e.isConnected && x1 >= x0 && y1 >= y0 && H.rect(e[X.I])[4] === 1, a = r.width * r.height, q = vis ? a ? Math.max(0, x1 - x0) * Math.max(0, y1 - y0) / a : 1 : 0; let step = -1; if (vis) { step = 0; o.thresholds.forEach((t, i) => { if (q >= t) step = i + 1; }); } if (step !== last) { p.m.set(e, step); if (last !== -2 || true) rec.push({ target: e, isIntersecting: vis && (step > 0 || o.thresholds[0] === 0), intersectionRatio: q, boundingClientRect: r, rootBounds: rt, intersectionRect: vis ? new DOMRectReadOnly(x0, y0, x1 - x0, y1 - y0) : new DOMRectReadOnly(), time: performance.now() }); } } }
  if (rec.length) { more = true; try { p.f.call(o, rec, o); } catch (e) { report(e); } } } return more; };
X.frame = t => { const f = raf; raf = new Map(); cancelled.clear(); for (const [id, g] of f) if (!cancelled.has(id)) try { g(t); } catch (e) { report(e); } if (watch.size) { H.settle(); observe(); } return raf.size > 0; };
X.watching = () => watch.size > 0;
X.timer = id => { const t = timers.get(id); if (!t) return; if (!t.rep) timers.delete(id); nest = t.n; try { t.f.apply(G, t.a); } catch (e) { report(e); } nest = 0; if (t.rep && timers.has(id)) { t.n = Math.min(t.n + 1, 9); H.retimer(id, t.n > 5 ? Math.max(4, t.ms) : t.ms); } };
X.rejected = (p, r) => { const e = new PromiseRejectionEvent('unhandledrejection', { promise: p, reason: r, cancelable: true }); if (fire(G, e)) H.log(3, 'Uncaught (in promise) ' + show(r)); };
X.show = v => show(v).toWellFormed();

// ---------- wallet (EIP-1193 provider, EIP-6963 discovery) ----------
if (H.hasWallet()) {
  const calls = new Map(); let accounts = [], chain = null;
  const rpcErr = (c, m, d) => { const e = new Error(m); e.code = c; if (d !== undefined) e.data = d; return e; };
  const em = new Map(), emit = (n, ...a) => { for (const f of [...(em.get(n) || [])]) try { f(...a); } catch (e) { report(e); } };
  const eth = { isPetrel: true, isMetaMask: false, get selectedAddress() { return accounts[0] || null; }, get chainId() { return chain; }, get networkVersion() { return chain && String(parseInt(chain)); }, isConnected: () => true,
    request(q) { if (!q || typeof q.method !== 'string') return Promise.reject(rpcErr(-32602, 'method required')); return new Promise((ok, no) => { const id = H.rpc(q.method, JSON.stringify(q.params === undefined ? [] : q.params)); calls.set(id, { ok, no }); }); },
    enable() { return eth.request({ method: 'eth_requestAccounts' }); }, send(m, p) { if (typeof m === 'object') return eth.sendAsync(m, p); return eth.request({ method: m, params: p }); }, sendAsync(q, cb) { eth.request(q).then(r => cb(null, { id: q.id, jsonrpc: '2.0', result: r }), e => cb(e)); },
    on(n, f) { em.set(n, [...(em.get(n) || []), f]); return eth; }, removeListener(n, f) { em.set(n, (em.get(n) || []).filter(x => x !== f)); return eth; } };
  eth.addListener = eth.on; eth.off = eth.removeListener; eth.once = (n, f) => { const g = (...a) => { eth.off(n, g); f(...a); }; return eth.on(n, g); };
  X.rpcDone = (id, ok, j) => { const c = calls.get(id); calls.delete(id); if (!c) return; const v = JSON.parse(j); if (ok) c.ok(v); else c.no(rpcErr(v.code, v.message, v.data)); };
  X.walletEvent = (n, j) => { const v = JSON.parse(j); if (n === 'accountsChanged') accounts = v; if (n === 'chainChanged') chain = v; emit(n, v); };
  Object.defineProperty(G, 'ethereum', { value: eth, writable: true, configurable: true, enumerable: true });
  const info = Object.freeze({ uuid: '7a1d6f5e-3c0b-4b57-9f0e-9e1c5a2d8b41', name: 'Petrel', icon: 'data:image/svg+xml,%3Csvg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"%3E%3Crect width="32" height="32" rx="8" fill="%230d3b4a"/%3E%3Cpath d="M4 18q7-9 12-2q5-7 12 2q-7-4-12 3q-5-7-12-3" fill="%23fff"/%3E%3C/svg%3E', rdns: 'app.petrel.wallet' });
  const announce = () => fire(G, new CustomEvent('eip6963:announceProvider', { detail: Object.freeze({ info, provider: eth }) }));
  G.addEventListener('eip6963:requestProvider', announce); X.announce = () => { announce(); fire(G, new Event('ethereum#initialized')); };
}

// ---------- WebAssembly ----------
if (H.wasm) {
  const W = H.wasm, WA = {}, tag = (o, n) => Object.defineProperty(o, Symbol.toStringTag, { value: n, configurable: true });
  const mkErr = n => { const E = { [n]: function (m, o) { const e = Reflect.construct(Error, m === undefined ? [] : [m, ...(o === undefined ? [] : [o])], new.target || E); return e; } }[n]; Object.setPrototypeOf(E, Error); E.prototype = Object.create(Error.prototype); Object.defineProperty(E, 'prototype', { writable: false }); hide(E.prototype, 'constructor', E); hide(E.prototype, 'name', n); hide(E.prototype, 'message', ''); Object.defineProperty(E, 'length', { value: 1 }); return E; };
  const CompileError = mkErr('CompileError'), LinkError = mkErr('LinkError'), RuntimeError = mkErr('RuntimeError');
  const src = b => { if (!(b instanceof ArrayBuffer || ArrayBuffer.isView(b) || G.SharedArrayBuffer && b instanceof G.SharedArrayBuffer)) throw new TypeError('WebAssembly: argument must be a buffer source'); return joinB([b]); };
  const isObj = o => typeof o === 'object' && o !== null || typeof o === 'function';
  const u32 = (v, w) => { const n = Number(v); if (!Number.isFinite(n) || Math.trunc(n) < 0 || Math.trunc(n) > 0xFFFFFFFF) throw new TypeError(`WebAssembly: ${w} must be an unsigned 32-bit number`); return Math.trunc(n); };
  const limits = (d, w) => { if (!isObj(d)) throw new TypeError(`WebAssembly.${w}(): argument 0 must be a descriptor`); let max = d.maximum; if (max !== undefined) max = u32(max, 'maximum'); let min = d.initial; if (min === undefined) throw new TypeError(`WebAssembly.${w}(): property 'initial' is required`); min = u32(min, 'initial'); if (max !== undefined && max < min) throw new RangeError('maximum is smaller than initial'); return [min, max === undefined ? -1 : max]; };
  const self = (o, C) => { if (!isObj(o) || !Object.hasOwn(o, P) || !(o instanceof C)) throw new TypeError(`receiver is not a WebAssembly.${C.name}`); return o[P]; };
  const need = (a, n) => { if (a.length < n) throw new TypeError(`${n} argument${n > 1 ? 's' : ''} required`); };
  const fnOf = new Map(), idOf = new WeakMap(); let pending = null; // error thrown by an imported function
  const call = f => { try { return f(); } catch (e) { if (pending) { const p = pending; pending = null; throw p.e; } if (e instanceof TypeError) throw e; if (/stack|recursion/i.test(e.message)) throw new RangeError('Maximum call stack size exceeded'); throw new RuntimeError(e.message); } };
  const fn = (id, np) => { let f = fnOf.get(id); if (f) return f; f = { f: (...a) => { const r = call(() => W.call(id, a)); return r.length === 0 ? undefined : r.length === 1 ? r[0] : r; } }.f; Object.defineProperty(f, 'name', { value: W.fnName(id), configurable: true }); Object.defineProperty(f, 'length', { value: np, configurable: true }); fnOf.set(id, f); idOf.set(f, id); return f; };
  W.hooks(fn, f => idOf.has(f) ? idOf.get(f) : -1);
  X.wasmImport = (f, a, n) => { try { const r = f.apply(undefined, a); if (n < 2) return r; if (!isObj(r) || typeof r[Symbol.iterator] !== 'function') throw new TypeError('multiple return values must be iterable'); const l = [...r]; if (l.length !== n) throw new TypeError('wrong number of return values'); return l; } catch (e) { pending = { e }; throw e; } };
  X.wasmFail = e => { pending = { e }; };
  class Module {
    constructor(b) { need(arguments, 1); b = src(b); try { hide(this, P, W.compile(b)); } catch (e) { throw new CompileError(e.message); } }
    static exports(m) { need(arguments, 1); return W.exports(self(m, Module)).map(([name, kind]) => ({ name, kind })); }
    static imports(m) { need(arguments, 1); return W.imports(self(m, Module)).map(([module, name, kind]) => ({ module, name, kind })); }
    static customSections(m, n) { need(arguments, 2); const id = self(m, Module); if (n === undefined) throw new TypeError('section name required'); return W.custom(id, String(n)); }
  }
  const mk = (C, id) => { const o = Object.create(C.prototype); hide(o, P, id); return o; }, seen = new Map();
  const ext = ([, kind, id, np]) => { if (kind === 'function') return fn(id, np); let o = seen.get(id); if (!o) seen.set(id, o = mk({ memory: Memory, table: Table, global: Global }[kind], id)); return o; };
  class Memory {
    constructor(d) { need(arguments, 1); const [a, b] = limits(d, 'Memory'); if (a > 65536 || b > 65536) throw new RangeError('WebAssembly.Memory(): too many pages'); hide(this, P, W.memNew(a, b)); seen.set(this[P], this); }
    get buffer() { return W.memBuf(self(this, Memory)); }
    grow(n) { const id = self(this, Memory); need(arguments, 1); const r = W.memGrow(id, u32(n, 'delta')); if (r < 0) throw new RangeError('WebAssembly.Memory.grow(): Maximum memory size exceeded'); return r; }
  }
  const dflt = (t, a, i) => a.length > i ? a[i] : W.tabRef(t) ? undefined : null;
  class Table {
    constructor(d, v) { need(arguments, 1); if (!isObj(d)) throw new TypeError('WebAssembly.Table(): argument 0 must be a descriptor'); const el = String(d.element); if (el !== 'anyfunc' && el !== 'externref') throw new TypeError("WebAssembly.Table(): 'element' must be a reference type"); const [a, b] = limits(d, 'Table'); if (a > 10000000) throw new RangeError('table too large'); const id = W.tabNew(el, a, b); if (v !== undefined || el === 'externref') { W.tabCheck(id, v); W.tabFill(id, 0, a, v); } hide(this, P, id); seen.set(id, this); }
    get length() { return W.tabLen(self(this, Table)); }
    get(i) { const id = self(this, Table); need(arguments, 1); i = u32(i, 'index'); if (i >= W.tabLen(id)) throw new RangeError('invalid table index'); return W.tabGet(id, i); }
    set(i, v) { const id = self(this, Table); need(arguments, 1); i = u32(i, 'index'); v = dflt(id, arguments, 1); W.tabCheck(id, v); if (i >= W.tabLen(id)) throw new RangeError('invalid table index'); W.tabFill(id, i, 1, v); }
    grow(n, v) { const id = self(this, Table); need(arguments, 1); n = u32(n, 'delta'); v = dflt(id, arguments, 1); W.tabCheck(id, v); const r = W.tabGrow(id, n); if (r < 0) throw new RangeError('failed to grow table'); if (n && v !== null) W.tabFill(id, r, n, v); return r; }
  }
  class Global {
    constructor(d, v) { need(arguments, 1); if (!isObj(d)) throw new TypeError('WebAssembly.Global(): argument 0 must be a descriptor'); const m = !!d.mutable, t = String(d.value); if (!/^(i32|i64|f32|f64|externref|anyfunc)$/.test(t)) throw new TypeError("WebAssembly.Global(): 'value' must be a WebAssembly type"); if (v === undefined && (t !== 'externref' || arguments.length < 2)) v = t === 'i64' ? 0n : t === 'anyfunc' ? null : t === 'externref' ? undefined : 0; hide(this, P, W.globNew(t, m, v)); seen.set(this[P], this); }
    get value() { return W.globGet(self(this, Global)); }
    set value(v) { const id = self(this, Global); if (!W.globSet(id, v)) throw new TypeError('global is immutable'); }
    valueOf() { return W.globGet(self(this, Global)); }
  }
  const imports = (m, im) => {
    if (im !== undefined && !isObj(im)) throw new TypeError('WebAssembly.Instance(): Imports argument must be an object');
    const l = W.imports(m[P]);
    if (l.length && im === undefined) throw new TypeError('WebAssembly.Instance(): Imports argument must be present and must be an object');
    return l.map(([module, name, kind, ty]) => {
      const o = im[module], at = `Import "${module}" "${name}"`;
      if (!isObj(o)) throw new TypeError(`${at}: module is not an object`);
      const v = o[name], bad = () => { throw new LinkError(`${at}: ${kind} expected`); };
      if (kind === 'function') { if (typeof v !== 'function') bad(); return idOf.has(v) ? idOf.get(v) : v; }
      if (kind === 'global' && !(v instanceof Global)) { if (/^mut/.test(ty)) bad(); if (ty === 'i64' ? typeof v !== 'bigint' : /^[if]/.test(ty) ? typeof v !== 'number' : ty === 'funcref' && v !== null && !idOf.has(v)) bad(); return [v]; }
      const C = { memory: Memory, table: Table, global: Global }[kind];
      if (!(v instanceof C)) bad(); return v[P];
    });
  };
  const start = (o, m, a) => { let id; try { id = W.instantiate(m[P], a); } catch (e) { if (pending) { const p = pending; pending = null; throw p.e; } throw /^link:/.test(e.message) ? new LinkError(e.message.slice(5)) : new RuntimeError(e.message); } const ex = Object.create(null); for (const x of W.instExports(id)) ex[x[0]] = ext(x); hide(o, P, Object.freeze(ex)); return o; };
  class Instance { constructor(m, im) { need(arguments, 1); self(m, Module); start(this, m, imports(m, im)); } get exports() { return self(this, Instance); } }
  const later = () => new Promise(r => queueMicrotask(r));
  const inst = async (m, im) => { const a = imports(m, im); await later(); return start(Object.create(Instance.prototype), m, a); };
  const resp = async r => { r = await r; if (!(r instanceof G.Response)) throw new TypeError('expected a Response'); if ((r.headers.get('content-type') || '').trim().toLowerCase() !== 'application/wasm') throw new TypeError("Incorrect response MIME type. Expected 'application/wasm'."); if (!r.ok) throw new TypeError('HTTP status code is not ok'); return new Module(await r.arrayBuffer()); };
  const fns = {
    validate(b) { need(arguments, 1); return W.validate(src(b)); },
    async compile(b) { need(arguments, 1); b = src(b).slice(); await later(); return new Module(b); },
    async instantiate(b, im) { need(arguments, 1); if (b instanceof Module) return inst(b, im); b = src(b).slice(); if (im !== undefined && !isObj(im)) throw new TypeError('imports must be an object'); await later(); const module = new Module(b); return { module, instance: await inst(module, im) }; },
    async compileStreaming(r) { need(arguments, 1); return resp(r); },
    async instantiateStreaming(r, im) { need(arguments, 1); if (im !== undefined && !isObj(im)) throw new TypeError('imports must be an object'); const module = await resp(r); return { module, instance: await inst(module, im) }; },
  };
  for (const [k, f] of Object.entries(fns)) { Object.defineProperty(f, 'length', { value: 1, configurable: true }); WA[k] = f; }
  for (const C of [Module, Instance, Memory, Table, Global]) {
    tag(C.prototype, 'WebAssembly.' + C.name); hide(WA, C.name, C);
    for (const o of [C, C.prototype]) for (const k of Object.getOwnPropertyNames(o)) { if (/^(constructor|prototype|name|length)$/.test(k) && !(o === Table.prototype && k === 'length')) continue; Object.defineProperty(o, k, { enumerable: true }); }
  }
  Object.defineProperty(Table.prototype.set, 'length', { value: 1 }); Object.defineProperty(Table.prototype.grow, 'length', { value: 1 });
  for (const E of [CompileError, LinkError, RuntimeError]) hide(WA, E.name, E);
  tag(WA, 'WebAssembly'); hide(G, 'WebAssembly', WA);
}
})
