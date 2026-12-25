//! Playing sound and video: everything between the bytes a page appends and the pictures and
//! samples that come out in time. Each player runs on a thread of its own.
pub mod buffer;
pub mod mp4;
pub mod picture;
mod stretch;
#[cfg(windows)]
#[path = "win.rs"]
mod sys;
#[cfg(not(windows))]
#[path = "none.rs"]
mod sys;

use buffer::{overlap, Frames};
use mp4::{Event, Parser, Track};
pub use picture::{Picture, Yuv};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use stretch::Stretch;
use sys::{Decoder, Out, Reader, Session, Speaker};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sound {
    pub rate: u32,
    pub channels: usize,
}
/// Interleaved samples.
pub struct Block {
    pub sound: Sound,
    pub data: Vec<f32>,
}
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// (H.264, AAC): what the system can decode.
pub fn decoders() -> (bool, bool) {
    static D: OnceLock<(bool, bool)> = OnceLock::new();
    *D.get_or_init(|| std::thread::spawn(|| (sys::has_h264(), sys::has_aac())).join().unwrap_or((false, false)))
}

/// Memory for coded frames, per track.
const VIDEO_ROOM: usize = 64 << 20;
const AUDIO_ROOM: usize = 6 << 20;
/// Decoded pictures kept ready.
const AHEAD: usize = 4;

#[derive(Clone, Debug, Default)]
pub struct Status {
    /// `readyState` of the media element.
    pub ready: u8,
    pub time: f64,
    pub duration: f64,
    /// Time is moving.
    pub running: bool,
    pub seeking: bool,
    pub ended: bool,
    pub size: (u32, u32),
    pub video: bool,
    pub audio: bool,
    pub error: Option<String>,
    pub shown: u32,
    pub dropped: u32,
}

struct Lane {
    track: Track,
    frames: Frames,
}
struct Source {
    id: u32,
    parser: Parser,
    lanes: Vec<Lane>,
}
#[derive(Default)]
struct State {
    sources: Vec<Source>,
    ids: u32,
    file: Option<Vec<u8>>,
    /// Spans, size, and streams of a file being played.
    whole: Option<i64>,
    closing: bool,
    play: bool,
    rate: f64,
    gain: f32,
    target: (u32, u32),
    seek: Option<i64>,
    complete: bool,
    duration: Option<i64>,
    /// The duration as it was set, while it stands.
    exact: Option<(i64, f64)>,
    /// The clock: a position and since when it moves.
    at: i64,
    since: Option<Instant>,
    ready: u8,
    seeking: bool,
    ended: bool,
    size: (u32, u32),
    has: (bool, bool),
    error: Option<String>,
    picture: Option<Picture>,
    /// The decoded picture that is on screen.
    raw: Option<Arc<Yuv>>,
    serial: u64,
    dropped: u32,
    /// Nothing happens until someone asks for something.
    idle: bool,
}
impl State {
    fn now(&self) -> i64 {
        self.at + self.since.map_or(0, |s| (s.elapsed().as_micros() as f64 * self.rate) as i64)
    }
    fn lane(&mut self, video: bool) -> Option<&mut Lane> {
        self.sources.iter_mut().flat_map(|s| &mut s.lanes).find(|l| l.track.video() == video)
    }
    fn end(&mut self) -> i64 {
        let last = self.sources.iter_mut().flat_map(|s| &mut s.lanes).filter_map(|l| l.frames.ranges().last().map(|r| r.1)).max();
        self.whole.or(last).unwrap_or(0)
    }
    fn buffered(&mut self) -> Vec<(i64, i64)> {
        if let Some(d) = self.whole {
            return vec![(0, d)];
        }
        let (complete, end) = (self.complete, self.end());
        let mut all: Option<Vec<(i64, i64)>> = None;
        for l in self.sources.iter_mut().flat_map(|s| &mut s.lanes) {
            let mut r = l.frames.ranges().to_vec();
            if let Some(x) = r.last_mut().filter(|_| complete) {
                x.1 = end;
            }
            all = Some(match all {
                Some(a) => overlap(&a, &r),
                None => r,
            });
        }
        all.unwrap_or_default()
    }
}

struct Shared {
    st: Mutex<State>,
    cv: Condvar,
    wake: Wake,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Debug, PartialEq)]
pub enum AppendError {
    /// The data makes no sense.
    Bad(String),
    /// No room; remove something first.
    Full,
}

/// What a media element plays. Dropping it stops everything.
pub struct Player(Arc<Shared>);
impl Drop for Player {
    fn drop(&mut self) {
        self.0.lock().closing = true;
        self.0.cv.notify_all();
    }
}
fn us(s: f64) -> i64 {
    (s * 1e6).round().clamp(-9e15, 9e15) as i64
}
impl Player {
    /// `wake` is called from the player's thread when there is a new picture or status.
    pub fn new(wake: Wake) -> Player {
        let sh = Arc::new(Shared { st: Mutex::new(State { rate: 1.0, gain: 1.0, ..Default::default() }), cv: Condvar::new(), wake });
        let s = sh.clone();
        let _ = std::thread::Builder::new().name("media".into()).spawn(move || {
            let on = Session::new();
            if on.is_none() {
                s.lock().error = Some("no media support".into());
            }
            Worker::new(&s).run();
        });
        Player(sh)
    }
    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let r = {
            let mut s = self.0.lock();
            s.idle = false;
            f(&mut s)
        };
        self.0.cv.notify_all();
        r
    }
    /// Play a complete file.
    pub fn load(&self, d: Vec<u8>) {
        self.with(|s| s.file = Some(d));
    }
    pub fn add_source(&self) -> u32 {
        self.with(|s| {
            s.ids += 1;
            s.sources.push(Source { id: s.ids, parser: Parser::default(), lanes: vec![] });
            s.ids
        })
    }
    pub fn remove_source(&self, id: u32) {
        self.with(|s| {
            s.sources.retain(|x| x.id != id);
            if s.has != (false, false) {
                s.has = (s.lane(true).is_some(), s.lane(false).is_some());
            }
        });
    }
    /// Append bytes to a source buffer. Times get `offset` added and must fall within `window` (s).
    /// In sequence mode `group` is where the next group starts; the offset used is returned.
    pub fn append(&self, id: u32, d: &[u8], offset: f64, window: (f64, f64), group: Option<f64>) -> Result<(f64, f64), AppendError> {
        let r = self.with(|s| {
            let now = s.now();
            let mut offset = us(offset);
            let mut top = i64::MIN;
            let Some(src) = s.sources.iter_mut().find(|x| x.id == id) else { return Err(AppendError::Bad("no such buffer".into())) };
            for l in &mut src.lanes {
                let room = if l.track.video() { VIDEO_ROOM } else { AUDIO_ROOM };
                if l.frames.bytes + d.len() > room {
                    l.frames.evict(now - 3_000_000);
                    if l.frames.bytes + d.len() > room {
                        return Err(AppendError::Full);
                    }
                }
            }
            let mut ev = vec![];
            let r = src.parser.push(d, &mut ev);
            let mut size = None;
            let mut length = None;
            // Sequence mode: the earliest frame starts the group.
            let first = ev.iter().filter_map(|e| if let Event::Sample(x) = e { Some(x.pts) } else { None }).min();
            if let (Some(g), Some(f)) = (group, first) {
                offset = us(g) - f;
            }
            for e in ev {
                match e {
                    Event::Init(d, tracks) => {
                        length = Some(d);
                        for t in tracks {
                            if t.video() {
                                size = Some(t.size);
                            }
                            match src.lanes.iter_mut().find(|l| l.track.video() == t.video()) {
                                Some(l) => {
                                    l.track = t;
                                    l.frames.restart();
                                }
                                None => src.lanes.push(Lane { track: t, frames: Frames::new() }),
                            }
                        }
                    }
                    Event::Sample(mut x) => {
                        x.pts += offset;
                        x.dts += offset;
                        let Some(l) = src.lanes.iter_mut().find(|l| l.track.id == x.track) else { continue };
                        if l.frames.jumps(&x) {
                            l.frames.restart();
                        }
                        if x.pts + x.dur <= 0 || x.pts < us(window.0) || x.pts + x.dur > us(window.1) {
                            l.frames.restart();
                            continue;
                        }
                        top = top.max(x.pts + x.dur);
                        l.frames.add(x);
                    }
                }
            }
            if let Some(d) = length {
                if s.duration.is_none() {
                    s.duration = Some(d.unwrap_or(i64::MAX));
                }
                s.size = size.unwrap_or(s.size);
                // Nothing starts before every buffer has said what it holds.
                if s.sources.iter().all(|x| !x.lanes.is_empty()) {
                    s.has = (s.lane(true).is_some(), s.lane(false).is_some());
                    s.ready = s.ready.max(1);
                }
            }
            if s.duration.is_some_and(|d| d < top) {
                s.duration = Some(top);
            }
            r.map_err(|e| AppendError::Bad(e.into()))?;
            Ok((offset as f64 / 1e6, if top == i64::MIN { f64::NAN } else { top as f64 / 1e6 }))
        });
        r
    }
    /// Forget a half-appended segment.
    pub fn abort(&self, id: u32) {
        self.with(|s| {
            if let Some(x) = s.sources.iter_mut().find(|x| x.id == id) {
                x.parser.reset();
                x.lanes.iter_mut().for_each(|l| l.frames.restart());
            }
        });
    }
    pub fn remove(&self, id: u32, a: f64, b: f64) {
        self.with(|s| {
            if let Some(x) = s.sources.iter_mut().find(|x| x.id == id) {
                x.lanes.iter_mut().for_each(|l| l.frames.remove(us(a), us(b)));
            }
        });
    }
    /// Spans in seconds, of one source buffer or of what can be played.
    pub fn buffered(&self, id: Option<u32>) -> Vec<f64> {
        let mut s = self.0.lock();
        let v = match id {
            None => s.buffered(),
            Some(id) => {
                let complete = s.complete;
                let end = s.sources.iter_mut().filter(|x| x.id == id).flat_map(|x| &mut x.lanes).filter_map(|l| l.frames.ranges().last().map(|r| r.1)).max().unwrap_or(0);
                let mut all: Option<Vec<(i64, i64)>> = None;
                for l in s.sources.iter_mut().filter(|x| x.id == id).flat_map(|x| &mut x.lanes) {
                    let mut r = l.frames.ranges().to_vec();
                    if let Some(x) = r.last_mut().filter(|_| complete) {
                        x.1 = end;
                    }
                    all = Some(all.map_or(r.clone(), |a| overlap(&a, &r)));
                }
                all.unwrap_or_default()
            }
        };
        v.into_iter().flat_map(|(a, b)| [a.max(0) as f64 / 1e6, b as f64 / 1e6]).collect()
    }
    /// Whether everything has been appended.
    pub fn complete(&self, on: bool) {
        self.with(|s| {
            s.complete = on;
            if on {
                let e = s.end();
                s.duration = Some(e);
            }
        });
    }
    pub fn set_duration(&self, d: f64) {
        self.with(|s| {
            s.duration = if d.is_nan() { None } else if d.is_infinite() { Some(i64::MAX) } else { Some(us(d)) };
            s.exact = s.duration.map(|v| (v, d));
        });
    }
    pub fn play(&self, on: bool) {
        self.with(|s| s.play = on);
    }
    pub fn seek(&self, t: f64) {
        self.with(|s| {
            let t = us(t).clamp(0, s.duration.unwrap_or(i64::MAX));
            s.seek = Some(t);
            (s.at, s.since, s.seeking, s.ended) = (t, None, true, false);
        });
    }
    pub fn rate(&self, r: f64) {
        self.with(|s| {
            s.at = s.now();
            s.since = s.since.map(|_| Instant::now());
            s.rate = r.clamp(0.0625, 16.0);
        });
    }
    pub fn gain(&self, g: f32) {
        self.with(|s| s.gain = g);
    }
    /// The size in device pixels at which pictures are wanted; zero when nothing is on screen.
    pub fn target(&self, w: u32, h: u32) {
        if self.0.lock().target != (w, h) {
            self.with(|s| s.target = (w, h));
        }
    }
    /// The newest picture, if it has not been taken yet.
    pub fn picture(&self) -> Option<Picture> {
        self.0.lock().picture.take()
    }
    pub fn has_picture(&self) -> bool {
        self.0.lock().picture.is_some()
    }
    /// The picture on screen in any size, for drawing it elsewhere.
    pub fn snapshot(&self, w: u32, h: u32) -> Option<Picture> {
        let y = self.0.lock().raw.clone();
        y.map(|y| y.picture(w, h))
    }
    /// All that was asked for has been done and nothing is playing.
    pub fn idle(&self) -> bool {
        self.0.lock().idle
    }
    pub fn status(&self) -> Status {
        let s = self.0.lock();
        let d = match s.duration {
            None => f64::NAN,
            Some(i64::MAX) => f64::INFINITY,
            Some(d) => s.exact.filter(|e| e.0 == d).map_or(d as f64 / 1e6, |e| e.1),
        };
        let t = s.now() as f64 / 1e6;
        Status {
            ready: s.ready,
            time: if d.is_nan() { t } else { t.min(d) },
            duration: d,
            running: s.since.is_some(),
            seeking: s.seeking,
            ended: s.ended,
            size: s.size,
            video: s.has.0,
            audio: s.has.1,
            error: s.error.clone(),
            shown: s.serial as u32,
            dropped: s.dropped,
        }
    }
}

#[derive(PartialEq)]
enum Got {
    Some,
    /// Not appended yet.
    Wait,
    End,
}

struct Worker<'a> {
    sh: &'a Shared,
    reader: Option<Reader>,
    video: Option<(Track, Decoder)>,
    audio: Option<(Track, Decoder)>,
    /// Decode time and end of the last frame given to each decoder.
    vpos: Option<(i64, i64)>,
    apos: Option<(i64, i64)>,
    pics: VecDeque<(i64, Yuv)>,
    /// The picture on screen, and the size it was made for.
    last: Option<(Arc<Yuv>, (u32, u32))>,
    sound: Stretch,
    speaker: Option<Speaker>,
    /// When opening the speaker failed; it is tried again after a while.
    silent: Option<Instant>,
    /// Media time at the end of what was written to the speaker.
    heard: i64,
    drained: (bool, bool),
    /// Pictures before this are not shown: the target of the last seek.
    from: i64,
    starved: bool,
    said: (u8, bool, bool, bool, bool, u64),
}
impl<'a> Worker<'a> {
    fn new(sh: &'a Shared) -> Self {
        Worker {
            sh,
            reader: None,
            video: None,
            audio: None,
            vpos: None,
            apos: None,
            pics: Default::default(),
            last: None,
            sound: Stretch::default(),
            speaker: None,
            silent: None,
            heard: 0,
            drained: (false, false),
            from: 0,
            starved: false,
            said: Default::default(),
        }
    }

    fn run(&mut self) {
        loop {
            let mut s = self.sh.lock();
            if s.closing {
                return;
            }
            if let Some(d) = s.file.take() {
                drop(s);
                self.open(d);
                continue;
            }
            if let Some(t) = s.seek.take() {
                (s.at, s.since) = (t, None);
                drop(s);
                self.jump(t);
                continue;
            }
            let has = s.has;
            let (play, rate, gain, target) = (s.play, s.rate, s.gain, s.target);
            drop(s);
            if has == (false, false) {
                self.tell();
                let mut s = self.sh.lock();
                if s.seek.is_none() && s.file.is_none() && !s.closing && s.has == (false, false) {
                    s.idle = true;
                    drop(self.sh.cv.wait_timeout(s, Duration::from_secs(5)));
                }
                continue;
            }

            // Decode ahead.
            let now = self.sh.lock().now();
            let mut busy = false;
            if has.0 {
                let mut turns = 0;
                while (self.pics.len() < AHEAD || self.pics.back().is_some_and(|p| p.0 < self.from)) && !self.drained.0 && turns < 12 {
                    turns += 1;
                    match self.more(true, now) {
                        Got::Some => busy = true,
                        Got::Wait => break,
                        Got::End => self.drained.0 = true,
                    }
                    // Only the newest picture at or before the target of a seek matters.
                    while self.pics.len() > 1 && self.pics[1].0 <= self.from {
                        self.pics.pop_front();
                    }
                }
            }
            if has.1 {
                while self.sound.queued() < 0.25 * rate.max(1.0) && !self.drained.1 {
                    match self.more(false, now) {
                        Got::Some => busy = true,
                        Got::Wait => break,
                        Got::End => self.drained.1 = true,
                    }
                }
            }

            // Something to show before saying that there is.
            if self.last.is_none() {
                if let Some(p) = self.pics.pop_front() {
                    self.show(p.1, target);
                }
            }

            // What can happen at this point in time.
            let mut s = self.sh.lock();
            if s.seek.is_some() || s.file.is_some() || s.closing {
                continue;
            }
            let now = s.now();
            let end = s.end();
            let done = s.whole.is_some() || s.complete;
            let ahead = s.buffered().iter().find(|r| r.0 <= now + 100_000 && now < r.1).map(|r| r.1 - now);
            let over = done && now >= end - 1000;
            let pic = !has.0 || self.drained.0 || !self.pics.is_empty() || self.last.is_some() && !s.seeking;
            let ready = match ahead {
                _ if over || s.whole.is_some() => 4,
                Some(a) if a > 2_500_000 || done => 4,
                Some(a) if a > if self.starved { 400_000 } else { 60_000 } => 3,
                Some(_) => 2,
                None => 1,
            };
            let ready = if ready > 1 && !pic { 1 } else { ready };
            s.ready = ready;
            self.starved = ready < 3;
            if s.seeking && ready >= 2 && (!has.1 || self.sound.queued() > 0.0 || self.drained.1 || ready == 2) {
                s.seeking = false;
            }
            if over && !s.seeking && !s.ended && s.play {
                (s.at, s.since, s.ended) = (end, None, true);
            }
            let go = play && !s.seeking && !s.ended && ready >= 3;
            if go && s.since.is_none() {
                s.since = Some(Instant::now());
            } else if !go && s.since.is_some() {
                (s.at, s.since) = (now, None);
            }
            drop(s);

            // Sound, and the clock that follows it.
            if has.1 {
                self.play_sound(go, rate, gain);
            }
            // The picture for this moment.
            let mut next = Duration::from_millis(if go { 10 } else { 2000 });
            if has.0 {
                let now = self.sh.lock().now();
                let mut hit = None;
                while self.pics.front().is_some_and(|p| p.0 <= now + 2000 ) {
                    if hit.replace(self.pics.pop_front().unwrap().1).is_some() && go {
                        self.sh.lock().dropped += 1;
                    }
                    busy = true;
                }
                if let Some(p) = self.pics.front().filter(|_| go) {
                    next = next.min(Duration::from_micros(((p.0 - now).max(0) as f64 / rate) as u64));
                }
                match hit {
                    Some(y) => self.show(y, target),
                    None => self.fit(target),
                }
            }
            self.tell();
            let mut s = self.sh.lock();
            let still = s.seek.is_none() && s.file.is_none() && !s.closing && s.play == play && s.target == target && s.rate == rate;
            if still && !(busy && self.pics.len() < AHEAD && has.0 && !go) && !next.is_zero() {
                s.idle = !go;
                drop(self.sh.cv.wait_timeout(s, next.max(Duration::from_millis(1))));
            }
        }
    }

    fn show(&mut self, y: Yuv, target: (u32, u32)) {
        let y = Arc::new(y);
        self.last = Some((y.clone(), (0, 0)));
        let mut s = self.sh.lock();
        s.raw = Some(y);
        s.serial += 1;
        drop(s);
        self.fit(target);
    }
    /// Make the picture on screen for the size it is shown at.
    fn fit(&mut self, target: (u32, u32)) {
        if let Some((y, made)) = self.last.as_mut().filter(|l| target.0 > 0 && l.1 != target) {
            let p = y.picture(target.0, target.1);
            *made = target;
            self.sh.lock().picture = Some(p);
            self.said.5 = 0;
        }
    }

    /// Wake the page when something it reports has changed.
    fn tell(&mut self) {
        let s = self.sh.lock();
        let now = (s.ready, s.since.is_some(), s.seeking, s.ended, s.error.is_some(), s.serial);
        drop(s);
        if std::mem::replace(&mut self.said, now) != now {
            (self.sh.wake)();
        }
    }

    fn open(&mut self, d: Vec<u8>) {
        let r = Reader::new(&d);
        drop(d);
        let mut s = self.sh.lock();
        match &r {
            Some(r) => {
                s.has = (r.video, r.audio);
                s.size = r.size;
                s.duration = r.duration;
                s.whole = Some(r.duration.unwrap_or(0));
            }
            None => s.error = Some("the system cannot decode this file".into()),
        }
        self.reader = r;
    }

    fn jump(&mut self, t: i64) {
        if let Some(r) = &mut self.reader {
            r.seek(t);
        }
        for d in [&mut self.video, &mut self.audio].into_iter().flatten() {
            d.1.flush();
        }
        self.pics.clear();
        self.sound.clear();
        if let Some(s) = &mut self.speaker {
            s.clear();
        }
        (self.vpos, self.apos, self.drained, self.from, self.heard) = (None, None, (false, false), t, t);
    }

    fn take(&mut self, out: Vec<Out>) {
        for o in out {
            match o {
                Out::Picture(t, y) => {
                    let i = self.pics.iter().rposition(|p| p.0 <= t).map_or(0, |i| i + 1);
                    self.pics.insert(i, (t, y));
                }
                Out::Sound(t, mut b) => {
                    let n = b.sound.channels.max(1);
                    let skip = ((self.from - t).max(0) as f64 * b.sound.rate as f64 / 1e6) as usize * n;
                    if skip >= b.data.len() {
                        continue;
                    }
                    b.data.drain(..skip);
                    if self.sound.queued() == 0.0 && self.speaker.as_ref().is_none_or(|s| s.pending() == Some(0)) {
                        self.heard = t.max(self.from);
                    }
                    self.sound.push(b);
                }
            }
        }
    }

    /// Give one more frame to a decoder.
    fn more(&mut self, video: bool, now: i64) -> Got {
        let mut out = vec![];
        if let Some(r) = &mut self.reader {
            return match r.next(video) {
                Some(o) => {
                    self.take(vec![o]);
                    Got::Some
                }
                None => Got::End,
            };
        }
        let pos = if video { self.vpos } else { self.apos };
        let mut s = self.sh.lock();
        let complete = s.complete;
        let Some(l) = s.lane(video) else { return Got::Wait };
        let f = match pos {
            None => l.frames.entry(self.from),
            Some((d, end)) => {
                let n = l.frames.after(d);
                // When decoding is far behind, go on from a later key frame.
                let late = n.is_some_and(|n| video && n.pts < now - 700_000);
                let n = if late { l.frames.entry(now).filter(|k| k.dts > d).or(n) } else { n };
                n.filter(|n| n.dts <= end + 200_000 || n.pts <= now + 100_000)
            }
        };
        let track = l.track.clone();
        let f = match f {
            Some(f) if pos.is_some() || f.pts + f.dur > self.from || video => f.clone(),
            Some(f) => match l.frames.after(f.dts.max(self.from - 60_000)) {
                Some(f) => f.clone(),
                None => return Got::Wait,
            },
            None if complete && pos.is_some() => {
                let slot = if video { &mut self.video } else { &mut self.audio };
                drop(s);
                if let Some(d) = slot {
                    d.1.finish(&mut out);
                }
                self.take(out);
                return Got::End;
            }
            None => return Got::Wait,
        };
        drop(s);
        let slot = if video { &mut self.video } else { &mut self.audio };
        if slot.as_ref().is_none_or(|x| x.0.codec != track.codec || x.0.size != track.size) {
            if let Some(d) = slot {
                d.1.finish(&mut out);
            }
            *slot = Decoder::new(&track.codec, track.size, track.rate, track.channels).map(|d| (track, d));
        }
        match slot {
            Some(d) => d.1.decode(&f.data, f.pts, f.dur, f.key, &mut out),
            None => {
                self.sh.lock().error = Some("the system has no decoder for this".into());
                return Got::End;
            }
        }
        *(if video { &mut self.vpos } else { &mut self.apos }) = Some((f.dts, f.dts + f.dur));
        self.take(out);
        Got::Some
    }

    fn play_sound(&mut self, go: bool, rate: f64, gain: f32) {
        let Some(want) = self.sound.sound() else { return };
        if self.speaker.as_ref().is_none_or(|s| s.sound != want || s.pending().is_none()) && self.silent.is_none_or(|t| t.elapsed().as_secs() > 3) {
            self.speaker = Speaker::new(want);
            self.silent = self.speaker.is_none().then(Instant::now);
        }
        let Some(sp) = &mut self.speaker else {
            // No device: the clock runs by itself and the sound is thrown away.
            let now = self.sh.lock().now();
            let mut end = self.heard;
            while go && end < now {
                let d = self.sound.pull(1024, 1.0);
                if d.is_empty() {
                    break;
                }
                end += (d.len() / want.channels) as i64 * 1_000_000 / want.rate as i64;
            }
            self.heard = end;
            return;
        };
        if go {
            loop {
                let room = sp.room().min(4096);
                if room < 256 {
                    break;
                }
                let d = self.sound.pull(room, rate);
                if d.is_empty() {
                    break;
                }
                sp.write(&d, gain);
                self.heard += ((d.len() / want.channels) as f64 * rate * 1e6 / want.rate as f64) as i64;
            }
        }
        sp.run(go);
        let left = sp.pending().unwrap_or(0);
        if go && left > 0 {
            let real = self.heard - (left as f64 * rate * 1e6 / want.rate as f64) as i64;
            let mut s = self.sh.lock();
            if s.since.is_some() && s.seek.is_none() {
                let off = real - s.now();
                s.at += if off.abs() > 60_000 { off } else { off / 16 };
            }
        }
    }
}
