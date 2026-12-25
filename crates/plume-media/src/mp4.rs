//! Fragmented MP4 as Media Source Extensions append it: an initialization segment, then fragments,
//! cut into pieces of any size.

#[derive(Clone, Debug, PartialEq)]
pub enum Codec {
    /// The `avcC` record: sizes and parameter sets.
    H264(Vec<u8>),
    /// The AudioSpecificConfig.
    Aac(Vec<u8>),
}
#[derive(Clone, Debug)]
pub struct Track {
    pub id: u32,
    pub codec: Codec,
    pub scale: u32,
    pub size: (u32, u32),
    pub rate: u32,
    pub channels: u32,
    /// Defaults of `trex`: duration, size, flags.
    base: (u32, u32, u32),
    /// Media time at which the edit list starts the track.
    start: i64,
}
impl Track {
    pub fn video(&self) -> bool {
        matches!(self.codec, Codec::H264(_))
    }
}
/// One frame of video or a packet of sound. Times are in microseconds.
#[derive(Clone, Debug)]
pub struct Sample {
    pub track: u32,
    pub dts: i64,
    pub pts: i64,
    pub dur: i64,
    pub key: bool,
    pub data: Box<[u8]>,
}
#[derive(Debug)]
pub enum Event {
    /// Duration in microseconds, when the file says so.
    Init(Option<i64>, Vec<Track>),
    Sample(Sample),
}

fn u16_(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn u32_(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn u64_(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(o..o + 8)?.try_into().ok()?))
}

/// The boxes directly inside `b`.
struct Boxes<'a>(&'a [u8]);
impl<'a> Iterator for Boxes<'a> {
    type Item = (&'a [u8], &'a [u8]);
    fn next(&mut self) -> Option<Self::Item> {
        let b = self.0;
        let (mut n, mut head) = (u32_(b, 0)? as usize, 8);
        let kind = b.get(4..8)?;
        if n == 1 {
            (n, head) = (u64_(b, 8)? as usize, 16);
        } else if n == 0 {
            n = b.len();
        }
        let body = b.get(head..n)?;
        self.0 = &b[n..];
        Some((kind, body))
    }
}
fn child<'a>(b: &'a [u8], kind: &[u8]) -> Option<&'a [u8]> {
    Boxes(b).find(|x| x.0 == kind).map(|x| x.1)
}
fn path<'a>(b: &'a [u8], kinds: &[&[u8]]) -> Option<&'a [u8]> {
    kinds.iter().try_fold(b, |b, k| child(b, k))
}

/// The DecoderSpecificInfo of an `esds` box.
fn esds(b: &[u8]) -> Option<Vec<u8>> {
    fn walk(mut b: &[u8]) -> Option<Vec<u8>> {
        while b.len() > 2 {
            let tag = b[0];
            let (mut n, mut i) = (0usize, 1);
            loop {
                let c = *b.get(i)?;
                n = n << 7 | (c & 127) as usize;
                i += 1;
                if c & 128 == 0 {
                    break;
                }
            }
            let body = b.get(i..(i + n).min(b.len()))?;
            let inner = match tag {
                3 => {
                    let f = *body.get(2)?;
                    let skip = 3 + if f & 128 != 0 { 2 } else { 0 } + if f & 64 != 0 { 1 + *body.get(3)? as usize } else { 0 } + if f & 32 != 0 { 2 } else { 0 };
                    walk(body.get(skip..)?)
                }
                4 => walk(body.get(13..)?),
                5 => Some(body.to_vec()),
                _ => None,
            };
            if inner.is_some() {
                return inner;
            }
            b = &b[(i + n).min(b.len())..];
        }
        None
    }
    walk(b.get(4..)?)
}

fn track(b: &[u8], movie: u32) -> Option<Track> {
    let tkhd = child(b, b"tkhd")?;
    let id = u32_(tkhd, if tkhd[0] == 1 { 20 } else { 12 })?;
    let mdia = child(b, b"mdia")?;
    let mdhd = child(mdia, b"mdhd")?;
    let scale = u32_(mdhd, if mdhd[0] == 1 { 20 } else { 12 })?.max(1);
    let stsd = path(mdia, &[b"minf", b"stbl", b"stsd"])?;
    let mut t = Track { id, codec: Codec::Aac(vec![]), scale, size: (0, 0), rate: 0, channels: 0, base: (0, 0, 0), start: 0 };
    let known = Boxes(stsd.get(8..)?).any(|(kind, e)| {
        match kind {
            b"avc1" | b"avc3" => {
                let Some(c) = e.get(78..).and_then(|x| child(x, b"avcC")) else { return false };
                t.size = (u16_(e, 24).unwrap_or(0) as u32, u16_(e, 26).unwrap_or(0) as u32);
                t.codec = Codec::H264(c.to_vec());
            }
            b"mp4a" => {
                let Some(c) = e.get(28..).and_then(|x| child(x, b"esds")).and_then(esds) else { return false };
                t.channels = u16_(e, 16).unwrap_or(2) as u32;
                t.rate = u32_(e, 24).unwrap_or(0) >> 16;
                t.codec = Codec::Aac(c);
            }
            _ => return false,
        }
        true
    });
    if let Some(e) = path(b, &[b"edts", b"elst"]) {
        let long = e[0] == 1;
        let mut o = 8;
        let mut wait = 0;
        for _ in 0..u32_(e, 4)? {
            let (d, m) = if long { (u64_(e, o)? as i64, u64_(e, o + 8)? as i64) } else { (u32_(e, o)? as i64, u32_(e, o + 4)? as i32 as i64) };
            o += if long { 20 } else { 12 };
            if m >= 0 {
                t.start = m - wait * scale as i64 / movie.max(1) as i64;
                break;
            }
            wait += d;
        }
    }
    known.then_some(t)
}

/// Where the samples of a fragment are: offsets from the start of its `moof`.
struct Piece {
    at: u64,
    len: u32,
    s: Sample,
}

/// Cuts what is appended into samples.
#[derive(Default)]
pub struct Parser {
    buf: Vec<u8>,
    /// Bytes dropped from the front of `buf` since the start.
    gone: u64,
    tracks: Vec<Track>,
    left: std::collections::VecDeque<Piece>,
    /// End of the `mdat` being read.
    mdat: u64,
}
impl Parser {
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }
    /// Forget half-read boxes, as `abort()` and `changeType()` ask.
    pub fn reset(&mut self) {
        self.buf.clear();
        self.left.clear();
        self.mdat = 0;
        self.gone = 0;
    }
    fn skip(&mut self, to: u64) {
        let n = ((to - self.gone) as usize).min(self.buf.len());
        self.buf.drain(..n);
        self.gone += n as u64;
    }

    pub fn push(&mut self, d: &[u8], out: &mut Vec<Event>) -> Result<(), &'static str> {
        self.buf.extend_from_slice(d);
        loop {
            // Samples whose bytes have arrived.
            let end = self.gone + self.buf.len() as u64;
            while let Some(p) = self.left.front() {
                if p.at < self.gone {
                    self.left.pop_front();
                    continue;
                }
                if p.at + p.len as u64 > end {
                    break;
                }
                let mut p = self.left.pop_front().unwrap();
                let o = (p.at - self.gone) as usize;
                p.s.data = self.buf[o..o + p.len as usize].into();
                out.push(Event::Sample(p.s));
            }
            if self.mdat > self.gone {
                let keep = self.left.front().map_or(self.mdat, |p| p.at.min(self.mdat));
                self.skip(keep);
                if self.gone < self.mdat {
                    return Ok(());
                }
            }
            let Some(n) = u32_(&self.buf, 0) else { return Ok(()) };
            let Some(kind) = self.buf.get(4..8).map(|k| <[u8; 4]>::try_from(k).unwrap()) else { return Ok(()) };
            let (n, head) = if n == 1 {
                let Some(n) = u64_(&self.buf, 8) else { return Ok(()) };
                (n, 16)
            } else {
                (n as u64, 8)
            };
            const TOP: &[u8] = b"ftypstypsidxssixmoovmoofmframdatfreeskipemsgprftpdinmetauuidblocwide";
            if n < head || !TOP.chunks(4).any(|k| k == kind) {
                return Err("bad box size");
            }
            if &kind == b"mdat" {
                self.mdat = self.gone + n;
                // Step over the header so that this box is not met again.
                self.skip(self.gone + head);
                continue;
            }
            if n > 64 << 20 {
                return Err("box too large");
            }
            if (self.buf.len() as u64) < n {
                return Ok(());
            }
            let whole: Vec<u8> = self.buf[..n as usize].to_vec();
            let body = &whole[head as usize..];
            match &kind {
                b"moov" => {
                    let mvhd = child(body, b"mvhd").ok_or("no mvhd")?;
                    let (ms, d) = if mvhd.first() == Some(&1) { (u32_(mvhd, 20), u64_(mvhd, 24)) } else { (u32_(mvhd, 12), u32_(mvhd, 16).map(|d| if d == u32::MAX { 0 } else { d as u64 })) };
                    let ms = ms.unwrap_or(1).max(1);
                    let mut d = d.filter(|d| *d > 0 && *d != u64::MAX);
                    self.tracks = Boxes(body).filter(|b| b.0 == b"trak").filter_map(|b| track(b.1, ms)).collect();
                    if let Some(x) = child(body, b"mvex") {
                        if let Some(h) = child(x, b"mehd") {
                            d = if h.first() == Some(&1) { u64_(h, 4) } else { u32_(h, 4).map(|v| v as u64) }.filter(|d| *d > 0).or(d);
                        }
                        for (_, t) in Boxes(x).filter(|b| b.0 == b"trex") {
                            if let Some(k) = self.tracks.iter_mut().find(|k| Some(k.id) == u32_(t, 4)) {
                                k.base = (u32_(t, 12).unwrap_or(0), u32_(t, 16).unwrap_or(0), u32_(t, 20).unwrap_or(0));
                            }
                        }
                    }
                    if self.tracks.is_empty() {
                        return Err("no track this browser can decode");
                    }
                    out.push(Event::Init(d.map(|d| (d as i128 * 1_000_000 / ms as i128) as i64), self.tracks.clone()));
                }
                b"moof" => {
                    if self.tracks.is_empty() {
                        return Err("media before the initialization segment");
                    }
                    self.left.clear();
                    let mut v = vec![];
                    self.fragment(body, &mut v).ok_or("bad fragment")?;
                    v.sort_by_key(|p| p.at);
                    self.left = v.into();
                }
                _ => {}
            }
            let to = self.gone + n;
            self.skip(to);
        }
    }

    fn fragment(&self, b: &[u8], out: &mut Vec<Piece>) -> Option<()> {
        for (_, traf) in Boxes(b).filter(|x| x.0 == b"traf") {
            let h = child(traf, b"tfhd")?;
            let fl = u32_(h, 0)? & 0xff_ffff;
            let id = u32_(h, 4)?;
            let Some(t) = self.tracks.iter().find(|t| t.id == id) else { continue };
            let mut o = 8;
            let mut base = self.gone;
            if fl & 1 != 0 {
                base = u64_(h, o)?;
                o += 8;
            }
            if fl & 2 != 0 {
                o += 4;
            }
            let mut field = |bit: u32, or: u32| if fl & bit != 0 { let v = u32_(h, o); o += 4; v } else { Some(or) };
            let (dur, size, flags) = (field(8, t.base.0)?, field(16, t.base.1)?, field(32, t.base.2)?);
            let mut time = match child(traf, b"tfdt") {
                Some(d) if d.first() == Some(&1) => u64_(d, 4)? as i64,
                Some(d) => u32_(d, 4)? as i64,
                None => 0,
            };
            let mut at = base;
            for (_, r) in Boxes(traf).filter(|x| x.0 == b"trun") {
                let fl = u32_(r, 0)? & 0xff_ffff;
                let n = u32_(r, 4)?;
                let mut o = 8;
                if fl & 1 != 0 {
                    at = base.checked_add_signed(u32_(r, o)? as i32 as i64)?;
                    o += 4;
                }
                let first = if fl & 4 != 0 { o += 4; Some(u32_(r, o - 4)?) } else { None };
                for i in 0..n {
                    let mut field = |bit: u32, or: u32| if fl & bit != 0 { let v = u32_(r, o); o += 4; v } else { Some(or) };
                    let (d, s) = (field(0x100, dur)?, field(0x200, size)?);
                    let f = field(0x400, first.filter(|_| i == 0).unwrap_or(flags))?;
                    let c = field(0x800, 0)? as i32 as i64;
                    let us = |v: i64| (v as i128 * 1_000_000 / t.scale as i128) as i64;
                    let (a, z) = (time - t.start, time - t.start + d as i64);
                    let s_ = Sample { track: id, dts: us(a), pts: us(a + c), dur: us(z) - us(a), key: !t.video() || f & 0x1_0000 == 0, data: Box::new([]) };
                    out.push(Piece { at, len: s, s: s_ });
                    at += s as u64;
                    time += d as i64;
                }
            }
        }
        Some(())
    }
}
