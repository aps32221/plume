//! Queued sound, played faster or slower without changing its pitch (overlap-add with a search
//! for the best fit).
use crate::{Block, Sound};
use std::collections::VecDeque;

#[derive(Default)]
pub struct Stretch {
    sound: Option<Sound>,
    q: VecDeque<f32>,
    /// What would have come next in the original, to fade from.
    tail: Vec<f32>,
    /// Fraction of a frame carried between steps.
    part: f64,
}
impl Stretch {
    pub fn sound(&self) -> Option<Sound> {
        self.sound
    }
    /// Seconds waiting.
    pub fn queued(&self) -> f64 {
        self.sound.map_or(0.0, |s| (self.q.len() / s.channels.max(1)) as f64 / s.rate.max(1) as f64)
    }
    pub fn clear(&mut self) {
        self.q.clear();
        self.tail.clear();
    }
    pub fn push(&mut self, b: Block) {
        if self.sound != Some(b.sound) {
            self.clear();
            self.sound = Some(b.sound);
        }
        self.q.extend(b.data);
    }
    /// Up to `n` frames for the speaker.
    pub fn pull(&mut self, n: usize, rate: f64) -> Vec<f32> {
        let Some(s) = self.sound else { return vec![] };
        let c = s.channels.max(1);
        if (rate - 1.0).abs() < 0.01 {
            self.tail.clear();
            let n = (n * c).min(self.q.len() / c * c);
            return self.q.drain(..n).collect();
        }
        let mut out = vec![];
        // Steps of 20 ms, fades of 8 ms, a search of 8 ms.
        let (step, fade, seek) = (s.rate as usize / 50, s.rate as usize / 125, s.rate as usize / 125);
        while out.len() / c + step <= n && self.q.len() / c > (step as f64 * rate.max(1.0)) as usize + fade + seek + 1 {
            let q = self.q.make_contiguous();
            let mut best = 0;
            if self.tail.len() == fade * c {
                let mut top = f32::MIN;
                for o in (0..seek).step_by(4) {
                    let (mut dot, mut e) = (0f32, 1e-6f32);
                    for i in (0..fade).step_by(4) {
                        let v = q[(o + i) * c];
                        dot += v * self.tail[i * c];
                        e += v * v;
                    }
                    let score = dot / e.sqrt();
                    if score > top {
                        (top, best) = (score, o);
                    }
                }
            }
            let part = &q[best * c..(best + step + fade) * c];
            let at = out.len();
            out.extend_from_slice(&part[..step * c]);
            if self.tail.len() == fade * c {
                for i in 0..fade {
                    let k = i as f32 / fade as f32;
                    for j in 0..c {
                        let v = &mut out[at + i * c + j];
                        *v = *v * k + self.tail[i * c + j] * (1.0 - k);
                    }
                }
            }
            self.tail = part[step * c..].to_vec();
            self.part += step as f64 * rate;
            let used = self.part as usize;
            self.part -= used as f64;
            self.q.drain(..(used * c).min(self.q.len()));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn faster_keeps_the_pitch() {
        let s = Sound { rate: 48000, channels: 1 };
        let mut x = Stretch::default();
        x.push(Block { sound: s, data: (0..96000).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 48000.0).sin()).collect() });
        let mut v = vec![];
        loop {
            let d = x.pull(4800, 2.0);
            if d.is_empty() {
                break;
            }
            v.extend(d);
        }
        assert!((v.len() as i32 - 48000).abs() < 3000, "{}", v.len());
        let turns = v.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        let hz = turns as f32 * 48000.0 / v.len() as f32;
        assert!((hz - 440.0).abs() < 12.0, "{hz}");
        assert!(v.windows(2).all(|w| (w[1] - w[0]).abs() < 0.12));
    }
}
