// Media elements, Media Source Extensions and what goes with them. Playing itself is native.
(function (H, G, X) {
'use strict';
const { fire, report, hide, err, handlers, def, wrap, I, P } = X;
const Media = G.HTMLMediaElement, Video = G.HTMLVideoElement;
const later = f => G.setTimeout(() => { try { f(); } catch (e) { report(e); } }, 0);
const S = Symbol('media'), active = new Set();
const consts = (C, o) => { for (const [k, v] of Object.entries(o)) for (const t of [C, C.prototype]) Object.defineProperty(t, k, { value: v, enumerable: true }); };

class TimeRanges {
  constructor(v = []) { hide(this, P, v); }
  get length() { return this[P].length / 2; }
  at(i, k) { i = i >>> 0; if (i >= this.length) throw err('IndexSizeError'); return this[P][i * 2 + k]; }
  start(i) { if (!arguments.length) throw new TypeError('index required'); return this.at(i, 0); }
  end(i) { if (!arguments.length) throw new TypeError('index required'); return this.at(i, 1); }
  get [Symbol.toStringTag]() { return 'TimeRanges'; }
}
hide(G, 'TimeRanges', TimeRanges);
class MediaError { constructor(c, m = '') { hide(this, P, [c, m]); } get code() { return this[P][0]; } get message() { return this[P][1]; } get [Symbol.toStringTag]() { return 'MediaError'; } }
consts(MediaError, { MEDIA_ERR_ABORTED: 1, MEDIA_ERR_NETWORK: 2, MEDIA_ERR_DECODE: 3, MEDIA_ERR_SRC_NOT_SUPPORTED: 4 });
hide(G, 'MediaError', MediaError);

// ---------- what can be played ----------
const [h264, aac] = H.mDecoders();
const parseType = t => { const m = /^\s*([^\s;]+)\s*(;.*)?$/.exec(String(t)); if (!m) return null; const c = /;\s*codecs\s*=\s*("([^"]*)"|[^\s;]+)/i.exec(m[2] || ''); return { type: m[1].toLowerCase(), codecs: c ? (c[2] !== undefined ? c[2] : c[1]).split(',').map(s => s.trim()).filter(Boolean) : null }; };
const codecOk = c => {
  const v = /^avc[13]\.([0-9a-f]{2})[0-9a-f]{2}([0-9a-f]{2})$/i.exec(c);
  if (v) return h264 && [66, 77, 88, 100].includes(parseInt(v[1], 16)) && parseInt(v[2], 16) <= 52;
  return aac && /^mp4a\.40\.(0?2|0?5|29)$/i.test(c);
};
const mp4 = /^(video\/(mp4|x-m4v)|audio\/(mp4|x-m4a))$/;
const canPlay = s => {
  const t = parseType(s); if (!t) return '';
  if (mp4.test(t.type)) return !h264 && !aac ? '' : !t.codecs ? 'maybe' : t.codecs.length && t.codecs.every(c => (codecOk(c) || c === 'mp3' || c === 'mp4a.6B') && !(t.type.startsWith('audio') && c.startsWith('avc'))) ? 'probably' : '';
  if (/^audio\/(mpeg|mp3)$/.test(t.type)) return !aac ? '' : !t.codecs ? 'probably' : t.codecs.every(c => c === 'mp3') ? 'probably' : '';
  if (/^audio\/(wav|x-wav|wave)$/.test(t.type)) return !aac ? '' : !t.codecs ? 'maybe' : t.codecs.every(c => c === '1') ? 'probably' : '';
  if (/^audio\/(aac|flac|x-flac)$/.test(t.type)) return aac && !t.codecs ? 'maybe' : '';
  return '';
};
const mseOk = s => { const t = parseType(s); return !!t && mp4.test(t.type) && (!t.codecs ? h264 && aac : t.codecs.length > 0 && t.codecs.every(codecOk)) && !(t.type.startsWith('audio') && (t.codecs || []).some(c => c.startsWith('avc'))); };

// ---------- text tracks: kept for script, not drawn ----------
class TextTrackCueList extends Array { getCueById(i) { return this.find(c => c.id === i) || null; } }
class TextTrackCue extends G.EventTarget { constructor(a, b, t) { super(); Object.assign(this, { id: '', startTime: +a, endTime: +b, pauseOnExit: false, track: null, text: String(t) }); } }
class VTTCue extends TextTrackCue { constructor(a, b, t) { super(a, b, t); Object.assign(this, { vertical: '', snapToLines: true, line: 'auto', lineAlign: 'start', position: 'auto', positionAlign: 'auto', size: 100, align: 'center', region: null }); } getCueAsHTML() { const f = document.createDocumentFragment(); f.append(this.text.replace(/<[^>]*>/g, '')); return f; } }
handlers(TextTrackCue.prototype, ['enter', 'exit']);
class TextTrack extends G.EventTarget { constructor(k, l, g) { super(); hide(this, P, { mode: 'hidden', cues: new TextTrackCueList() }); Object.assign(this, { kind: k, label: l, language: g, id: '', inBandMetadataTrackDispatchType: '' }); } get mode() { return this[P].mode; } set mode(v) { if (['disabled', 'hidden', 'showing'].includes(v)) this[P].mode = v; } get cues() { return this.mode === 'disabled' ? null : this[P].cues; } get activeCues() { return this.mode === 'disabled' ? null : new TextTrackCueList(); } addCue(c) { c.track = this; this[P].cues.push(c); } removeCue(c) { const i = this[P].cues.indexOf(c); if (i < 0) throw err('NotFoundError'); this[P].cues.splice(i, 1); c.track = null; } }
class List extends G.EventTarget { constructor() { super(); hide(this, P, []); } get length() { return this[P].length; } getTrackById(i) { return this[P].find(t => t.id === i) || null; } [Symbol.iterator]() { return this[P][Symbol.iterator](); } push(x) { this[this[P].length] = x; this[P].push(x); } clear() { for (let i = 0; i < this[P].length; i++) delete this[i]; this[P].length = 0; } drop(x) { const v = this[P].filter(y => y !== x); this.clear(); v.forEach(y => this.push(y)); } }
class TextTrackList extends List {} handlers(TextTrackList.prototype, ['addtrack', 'removetrack', 'change']);
for (const C of [TextTrackCueList, TextTrackCue, VTTCue, TextTrack, TextTrackList]) hide(G, C.name, C);

// ---------- elements ----------
const st = el => {
  if (el[S]) return el[S];
  hide(el, S, { net: 0, ready: 0, paused: true, seeking: false, ended: false, err: null, auto: true, player: false, ms: null, url: '', native: null, vol: 1, muted: el.hasAttribute('muted'), rate: 1, base: 1, pitch: true, dur: NaN, w: 0, h: 0, at: 0, wait: [], turn: 0, played: [], from: null, frames: new Map(), frame: 0, texts: null, src: null, timer: 0, obj: null });
  return el[S];
};
const say = (el, t) => { const s = st(el), k = s.turn; later(() => { if (s.turn === k) fire(el, new Event(t)); }); };
const settle = (s, f) => { const w = s.wait; s.wait = []; if (w.length) later(() => w.forEach(f)); };
const mood = el => { const s = st(el); if (s.player) { H.mGain(el[I], s.muted ? 0 : s.vol); H.mRate(el[I], s.rate || 1); H.mPlay(el[I], !s.paused && s.rate !== 0); H.mMood(el[I], s.paused, s.muted || s.vol === 0); } };
const drop = el => { const s = st(el); if (s.ms) { s.ms[P].detach(); s.ms = null; } if (s.player) { H.mEnd(el[I]); s.player = false; } };
const now = el => { const s = st(el); return s.player && s.ready > 0 ? H.mTime(el[I]) : s.at; };
// Remember which parts were played.
const mark = (el, end) => { const s = st(el); if (s.from === null) return; const t = now(el); if (t > s.from) { let a = s.from, b = t; const out = []; for (let i = 0; i < s.played.length; i += 2) { const [x, y] = [s.played[i], s.played[i + 1]]; if (y < a - 0.01 || x > b + 0.01) out.push([x, y]); else { a = Math.min(a, x); b = Math.max(b, y); } } out.push([a, b]); s.played = out.sort((p, q) => p[0] - q[0]).flat(); } s.from = end ? null : t; };
const beat = el => { const s = st(el); clear(s); if (s.paused || s.ready < 1) return; s.timer = G.setTimeout(() => { s.timer = 0; if (s.paused) return; if (!el.isConnected && s.wasIn) return el.pause(); mark(el); if (s.ready >= 3 && !s.seeking) fire(el, new Event('timeupdate')); H.mBar(el[I]); beat(el); }, 250); };
const clear = s => { if (s.timer) { G.clearTimeout(s.timer); s.timer = 0; } };
const hold = el => { const s = st(el); if (!s.paused || s.ms || s.net === 2) active.add(el); else active.delete(el); };

const load = el => {
  const s = st(el); s.turn++; clear(s);
  const old = s.net;
  settle(s, w => w.no(err('AbortError', 'The play() request was interrupted by a new load request.')));
  if (old === 1 || old === 2) say(el, 'abort');
  drop(el);
  if (old !== 0) { say(el, 'emptied'); s.ready = 0; s.paused = true; s.seeking = false; s.at = 0; }
  Object.assign(s, { net: 0, ended: false, err: null, auto: true, dur: NaN, w: 0, h: 0, played: [], from: null, url: '', first: true, defer: 0 });
  s.rate = s.base;
  select(el);
};
const select = el => {
  const s = st(el), turn = s.turn; s.net = 3;
  Promise.resolve().then(() => {
    if (s.turn !== turn) return;
    const src = el.getAttribute('src');
    if (s.obj) { s.net = 2; say(el, 'loadstart'); open(el, null, s.obj); }
    else if (src !== null) { s.net = 2; s.src = null; say(el, 'loadstart'); const u = src === '' ? null : H.url(src, null); if (!u) return fail(el, 'no address'); open(el, u); }
    else { const c = el.querySelector(':scope > source'); if (!c) { s.net = 0; hold(el); return; } s.net = 2; say(el, 'loadstart'); child(el, c); }
    hold(el);
  });
};
// Try the `<source>` children in order.
const child = (el, c) => {
  const s = st(el);
  for (; c; c = c.nextElementSibling) {
    if (c.localName !== 'source') continue;
    const src = c.getAttribute('src'), u = src ? H.url(src, null) : null, ty = c.getAttribute('type'), mq = c.getAttribute('media');
    if (u && !(ty && !canPlay(ty)) && !(mq && !H.media(mq))) { s.src = c; return open(el, u); }
    const x = c; later(() => fire(x, new Event('error')));
  }
  s.src = null; s.net = 3; hold(el);
};
const open = (el, url, ms) => {
  const s = st(el); s.url = url || '';
  if (url && url.startsWith('blob:')) ms = urls.get(url.split('#')[0]);
  if (ms) { if (ms.readyState !== 'closed') return fail(el, 'the media source is in use'); H.mNew(el[I]); s.player = true; s.ms = ms; mood(el); ms[P].attach(el); return; }
  if (!/^(https?|data|blob|file):/.test(url)) return fail(el, 'unknown address');
  if (el.preload === 'none' && s.paused && !el.autoplay) { s.net = 1; s.defer = 1; say(el, 'suspend'); return; }
  s.defer = 0; H.mNew(el[I]); s.player = true; mood(el);
  const co = el.getAttribute('crossorigin'); H.mOpen(el[I], url, co !== null, co === 'use-credentials');
};
const fail = (el, why) => {
  const s = st(el), turn = s.turn;
  if (s.src) { const c = s.src; drop(el); later(() => { if (s.turn !== turn) return; fire(c, new Event('error')); child(el, c.nextElementSibling); }); return; }
  later(() => { if (s.turn !== turn) return; drop(el); s.err = new MediaError(4, why || ''); s.net = 3; s.ready = 0; fire(el, new Event('error')); settle(s, w => w.no(err('NotSupportedError', 'The element has no supported sources.'))); hold(el); });
};
const started = el => { const s = st(el); say(el, 'playing'); settle(s, w => w.ok()); };
const setReady = (el, n) => {
  const s = st(el), old = s.ready; if (n === old) return;
  s.ready = n;
  if (old < 1 && n >= 1) say(el, 'loadedmetadata');
  if (old < 2 && n >= 2 && s.first) { s.first = false; say(el, 'loadeddata'); }
  if (old >= 3 && n < 3 && !s.paused && !s.ended) { say(el, 'timeupdate'); say(el, 'waiting'); }
  if (old < 3 && n >= 3) { say(el, 'canplay'); if (!s.paused) started(el); }
  if (old < 4 && n === 4) {
    if (s.auto && s.paused && el.autoplay && (s.muted || s.vol === 0 || H.mMay())) { s.paused = false; mood(el); say(el, 'play'); started(el); }
    say(el, 'canplaythrough');
  }
};
const tick = id => {
  const el = wrap(id), s = el && el[S]; if (!s || !s.player) return;
  const [ready, , dur, , seeking, ended, w, h, , , bad] = H.mStatus(id);
  if (bad) {
    if (s.ready === 0) return fail(el, 'the format is not supported');
    if (!s.err) { s.err = new MediaError(3, 'decoding failed'); s.net = 1; say(el, 'error'); if (s.ms) s.ms[P].broken(); }
    return;
  }
  if (ready >= 1 && !(dur === s.dur || dur !== dur && s.dur !== s.dur)) { s.dur = dur; say(el, 'durationchange'); }
  if (ready >= 1 && (w !== s.w || h !== s.h)) { s.w = w; s.h = h; if (el instanceof Video) say(el, 'resize'); }
  if (ready >= 1 && s.ready === 0) {
    if (!s.ms) { s.net = 1; say(el, 'progress'); say(el, 'suspend'); }
    if (s.at > 0) { const t = s.at; s.at = 0; setReady(el, 1); seek(el, t); return; }
  }
  if (s.seeking && !seeking) { s.seeking = false; if (!s.paused) s.from = now(el); say(el, 'timeupdate'); say(el, 'seeked'); }
  setReady(el, ready);
  if (ended && !s.ended && !s.seeking) {
    mark(el, true);
    if (el.loop) { seek(el, 0); return; }
    s.ended = true; say(el, 'timeupdate');
    if (!s.paused) { s.paused = true; mood(el); say(el, 'pause'); settle(s, w => w.no(err('AbortError', 'The playback ended.'))); }
    say(el, 'ended');
  } else if (!ended) s.ended = false;
  if (!s.paused && s.from === null && !s.seeking) s.from = now(el);
  if (!s.timer) beat(el);
  hold(el);
};
const seek = (el, t) => {
  const s = st(el); s.showPoster = false;
  if (s.ready === 0) { s.at = t; return; }
  mark(el, true); s.seeking = true; s.ended = false;
  t = Math.max(0, s.dur === s.dur ? Math.min(t, s.dur) : t);
  if (s.ms) s.ms[P].seeks();
  H.mSeek(el[I], t); say(el, 'seeking');
};
const play = el => {
  const s = st(el);
  if (s.net === 0) load(el);
  if (s.defer) { s.defer = 0; s.net = 2; open(el, s.url); }
  if (s.ended) seek(el, 0);
  if (s.paused) { s.paused = false; mood(el); say(el, 'play'); if (s.ready >= 3) started(el); else say(el, 'waiting'); if (s.ready > 0) s.from = now(el); beat(el); }
  else if (s.ready >= 3) settle(s, w => w.ok());
  s.auto = false; hold(el);
};
const num = (v, n) => { v = +v; if (!Number.isFinite(v)) throw new TypeError(`${n} is not a finite number`); return v; };
def(Media.prototype, {
  load() { load(this); },
  play() { const el = this, s = st(el); if (s.err && s.err.code === 4) return Promise.reject(err('NotSupportedError', 'The element has no supported sources.')); if (s.paused && !s.muted && s.vol > 0 && !H.mMay()) return Promise.reject(err('NotAllowedError', "play() failed because the user didn't interact with the document first.")); return new Promise((ok, no) => { s.wait.push({ ok, no }); play(el); }); },
  pause() { const s = st(this); if (s.net === 0) load(this); s.auto = false; if (!s.paused) { mark(this, true); s.paused = true; mood(this); clear(s); say(this, 'timeupdate'); say(this, 'pause'); settle(s, w => w.no(err('AbortError', 'The play() request was interrupted by a call to pause().'))); } hold(this); },
  canPlayType(t) { return canPlay(t); },
  fastSeek(t) { seek(this, num(t, 'time')); },
  get paused() { return st(this).paused; }, get ended() { const s = st(this); return s.ended && !this.loop; }, get seeking() { return st(this).seeking; },
  get readyState() { return st(this).ready; }, get networkState() { return st(this).net; }, get error() { return st(this).err; }, get currentSrc() { return st(this).url; },
  get duration() { return st(this).dur; }, get currentTime() { return now(this); }, set currentTime(t) { seek(this, num(t, 'currentTime')); },
  get volume() { return st(this).vol; }, set volume(v) { v = num(v, 'volume'); if (v < 0 || v > 1) throw err('IndexSizeError', 'The volume is outside the range [0, 1].'); const s = st(this); if (s.vol !== v) { s.vol = v; mood(this); say(this, 'volumechange'); } },
  get muted() { return st(this).muted; }, set muted(v) { const s = st(this); v = !!v; if (s.muted !== v) { s.muted = v; mood(this); say(this, 'volumechange'); } },
  get defaultMuted() { return this.hasAttribute('muted'); }, set defaultMuted(v) { this.toggleAttribute('muted', !!v); },
  get playbackRate() { return st(this).rate; }, set playbackRate(v) { v = num(v, 'playbackRate'); if (v < 0 || v > 16) throw err('NotSupportedError', 'The rate is not supported.'); const s = st(this); if (s.rate !== v) { s.rate = v; mood(this); say(this, 'ratechange'); } },
  get defaultPlaybackRate() { return st(this).base; }, set defaultPlaybackRate(v) { v = num(v, 'defaultPlaybackRate'); const s = st(this); if (s.base !== v) { s.base = v; say(this, 'ratechange'); } },
  get preservesPitch() { return st(this).pitch; }, set preservesPitch(v) { st(this).pitch = !!v; },
  get buffered() { const s = st(this); return new TimeRanges(s.player ? H.mBuffered(this[I], -1) : []); },
  get played() { mark(this, st(this).paused); return new TimeRanges(st(this).played.slice()); },
  get seekable() { const s = st(this), d = s.dur; if (s.ready === 0 || d !== d) return new TimeRanges(); if (d !== Infinity) return new TimeRanges([0, d]); const b = H.mBuffered(this[I], -1), l = s.ms && s.ms[P].live; const e = Math.max(b.length ? b[b.length - 1] : 0, l ? l[1] : 0), a = l ? (b.length ? Math.min(l[0], b[0]) : l[0]) : 0; return new TimeRanges(e > 0 ? [a, e] : []); },
  get srcObject() { return st(this).obj; }, set srcObject(v) { if (v !== null && !(v instanceof MediaSource)) throw new TypeError('not a media source'); st(this).obj = v; load(this); },
  get textTracks() { const s = st(this); return s.texts || (s.texts = new TextTrackList()); }, addTextTrack(k, l = '', g = '') { if (!['subtitles', 'captions', 'descriptions', 'chapters', 'metadata'].includes(k)) throw new TypeError('unknown kind'); const t = new TextTrack(k, String(l), String(g)); this.textTracks.push(t); return t; },
  get controlsList() { return new (this.classList.constructor)(this, 'controlslist'); }, get disableRemotePlayback() { return this.hasAttribute('disableremoteplayback'); }, set disableRemotePlayback(v) { this.toggleAttribute('disableremoteplayback', !!v); },
  get mediaKeys() { return null; }, setMediaKeys(k) { return k === null ? Promise.resolve() : Promise.reject(err('NotSupportedError')); }, get sinkId() { return ''; }, setSinkId(i) { return i === '' ? Promise.resolve() : Promise.reject(err('NotFoundError')); },
  get preload() { const v = (this.getAttribute('preload') || '').toLowerCase(); return ['none', 'metadata', 'auto'].includes(v) ? v : v === '' && this.hasAttribute('preload') ? 'auto' : 'metadata'; }, set preload(v) { this.setAttribute('preload', v); },
  get crossOrigin() { const v = this.getAttribute('crossorigin'); return v === null ? null : v.toLowerCase() === 'use-credentials' ? 'use-credentials' : 'anonymous'; }, set crossOrigin(v) { v === null ? this.removeAttribute('crossorigin') : this.setAttribute('crossorigin', v); },
});
hide(Media.prototype, X.src, function () { if (this[S] && this[S].obj) return; load(this); });
consts(Media, { NETWORK_EMPTY: 0, NETWORK_IDLE: 1, NETWORK_LOADING: 2, NETWORK_NO_SOURCE: 3, HAVE_NOTHING: 0, HAVE_METADATA: 1, HAVE_CURRENT_DATA: 2, HAVE_FUTURE_DATA: 3, HAVE_ENOUGH_DATA: 4 });
handlers(Media.prototype, ['emptied', 'loadstart', 'stalled', 'suspend', 'encrypted', 'waitingforkey']);
def(Video.prototype, {
  get videoWidth() { return this[S] && this[S].ready > 0 ? this[S].w : 0; }, get videoHeight() { return this[S] && this[S].ready > 0 ? this[S].h : 0; },
  getVideoPlaybackQuality() { const s = st(this).player ? H.mStatus(this[I]) : []; return { creationTime: G.performance.now(), totalVideoFrames: (s[11] || 0) + (s[12] || 0), droppedVideoFrames: s[12] || 0, corruptedVideoFrames: 0 }; },
  requestVideoFrameCallback(f) { if (typeof f !== 'function') throw new TypeError('not a function'); const s = st(this); s.frames.set(++s.frame, f); H.mWatch(this[I], true); return s.frame; }, cancelVideoFrameCallback(i) { st(this).frames.delete(i); },
  requestPictureInPicture() { return Promise.reject(err('NotSupportedError')); }, get disablePictureInPicture() { return this.hasAttribute('disablepictureinpicture'); }, set disablePictureInPicture(v) { this.toggleAttribute('disablepictureinpicture', !!v); },
});
X.mediaTick = tick;
X.mediaFail = id => { const el = wrap(id); if (el && el[S]) fail(el, 'loading failed'); };
X.mediaFrame = id => { const el = wrap(id), s = el && el[S]; if (!s) return; const l = [...s.frames.values()]; s.frames.clear(); const t = G.performance.now(), m = { presentationTime: t, expectedDisplayTime: t, width: s.w, height: s.h, mediaTime: now(el), presentedFrames: H.mStatus(id)[11] }; for (const f of l) try { f.call(el, t, m); } catch (e) { report(e); } if (!s.frames.size) H.mWatch(id, false); };
X.mediaAct = (id, k, v) => { const el = wrap(id), s = st(el); if (k === 'toggle') { if (s.paused) el.play().catch(() => {}); else el.pause(); } else if (k === 'seek') seek(el, v); else if (k === 'mute') { if (s.vol === 0) el.volume = 1; el.muted = !el.muted; } else if (k === 'full') { if (document.fullscreenElement === el) document.exitFullscreen(); else el.requestFullscreen().catch(() => {}); } };
// The media elements of the document, whenever it has changed.
const inside = new Set();
X.mediaFound = ids => {
  const here = new Set(ids.map(wrap));
  for (const el of inside) if (!here.has(el)) { inside.delete(el); if (el[S] && !el[S].paused) el.pause(); }
  for (const el of here) { inside.add(el); const s = st(el); s.wasIn = true; if (s.net === 0 && (el.hasAttribute('src') || el.querySelector(':scope > source'))) load(el); }
};
const evs = { TrackEvent: { track: null }, MediaEncryptedEvent: { initDataType: '', initData: null } };
for (const [n, o] of Object.entries(evs)) hide(G, n, { [n]: class extends Event { constructor(t, i = {}) { super(t, i); for (const k in o) hide(this, k, i[k] === undefined ? o[k] : i[k]); } } }[n]);

// ---------- Media Source Extensions ----------
const urls = new Map();
const soon = (o, t) => later(() => fire(o, new Event(t)));
class SourceBufferList extends List {} handlers(SourceBufferList.prototype, ['addsourcebuffer', 'removesourcebuffer']); hide(SourceBufferList.prototype, 'getTrackById', undefined);
let make = false;
class SourceBuffer extends G.EventTarget {
  constructor() { if (!make) throw new TypeError('Illegal constructor'); super(); }
  ok(busy = true) { const p = this[P]; if (!p.ms || busy && p.busy) throw err('InvalidStateError', p.ms ? 'The buffer is still being updated.' : 'The buffer has been removed.'); return p; }
  get updating() { return this[P].busy; }
  get mode() { return this[P].mode; } set mode(v) { const p = this.ok(); if (v !== 'segments' && v !== 'sequence') return; p.ms[P].reopen(); p.mode = v; if (v === 'sequence') p.group = p.end || 0; }
  get buffered() { const p = this.ok(false); const v = H.mBuffered(p.el[I], p.id), o = p.ranges; if (o && o[P].length === v.length && o[P].every((x, i) => x === v[i])) return o; return p.ranges = new TimeRanges(v); }
  get timestampOffset() { return this[P].offset; } set timestampOffset(v) { v = num(v, 'timestampOffset'); const p = this.ok(); p.ms[P].reopen(); if (p.mode === 'sequence') p.group = v; p.offset = v; }
  get appendWindowStart() { return this[P].a; } set appendWindowStart(v) { v = num(v, 'appendWindowStart'); const p = this.ok(); if (v < 0 || v >= p.b) throw new TypeError('invalid window'); p.a = v; }
  get appendWindowEnd() { return this[P].b; } set appendWindowEnd(v) { v = +v; const p = this.ok(); if (v !== v || v <= p.a) throw new TypeError('invalid window'); p.b = v; }
  get audioTracks() { return []; } get videoTracks() { return []; } get textTracks() { return []; }
  appendBuffer(d) {
    if (!(d instanceof ArrayBuffer || ArrayBuffer.isView(d) && d.buffer instanceof ArrayBuffer)) throw new TypeError('not a buffer');
    const p = this.ok(), el = p.el, s = st(el);
    if (s.err) throw err('InvalidStateError', 'The media element has an error.');
    p.ms[P].reopen();
    const r = H.mAppend(el[I], p.id, d, [p.offset, p.a, p.b, p.mode === 'sequence' && p.group !== null ? p.group : NaN]);
    if (r[0] === 2) throw err('QuotaExceededError', 'The SourceBuffer is full, and cannot free space to append additional buffers.');
    if (r[0] === 0 && p.mode === 'sequence' && r[2] === r[2]) { p.offset = r[1]; p.group = null; }
    if (r[0] === 0 && r[2] === r[2]) p.end = r[2];
    p.busy = true; p.removing = false; const k = ++p.turn; soon(this, 'updatestart');
    later(() => { if (p.turn !== k) return; p.busy = false; if (r[0] === 1) { fire(this, new Event('error')); fire(this, new Event('updateend')); if (p.ms) p.ms[P].finish('decode'); return; } if (p.ms) { p.ms[P].started(this); tick(p.el[I]); } fire(this, new Event('update')); fire(this, new Event('updateend')); if (p.el) fire(p.el, new Event('progress')); });
  }
  abort() { const p = this.ok(false); if (p.ms.readyState !== 'open') throw err('InvalidStateError'); if (p.busy && p.removing) throw err('InvalidStateError', 'A removal is under way.'); if (p.busy) { p.turn++; p.busy = false; soon(this, 'abort'); soon(this, 'updateend'); } H.mAbort(p.el[I], p.id); p.a = 0; p.b = Infinity; }
  remove(a, b) { a = num(a, 'start'); b = +b; const p = this.ok(), d = p.ms.duration; if (d !== d || a < 0 || a > d || b !== b || b <= a) throw new TypeError('invalid range'); p.ms[P].reopen(); p.busy = p.removing = true; soon(this, 'updatestart'); later(() => { if (p.el) H.mRemove(p.el[I], p.id, a, b); p.busy = false; fire(this, new Event('update')); fire(this, new Event('updateend')); }); }
  changeType(t) { t = String(t); if (!t) throw new TypeError('type required'); const p = this.ok(); if (!mseOk(t)) throw err('NotSupportedError'); p.ms[P].reopen(); H.mAbort(p.el[I], p.id); }
}
handlers(SourceBuffer.prototype, ['updatestart', 'update', 'updateend', 'error', 'abort']); for (const k of ['ok']) hide(SourceBuffer.prototype, k, SourceBuffer.prototype[k]);
class MediaSource extends G.EventTarget {
  constructor() {
    super(); const ms = this, bufs = new SourceBufferList(), act = new SourceBufferList();
    const p = { state: 'closed', el: null, bufs, act, dur: NaN, live: null,
      set(v) { if (p.state === v) return; p.state = v; soon(ms, { open: 'sourceopen', ended: 'sourceended', closed: 'sourceclose' }[v]); },
      attach(el) { p.el = el; p.dur = NaN; p.set('open'); },
      detach() { for (const b of bufs) { b[P].ms = b[P].el = null; b[P].turn++; b[P].busy = false; } act.clear(); bufs.clear(); p.el = null; p.set('closed'); },
      reopen() { if (p.state === 'ended') { H.mComplete(p.el[I], false); p.set('open'); } else if (p.state === 'closed') throw err('InvalidStateError'); }, seeks() {}, broken() { if (p.state === 'open') p.set('ended'); },
      started(b) { if (![...act].includes(b)) { const l = [...act, b]; act.clear(); for (const x of bufs) if (l.includes(x)) act.push(x); soon(act, 'addsourcebuffer'); } },
      finish(e) { p.set('ended'); if (!e) { H.mComplete(p.el[I], true); return; } const el = p.el, s = st(el); if (s.ready === 0) fail(el, 'the data is broken'); else if (!s.err) { s.err = new MediaError(e === 'network' ? 2 : 3, 'the data is broken'); s.net = 1; say(el, 'error'); } } };
    hide(this, P, p);
  }
  get readyState() { return this[P].state; } get sourceBuffers() { return this[P].bufs; } get activeSourceBuffers() { return this[P].act; }
  get duration() { const p = this[P]; if (p.state === 'closed') return NaN; const d = H.mStatus(p.el[I])[2]; return d; }
  set duration(v) { v = +v; if (v !== v || v < 0) throw new TypeError('invalid duration'); const p = this[P]; if (p.state !== 'open' || [...p.bufs].some(b => b.updating)) throw err('InvalidStateError'); let top = 0; for (const b of p.bufs) { const r = H.mBuffered(p.el[I], b[P].id); if (r.length) top = Math.max(top, r[r.length - 1]); } if (v < top - 0.12) throw err('InvalidStateError', 'Shorter than what is buffered.'); v = Math.max(v, top); H.mDuration(p.el[I], v); const s = st(p.el); if (s.ready > 0 && s.dur !== v) { s.dur = v; say(p.el, 'durationchange'); if (now(p.el) > v) seek(p.el, v); } }
  addSourceBuffer(t) { t = String(t); if (!t) throw new TypeError('type required'); if (!mseOk(t)) throw err('NotSupportedError', `The type ${t} is not supported.`); const p = this[P]; if (p.state !== 'open') throw err('InvalidStateError', 'The media source is not open.'); if (p.bufs.length >= 8 || st(p.el).ready > 0 && p.bufs.length) throw err('QuotaExceededError'); make = true; let b; try { b = new SourceBuffer(); } finally { make = false; } hide(b, P, { ms: this, el: p.el, id: H.mSource(p.el[I]), busy: false, mode: 'segments', offset: 0, a: 0, b: Infinity, group: null, end: 0, turn: 0 }); p.bufs.push(b); soon(p.bufs, 'addsourcebuffer'); return b; }
  removeSourceBuffer(b) { const p = this[P]; if (!(b instanceof SourceBuffer)) throw new TypeError('not a SourceBuffer'); if (![...p.bufs].includes(b)) throw err('NotFoundError'); const q = b[P]; if (q.busy) { q.busy = false; q.turn++; soon(b, 'abort'); soon(b, 'updateend'); } H.mDrop(p.el[I], q.id); q.ms = q.el = null; if ([...p.act].includes(b)) { p.act.drop(b); soon(p.act, 'removesourcebuffer'); } p.bufs.drop(b); soon(p.bufs, 'removesourcebuffer'); }
  endOfStream(e) { const p = this[P]; if (e !== undefined && e !== 'network' && e !== 'decode') throw new TypeError('unknown error'); if (p.state !== 'open' || [...p.bufs].some(b => b.updating)) throw err('InvalidStateError'); p.finish(e); }
  setLiveSeekableRange(a, b) { a = num(a, 'start'); b = num(b, 'end'); if (this.readyState !== 'open') throw err('InvalidStateError'); if (a < 0 || a > b) throw new TypeError('invalid range'); this[P].live = [a, b]; }
  clearLiveSeekableRange() { if (this.readyState !== 'open') throw err('InvalidStateError'); this[P].live = null; }
  static isTypeSupported(t) { return mseOk(t); } static get canConstructInDedicatedWorker() { return false; }
}
handlers(MediaSource.prototype, ['sourceopen', 'sourceended', 'sourceclose']);
for (const C of [List, TextTrackList, TextTrackCue, VTTCue, TextTrack, SourceBufferList, SourceBuffer, MediaSource]) Object.defineProperty(C.prototype, Symbol.toStringTag, { value: C.name, configurable: true });
if (h264 || aac) for (const C of [MediaSource, SourceBuffer, SourceBufferList]) hide(G, C.name, C);
const mkUrl = G.URL.createObjectURL, rmUrl = G.URL.revokeObjectURL;
hide(G.URL, 'createObjectURL', function createObjectURL(b) { if (!(b instanceof MediaSource)) return mkUrl.call(this, b); const u = `blob:${H.key()}/${G.crypto.randomUUID()}`; urls.set(u, b); return u; });
hide(G.URL, 'revokeObjectURL', function revokeObjectURL(u) { if (!urls.delete(String(u))) rmUrl.call(this, u); });

// ---------- navigator ----------
const N = G.Navigator.prototype;
const smooth = v => !v || v.width * v.height * (v.framerate || 30) <= 1920 * 1080 * 60;
class MediaCapabilities { decodingInfo(c) { return new Promise((ok, no) => { if (!c || !c.video && !c.audio || !['file', 'media-source', 'webrtc'].includes(c.type)) return no(new TypeError('invalid configuration')); const t = c.type === 'media-source' ? mseOk : c.type === 'file' ? x => canPlay(x) === 'probably' : () => false; const y = (!c.video || t(c.video.contentType)) && (!c.audio || t(c.audio.contentType)) && !c.keySystemConfiguration; ok({ supported: y, smooth: y && smooth(c.video), powerEfficient: false, keySystemAccess: null, configuration: c }); }); } encodingInfo() { return Promise.resolve({ supported: false, smooth: false, powerEfficient: false }); } }
class MediaSession { constructor() { this.metadata = null; this.playbackState = 'none'; } setActionHandler() {} setPositionState() {} setMicrophoneActive() {} setCameraActive() {} }
hide(G, 'MediaCapabilities', MediaCapabilities); hide(G, 'MediaSession', MediaSession); hide(G, 'MediaMetadata', class MediaMetadata { constructor(o = {}) { Object.assign(this, { title: '', artist: '', album: '', artwork: [] }, o); } });
const caps = new MediaCapabilities(), sess = new MediaSession();
Object.defineProperties(N, { mediaCapabilities: { get: () => caps, enumerable: true, configurable: true }, mediaSession: { get: () => sess, enumerable: true, configurable: true }, requestMediaKeySystemAccess: { value: function requestMediaKeySystemAccess() { return Promise.reject(err('NotSupportedError', 'Protected content is not supported.')); }, enumerable: true, configurable: true, writable: true }, userActivation: { get: () => ({ hasBeenActive: H.mMay(), isActive: H.recent() }), enumerable: true, configurable: true } });

// ---------- full screen ----------
let full = null; const asks = [];
const turn = () => { const e = H.fullEl(); const el = e < 0 ? null : wrap(e); if (el === full) return; const t = el || full; full = el; fire(t && t.isConnected ? t : document, new Event('fullscreenchange', { bubbles: true, composed: true })); };
X.fullDone = ok => { turn(); for (const a of asks.splice(0)) ok === a.on ? a.ok() : a.no(new TypeError('Permission denied')); };
def(G.Element.prototype, { requestFullscreen() { const el = this; return new Promise((ok, no) => { if (!el.isConnected || !H.recent() || !H.fullOn(el[I])) { later(() => fire(el, new Event('fullscreenerror', { bubbles: true, composed: true }))); return no(new TypeError('Full screen needs a press by the user.')); } asks.push({ ok, no, on: true }); }); }, webkitRequestFullscreen() { this.requestFullscreen().catch(() => {}); } });
def(G.Document.prototype, { get fullscreenElement() { const e = H.fullEl(); return e < 0 ? null : wrap(e); }, get fullscreenEnabled() { return H.fullMay(); }, get webkitFullscreenElement() { return this.fullscreenElement; }, get webkitFullscreenEnabled() { return H.fullMay(); }, exitFullscreen() { return new Promise((ok, no) => { if (H.fullEl() < 0) return no(new TypeError('Not in full screen.')); asks.push({ ok, no, on: false }); H.fullOff(); }); }, webkitExitFullscreen() { this.exitFullscreen().catch(() => {}); } });
for (const p of [G.Document.prototype, G.Element.prototype]) handlers(p, ['fullscreenchange', 'fullscreenerror']);
})
