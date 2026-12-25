//! Moving pictures in image files: GIF, animated PNG and animated WebP.
//!
//! Frames are decoded one at a time when they are due. Only the current one is kept.
use crate::paint::raster;
use crate::paint::list::Bitmap;
use image::{AnimationDecoder, Frames, ImageDecoder};
use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Anim {
    data: Arc<[u8]>,
    frames: Option<Frames<'static>>,
    pub now: Arc<Bitmap>,
    delay: Duration,
    since: Option<Instant>,
    /// Rounds still to play, this one included; `None` for ever.
    left: Option<u32>,
    /// Pictures shown in this round.
    count: u32,
}
/// What a step did.
#[derive(PartialEq, Debug)]
pub enum Step {
    Same,
    Changed,
    /// There is only one picture: nothing will ever move.
    Still,
}

fn find(d: &[u8], w: &[u8]) -> bool {
    d.windows(w.len()).any(|x| x == w)
}
/// Whether a file may hold more than one picture. Cheap; may say yes for a GIF with a single one.
pub fn moves(d: &[u8]) -> bool {
    let head = &d[..d.len().min(4096)];
    d.starts_with(b"GIF8") || d.starts_with(b"\x89PNG") && find(head, b"acTL") || d.starts_with(b"RIFF") && d.get(8..16) == Some(b"WEBPVP8X") && find(head, b"ANIM")
}
/// The pictures of a file, and how often to play them.
fn open(d: &Arc<[u8]>) -> Option<(Frames<'static>, Option<u32>)> {
    let c = Cursor::new(d.clone());
    let loops = |l: image::metadata::LoopCount| match l {
        image::metadata::LoopCount::Infinite => None,
        image::metadata::LoopCount::Finite(n) => Some(n.get()),
    };
    if d.starts_with(b"GIF8") {
        let g = image::codecs::gif::GifDecoder::new(c).ok()?;
        // Without the extension a file plays once. With it, the number counts the repetitions.
        let ext = [&b"NETSCAPE2.0"[..], b"ANIMEXTS1.0"].iter().find_map(|k| d.windows(11).position(|w| w == *k));
        let n = ext.and_then(|p| d.get(p + 11..p + 15)).filter(|b| b[0] == 3 && b[1] == 1).map(|b| u16::from_le_bytes([b[2], b[3]]) as u32);
        return Some((g.into_frames(), match n {
            Some(0) => None,
            Some(n) => Some(n + 1),
            None => Some(1),
        }));
    }
    if d.starts_with(b"\x89PNG") {
        let a = image::codecs::png::PngDecoder::new(c).ok()?.apng().ok()?;
        let n = loops(a.loop_count());
        return Some((a.into_frames(), n));
    }
    // Parts of the canvas that no picture covers are transparent, whether or not the file says it has any such parts.
    let c = match d.get(20) {
        Some(b) if b & 0x10 == 0 => {
            let mut v = d.to_vec();
            v[20] |= 0x10;
            Cursor::new(v.into())
        }
        _ => c,
    };
    let w = image::codecs::webp::WebPDecoder::new(c).ok()?;
    let n = loops(w.loop_count());
    Some((w.into_frames(), n))
}
fn picture(f: image::Frame) -> (Arc<Bitmap>, Duration) {
    let (n, d) = f.delay().numer_denom_ms();
    let us = n as u64 * 1000 / d.max(1) as u64;
    // Like other browsers: files that ask for (almost) no delay get a tenth of a second.
    let delay = Duration::from_micros(if us < 11_000 { 100_000 } else { us });
    let b = f.into_buffer();
    let mut opaque = true;
    let px = b
        .as_raw()
        .chunks_exact(4)
        .map(|p| {
            opaque &= p[3] == 255;
            raster::premul(crate::css::color::Rgba { r: p[0], g: p[1], b: p[2], a: p[3] })
        })
        .collect();
    (Arc::new(Bitmap { w: b.width(), h: b.height(), px, opaque }), delay)
}

impl Anim {
    pub fn new(data: Arc<[u8]>) -> Option<Anim> {
        let (w, h) = image::ImageReader::new(Cursor::new(&data)).with_guessed_format().ok()?.into_decoder().ok()?.dimensions();
        if w as u64 * h as u64 > 64_000_000 {
            return None;
        }
        let (mut frames, left) = open(&data)?;
        let (now, delay) = picture(frames.next()?.ok()?);
        Some(Anim { data, frames: Some(frames), now, delay, since: None, left, count: 1 })
    }
    /// When the next picture is due.
    pub fn due(&self, now: Instant) -> Option<Duration> {
        self.frames.as_ref()?;
        Some(self.since.map_or(Duration::ZERO, |s| (s + self.delay).saturating_duration_since(now)))
    }
    pub fn step(&mut self, now: Instant) -> Step {
        let Some(mut s) = self.since else {
            self.since = Some(now);
            return Step::Same;
        };
        if self.frames.is_none() || now < s + self.delay {
            return Step::Same;
        }
        // After a pause (another tab, scrolled away) go on from here.
        if now - s > self.delay + Duration::from_secs(1) {
            s = now - self.delay;
        }
        let mut out = Step::Same;
        while now >= s + self.delay {
            s += self.delay;
            let Some(f) = self.frames.as_mut().and_then(|f| f.next()).and_then(|f| f.ok()) else {
                if self.count <= 1 {
                    self.frames = None;
                    return Step::Still;
                }
                if let Some(n) = &mut self.left {
                    *n -= 1;
                }
                self.count = 0;
                self.frames = if self.left == Some(0) { None } else { open(&self.data).map(|o| o.0) };
                if self.frames.is_none() {
                    break;
                }
                // The first picture of the next round takes the place of the last one now.
                s -= self.delay;
                let Some(Ok(f)) = self.frames.as_mut().and_then(|f| f.next()) else {
                    self.frames = None;
                    break;
                };
                s += self.delay;
                (self.now, self.delay) = picture(f);
                self.count = 1;
                out = Step::Changed;
                continue;
            };
            (self.now, self.delay) = picture(f);
            self.count += 1;
            out = Step::Changed;
        }
        self.since = Some(s);
        out
    }
    pub fn heap_bytes(&self) -> usize {
        // The decoder keeps a picture of its own to draw the next one over.
        self.now.px.len() * if self.frames.is_some() { 8 } else { 4 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gif(n: usize, loops: Option<u16>, delay: u16) -> Arc<[u8]> {
        let mut d = b"GIF89a\x02\0\x01\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
        if let Some(l) = loops {
            d.extend(b"\x21\xff\x0bNETSCAPE2.0\x03\x01");
            d.extend(l.to_le_bytes());
            d.push(0);
        }
        for i in 0..n {
            d.extend(b"\x21\xf9\x04\x04");
            d.extend(delay.to_le_bytes());
            d.extend(b"\0\0\x2c\0\0\0\0\x02\0\x01\0\0\x02");
            // Two pixels of one colour: clear, i, i, end.
            let bits: u32 = 4 | (i as u32 % 2) << 3 | (i as u32 % 2) << 6 | 5 << 9;
            d.extend([2, bits as u8, (bits >> 8) as u8, 0]);
        }
        d.push(0x3b);
        d.into()
    }
    /// Colours shown when looking every 10 ms.
    fn play(d: Arc<[u8]>, ms: u64) -> Vec<(u64, u32)> {
        let mut a = Anim::new(d).unwrap();
        let t = Instant::now();
        a.step(t);
        let mut v = vec![(0, a.now.px[0])];
        for i in (10..=ms).step_by(10) {
            if a.step(t + Duration::from_millis(i)) == Step::Changed {
                v.push((i, a.now.px[0]));
            }
        }
        v
    }
    const B: u32 = 0xff00_0000;
    const W: u32 = 0xffff_ffff;

    #[test]
    fn rounds() {
        assert_eq!(play(gif(2, None, 5), 1000), [(0, B), (50, W)]);
        assert_eq!(play(gif(2, Some(1), 5), 1000), [(0, B), (50, W), (100, B), (150, W)]);
        assert_eq!(play(gif(2, Some(0), 5), 200), [(0, B), (50, W), (100, B), (150, W), (200, B)]);
    }
    #[test]
    fn no_delay_is_a_tenth_of_a_second() {
        assert_eq!(play(gif(2, None, 0), 1000), [(0, B), (100, W)]);
    }
    #[test]
    fn a_pause_is_not_caught_up() {
        let mut a = Anim::new(gif(2, Some(0), 5)).unwrap();
        let t = Instant::now();
        a.step(t);
        assert!(a.step(t + Duration::from_secs(3600)) == Step::Changed);
        assert_eq!(a.now.px[0], W);
        assert_eq!(a.due(t + Duration::from_secs(3600)), Some(Duration::from_millis(50)));
    }
    #[test]
    fn single_picture() {
        let mut a = Anim::new(gif(1, Some(0), 5)).unwrap();
        let t = Instant::now();
        a.step(t);
        assert!(a.step(t + Duration::from_secs(1)) == Step::Still);
    }
}
