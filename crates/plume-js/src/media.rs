//! Media elements: their players, pictures and controls. The element's behaviour is in `js/media.js`.
use crate::*;
use plume::canvas::Canvas;
use plume::layout::Rect;
use plume::paint::list::{snap, Bitmap, IRect};
use plume_media::{AppendError, Player, Status};
use std::sync::Arc;

type Said = (u8, bool, bool, bool, bool, (u32, u32), u64);
type Face = (bool, bool, i64, i64, u32, u32, u32, bool);

pub(crate) struct Media {
    player: Player,
    /// What script was last told.
    said: Said,
    shown: u32,
    /// Script wants to hear about every picture.
    watch: bool,
    /// What the controls look like at present.
    face: Option<Face>,
    paused: bool,
    muted: bool,
    gain: f32,
}

const BAR: f32 = 40.0;
/// Parts of the controls of a given width: end of the button and time, slider, start of mute and full screen.
fn parts(w: f32, video: bool) -> (f32, (f32, f32), f32, f32) {
    let full = if video && w >= 160.0 { w - 38.0 } else { w };
    let mute = if w >= 120.0 { full - 36.0 } else { full };
    let time = if w >= 260.0 { 140.0 } else { 44.0 };
    (time, (time + 6.0, (mute - 10.0).max(time + 6.0)), mute, full)
}
fn clock(s: i64) -> String {
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// What a press on the controls means.
pub(crate) enum Press {
    Toggle,
    Seek(f64),
    Mute,
    Full,
}

impl S {
    pub(crate) fn media_new(&self, n: NodeId) {
        let p = Player::new(self.host.waker());
        if self.shared.hush.get() {
            p.gain(0.0);
        }
        self.media.borrow_mut().insert(n, Media { player: p, said: Default::default(), shown: 0, watch: false, face: None, paused: true, muted: false, gain: 1.0 });
    }
    pub(crate) fn media_drop(&self, n: NodeId) {
        let old = self.media.borrow_mut().remove(&n);
        self.media_loads.borrow_mut().retain(|_, m| *m != n);
        if old.is_some() {
            let p = self.page.borrow();
            let was = p.images.videos.borrow_mut().remove(&n);
            drop(p);
            if was.is_some_and(|v| v.size.is_some()) {
                self.page.borrow_mut().invalidate();
            }
            self.repaint.set(true);
        }
    }
    pub(crate) fn player<R>(&self, n: NodeId, f: impl FnOnce(&Player) -> R) -> Option<R> {
        self.media.borrow().get(&n).map(|m| f(&m.player))
    }
    pub(crate) fn media_gain(&self, n: NodeId, g: f32) {
        if let Some(m) = self.media.borrow_mut().get_mut(&n) {
            m.gain = g;
            m.player.gain(if self.shared.hush.get() { 0.0 } else { g });
        }
    }
    pub(crate) fn media_watch(&self, n: NodeId, on: bool) {
        if let Some(m) = self.media.borrow_mut().get_mut(&n) {
            m.watch = on;
        }
    }
    /// Paused and muted as the element has them, for the controls.
    pub(crate) fn media_mood(&self, n: NodeId, paused: bool, muted: bool) {
        if let Some(m) = self.media.borrow_mut().get_mut(&n) {
            (m.paused, m.muted) = (paused, muted);
        }
        self.bar(n);
    }
    pub(crate) fn media_status(&self, n: NodeId) -> Vec<f64> {
        let s = self.player(n, |p| p.status()).unwrap_or_else(|| Status { duration: f64::NAN, ..Default::default() });
        let b = |b: bool| b as u8 as f64;
        vec![s.ready as f64, s.time, s.duration, b(s.running), b(s.seeking), b(s.ended), s.size.0 as f64, s.size.1 as f64, b(s.video), b(s.audio), b(s.error.is_some()), s.shown as f64, s.dropped as f64]
    }
    /// 0 and the offset and end reached, 1 for bad data, 2 when full.
    pub(crate) fn media_append(&self, n: NodeId, id: u32, d: &[u8], a: [f64; 4]) -> Vec<f64> {
        match self.player(n, |p| p.append(id, d, a[0], (a[1], a[2]), Some(a[3]).filter(|g| !g.is_nan()))) {
            Some(Ok((o, t))) => vec![0.0, o, t],
            Some(Err(AppendError::Full)) => vec![2.0],
            Some(Err(AppendError::Bad(e))) => {
                self.host.log(2, &format!("media: {e}"));
                vec![1.0]
            }
            None => vec![1.0],
        }
    }
    /// Get a file to play: from memory, or through the host.
    pub(crate) fn media_open(&self, n: NodeId, url: &str, cors: bool, with: bool) {
        let here = plume::page::data_url(url).map(|d| d.0).or_else(|| self.blobs.borrow().get(url).map(|b| b.0.clone()));
        if let Some(d) = here {
            self.player(n, |p| p.load(d));
            return;
        }
        let id = self.host_id();
        self.media_loads.borrow_mut().insert(id, n);
        let mut r = NetReq::get(url);
        if cors {
            r.mode = "cors".into();
            r.credentials = if with { "include" } else { "same-origin" }.into();
        }
        self.host.fetch(id, r);
    }
    /// The answer to a request made above; gives back what is not ours.
    pub(crate) fn media_done(&self, id: u32, r: Result<NetResp, String>) -> Option<Result<NetResp, String>> {
        let Some(n) = self.media_loads.borrow_mut().remove(&id) else { return Some(r) };
        match r {
            Ok(r) if (200..300).contains(&r.status) && !r.body.is_empty() => {
                self.player(n, |p| p.load(r.body));
            }
            _ => {
                self.call::<()>("mediaFail", |_, a| a.push_arg(n.0 as i32), 1);
            }
        }
        None
    }
    /// The picture on screen at its own size, for a canvas.
    pub(crate) fn media_picture(&self, n: NodeId) -> Option<Arc<Bitmap>> {
        let m = self.media.borrow();
        let p = &m.get(&n)?.player;
        let (w, h) = p.status().size;
        let p = p.snapshot(w, h)?;
        Some(Arc::new(Bitmap { w: p.w, h: p.h, px: p.px.into_boxed_slice(), opaque: true }))
    }

    /// Whether sound may start without being asked for.
    pub(crate) fn may_sound(self: &Rc<S>) -> bool {
        self.above().iter().any(|s| s.touched.get()) || self.kids().iter().any(|k| k.1.touched())
    }
    /// The user pressed something just now.
    pub(crate) fn recent(self: &Rc<S>) -> bool {
        self.above().iter().any(|s| s.pressed.get().is_some_and(|t| t.elapsed() < Duration::from_secs(5)))
    }
    /// Frames may fill the screen only when the pages around them allow it.
    pub(crate) fn may_fill(self: &Rc<S>) -> bool {
        self.above().iter().all(|s| {
            let Some((p, n)) = s.up.as_ref().and_then(|(p, n)| Some((p.upgrade()?, *n))) else { return true };
            let p = p.page.borrow();
            p.doc.elem(n).is_some_and(|e| e.attrs.iter().any(|a| matches!(a.name.as_str(), "allowfullscreen" | "webkitallowfullscreen") || a.name.as_str() == "allow" && a.value.contains("fullscreen")))
        })
    }
    pub(crate) fn fill_screen(self: &Rc<S>, n: NodeId) -> bool {
        if !self.may_fill() {
            return false;
        }
        self.page.borrow_mut().doc.raise(n, Over::Full);
        let mut s = self.clone();
        while let Some((p, n)) = s.up.as_ref().and_then(|(p, n)| Some((p.upgrade()?, *n))) {
            if p.page.borrow().doc.full() != Some(n) {
                p.page.borrow_mut().doc.raise(n, Over::Full);
            }
            s = p;
        }
        self.host.full_screen(true);
        true
    }

    fn has_controls(&self, n: NodeId) -> bool {
        self.page.borrow().doc.elem(n).is_some_and(|e| e.attrs.iter().any(|a| a.name.as_str() == "controls"))
    }
    /// Draw the controls again if they would look different.
    pub(crate) fn bar(&self, n: NodeId) {
        let p = self.page.borrow();
        let k = p.env.dppx;
        let video = p.doc.is_html(n, t::video);
        let hover = p.state.hover == Some(n);
        let width = self.has_controls(n).then(|| p.content_rect(n)).flatten().map_or(0.0, |r| r.w);
        let mut all = self.media.borrow_mut();
        let Some(m) = all.get_mut(&n) else { return };
        let s = m.player.status();
        let (w, h) = ((width * k).round() as u32, (BAR * k).round() as u32);
        let face = (w > 20 && (!video || m.paused || hover || s.ended)).then(|| {
            let slider = parts(width, video).1;
            let part = if s.duration > 0.0 && s.duration.is_finite() { s.time / s.duration } else { 0.0 };
            (m.paused, m.muted, s.time as i64, if s.duration.is_finite() { s.duration as i64 } else { -1 }, (part * ((slider.1 - slider.0) * k) as f64) as u32, w, h, video)
        });
        if m.face == face {
            return;
        }
        m.face = face;
        let bar = face.map(|f| draw(&p.fonts, f, width, k));
        p.images.videos.borrow_mut().entry(n).or_default().bar = bar;
        self.repaint.set(true);
    }
    /// What pressing at a point does, if the controls or the picture of a player are there.
    pub(crate) fn media_press(&self, n: NodeId, x: f32, y: f32, held: bool) -> Option<Press> {
        if !self.media.borrow().contains_key(&n) || !self.has_controls(n) {
            return None;
        }
        let p = self.page.borrow();
        let r = p.content_rect(n)?;
        let video = p.doc.is_html(n, t::video);
        let (x, y) = (x - r.x, y - (r.bottom() - BAR));
        let (time, slider, mute, full) = parts(r.w, video);
        if !held && y < 0.0 || !held && x < 40.0 {
            return Some(Press::Toggle);
        }
        if held || x < mute {
            if !held && x < time {
                return None;
            }
            let d = self.player(n, |p| p.status().duration).filter(|d| d.is_finite())?;
            return Some(Press::Seek(((x - slider.0) / (slider.1 - slider.0).max(1.0)).clamp(0.0, 1.0) as f64 * d));
        }
        Some(if x < full { Press::Mute } else { Press::Full })
    }
    pub(crate) fn media_act(self: &Rc<S>, n: NodeId, a: Press) {
        let (k, v) = match a {
            Press::Toggle => ("toggle", 0.0),
            Press::Seek(t) => ("seek", t),
            Press::Mute => ("mute", 0.0),
            Press::Full => ("full", 0.0),
        };
        self.call::<()>("mediaAct", |_, a| push!(a, n.0 as i32, k, v), 3);
        self.bar(n);
    }
}

fn draw(fonts: &plume::text::FontCx, f: Face, w: f32, k: f32) -> Arc<Bitmap> {
    let (paused, muted, at, dur, fill, pw, ph, video) = f;
    let mut c = Canvas::new(pw, ph);
    let mut op = |n: &str, a: &[f32], s: &str| c.op(fonts, n, a, s);
    op("setTransform", &[k, 0.0, 0.0, k, 0.0, 0.0], "");
    op("fillStyle", &[], if video { "#12151cc8" } else { "#1d212b" });
    op("fillRect", &[0.0, 0.0, w, BAR], "");
    op("fillStyle", &[], "#ffffff");
    if paused {
        op("beginPath", &[], "");
        op("moveTo", &[15.0, 12.0], "");
        op("lineTo", &[28.0, 20.0], "");
        op("lineTo", &[15.0, 28.0], "");
        op("closePath", &[], "");
        op("fill", &[], "");
    } else {
        op("fillRect", &[15.0, 12.0, 4.0, 16.0], "");
        op("fillRect", &[23.0, 12.0, 4.0, 16.0], "");
    }
    let (time, s, mute, full) = parts(w, video);
    if time > 50.0 {
        op("font", &[], "12px \"Segoe UI\", sans-serif");
        op("textBaseline", &[], "middle");
        let t = if dur >= 0 { format!("{} / {}", clock(at), clock(dur)) } else { clock(at) };
        op("fillText", &[42.0, 20.0, 98.0], &t);
    }
    if s.1 > s.0 + 8.0 {
        op("fillStyle", &[], "#ffffff55");
        op("fillRect", &[s.0, 18.5, s.1 - s.0, 3.0], "");
        op("fillStyle", &[], "#5ad1c8");
        op("fillRect", &[s.0, 18.5, fill as f32 / k, 3.0], "");
        op("beginPath", &[], "");
        op("arc", &[s.0 + fill as f32 / k, 20.0, 5.5, 0.0, std::f32::consts::TAU, 0.0], "");
        op("fill", &[], "");
    }
    op("strokeStyle", &[], "#ffffff");
    op("fillStyle", &[], "#ffffff");
    op("lineWidth", &[1.6], "");
    if full > mute {
        let x = mute + 9.0;
        op("beginPath", &[], "");
        for (i, q) in [(0.0, 17.0), (4.0, 17.0), (9.0, 12.5), (9.0, 27.5), (4.0, 23.0), (0.0, 23.0)].iter().enumerate() {
            op(if i == 0 { "moveTo" } else { "lineTo" }, &[x + q.0, q.1], "");
        }
        op("closePath", &[], "");
        op("fill", &[], "");
        op("beginPath", &[], "");
        if muted {
            for (a, b, c, d) in [(12.5, 16.5, 19.5, 23.5), (19.5, 16.5, 12.5, 23.5)] {
                op("moveTo", &[x + a, b], "");
                op("lineTo", &[x + c, d], "");
            }
        } else {
            op("arc", &[x + 10.0, 20.0, 4.0, -0.9, 0.9, 0.0], "");
            op("moveTo", &[x + 15.0, 14.0], "");
            op("arc", &[x + 10.0, 20.0, 7.8, -0.87, 0.87, 0.0], "");
        }
        op("stroke", &[], "");
    }
    if w > full {
        let x = full + 10.0;
        op("beginPath", &[], "");
        for p in [[0.0, 17.0, 0.0, 12.5, 5.0, 12.5], [11.0, 12.5, 16.0, 12.5, 16.0, 17.0], [16.0, 23.0, 16.0, 27.5, 11.0, 27.5], [5.0, 27.5, 0.0, 27.5, 0.0, 23.0]] {
            op("moveTo", &[x + p[0], p[1]], "");
            op("lineTo", &[x + p[2], p[3]], "");
            op("lineTo", &[x + p[4], p[5]], "");
        }
        op("stroke", &[], "");
    }
    c.bmp.clone()
}

impl View {
    /// Pass on what the players have to report. Call this after the host's waker was used.
    pub fn media(&self) {
        for (_, v) in self.s.kids() {
            v.media();
        }
        let all: Vec<NodeId> = self.s.media.borrow().keys().copied().collect();
        for n in all {
            let (tell, look, size) = {
                let mut v = self.s.media.borrow_mut();
                let Some(m) = v.get_mut(&n) else { continue };
                let s = m.player.status();
                let now = (s.ready, s.running, s.seeking, s.ended, s.error.is_some(), s.size, s.duration.to_bits());
                let old = std::mem::replace(&mut m.said, now);
                let look = m.watch && m.shown != s.shown;
                m.shown = s.shown;
                (old != now, look, (old.5 != s.size && s.size.0 > 0).then_some(s.size))
            };
            if let Some((w, h)) = size {
                let mut p = self.s.page.borrow_mut();
                p.images.videos.borrow_mut().entry(n).or_default().size = Some((w as f32, h as f32));
                p.invalidate();
            }
            if tell {
                self.s.call::<()>("mediaTick", |_, a| a.push_arg(n.0 as i32), 1);
            }
            if look {
                self.s.call::<()>("mediaFrame", |_, a| a.push_arg(n.0 as i32), 1);
            }
        }
    }
    /// The window has begun or stopped showing only this page.
    pub fn set_full(&self, on: bool) {
        for (_, v) in self.s.kids() {
            v.set_full(on);
        }
        if !on {
            let mut p = self.s.page.borrow_mut();
            while let Some(n) = p.doc.full() {
                p.doc.lower(n, Over::Full);
            }
        }
        if self.has_js() {
            self.s.call::<()>("fullDone", |_, a| a.push_arg(on), 1);
        }
    }
    pub fn is_full(&self) -> bool {
        self.s.page.borrow().doc.full().is_some()
    }
    /// Tell the script side about media elements that came or went.
    pub(crate) fn find_media(&self) {
        let s = &self.s;
        let v: Vec<i32> = {
            let p = s.page.borrow();
            if !p.doc.playing || s.players.0.replace(p.doc.version) == p.doc.version {
                return;
            }
            p.doc.descendants(NodeId::DOC).filter(|&n| p.doc.elem(n).is_some_and(|e| e.is(t::video) || e.is(t::audio))).map(|n| n.0 as i32).collect()
        };
        if v.is_empty() && s.players.1.borrow().is_empty() || !s.scripting || !s.boot() {
            return;
        }
        *s.players.1.borrow_mut() = v.clone();
        s.call::<()>("mediaFound", |_, a| a.push_arg(v), 1);
    }
    /// Whether anything is loading or playing: time matters.
    pub fn playing(&self) -> bool {
        !self.s.media_loads.borrow().is_empty() || self.s.media.borrow().values().any(|m| !m.player.idle()) || self.s.kids().iter().any(|k| k.1.playing())
    }
    /// Someone can hear something.
    pub fn audible(&self) -> bool {
        self.s.media.borrow().values().any(|m| m.said.1 && !m.muted && m.player.status().audio) || self.s.kids().iter().any(|k| k.1.audible())
    }
    /// Silence the page, whatever its players are set to. Pages cannot tell.
    pub fn hush(&self, on: bool) {
        self.s.shared.hush.set(on);
        for m in self.s.media.borrow().values() {
            m.player.gain(if on { 0.0 } else { m.gain });
        }
        for (_, v) in self.s.kids() {
            v.hush(on);
        }
    }
    /// Time until an animated image on the screen moves on.
    pub fn next_picture(&self) -> Option<std::time::Duration> {
        let own = self.s.page.borrow().images.next_move();
        self.s.kids().iter().filter_map(|k| k.1.next_picture()).chain(own).min()
    }
    /// Collect new pictures. Returns where they changed the page, in device pixels.
    pub fn pictures(&self, scale: f32) -> Option<IRect> {
        for (_, v) in self.s.kids() {
            if v.pictures(scale).is_some() {
                v.s.repaint.set(true);
            }
        }
        let mut area = self.s.page.borrow().images.advance();
        if self.s.media.borrow().is_empty() {
            return area;
        }
        let all: Vec<NodeId> = self.s.media.borrow().keys().copied().collect();
        for n in all {
            if self.has_bar(n) {
                self.s.bar(n);
            }
            let p = self.s.page.borrow();
            let r = p.video_rect(n).filter(|r| r.w >= 1.0 && r.h >= 1.0 && r.bottom() > 0.0 && r.right() > 0.0 && r.y < p.env.height && r.x < p.env.width && !self.s.hidden.get());
            let v = self.s.media.borrow();
            let Some(m) = v.get(&n) else { continue };
            let Some(r) = r else {
                m.player.target(0, 0);
                continue;
            };
            let q = snap(&Rect::new(r.x * scale, r.y * scale, r.w * scale, r.h * scale));
            m.player.target(q.w() as u32, q.h() as u32);
            if let Some(b) = m.player.picture() {
                p.images.videos.borrow_mut().entry(n).or_default().picture = Some(Arc::new(Bitmap { w: b.w, h: b.h, px: b.px.into_boxed_slice(), opaque: true }));
                let q = IRect::new(q.x0 - 1, q.y0 - 1, q.x1 + 1, q.y1 + 1);
                area = Some(area.map_or(q, |a| IRect::new(a.x0.min(q.x0), a.y0.min(q.y0), a.x1.max(q.x1), a.y1.max(q.y1))));
            }
        }
        area
    }
    fn has_bar(&self, n: NodeId) -> bool {
        self.s.media.borrow().get(&n).is_some_and(|m| m.face.is_some()) || self.s.has_controls(n)
    }
    /// The user has pressed a key or button here or on the page before: sound may start by itself.
    pub fn touched(&self) -> bool {
        self.s.touched.get()
    }
    pub fn touch(&self) {
        self.s.touched.set(true);
    }
}
