//! The coded frames of one track, following the frame processing of Media Source Extensions.
use crate::mp4::Sample;
use std::collections::BTreeMap;

/// Gaps up to this long (µs) between frames do not split a range.
const GAP: i64 = 100_000;

#[derive(Default)]
pub struct Frames {
    /// By decode time.
    map: BTreeMap<i64, Sample>,
    pub bytes: usize,
    last: Option<(i64, i64)>,
    high: Option<i64>,
    need_key: bool,
    ranges: Vec<(i64, i64)>,
    stale: bool,
    /// Grows whenever frames are taken away, so that readers look again.
    pub cuts: u32,
}
impl Frames {
    pub fn new() -> Self {
        Frames { need_key: true, ..Default::default() }
    }
    /// The next frame starts a new group.
    pub fn restart(&mut self) {
        (self.last, self.high, self.need_key) = (None, None, true);
    }
    /// Whether `s` does not continue what came before it.
    pub fn jumps(&self, s: &Sample) -> bool {
        self.last.is_some_and(|(d, n)| s.dts < d || s.dts - d > 2 * n.max(1) + GAP)
    }
    pub fn add(&mut self, s: Sample) {
        if self.need_key {
            if !s.key {
                return;
            }
            self.need_key = false;
        }
        let end = s.pts + s.dur;
        // New frames replace what was in their place, and everything that depended on it.
        let from = self.high.map_or(s.pts, |h| if h <= s.pts { h } else { end });
        if from < end {
            let hit: Vec<i64> = self.near(from, end).filter(|(_, f)| f.pts >= from && f.pts < end).map(|(d, _)| *d).collect();
            if let Some(&first) = hit.first() {
                for d in &hit {
                    self.drop_at(*d);
                }
                let after: Vec<i64> = self.map.range(first..).take_while(|(_, f)| !f.key).map(|(d, _)| *d).collect();
                for d in after {
                    self.drop_at(d);
                }
                self.cuts += 1;
            }
        }
        self.last = Some((s.dts, s.dur));
        self.high = Some(self.high.map_or(end, |h| h.max(end)));
        self.bytes += s.data.len() + 96;
        if let Some(o) = self.map.insert(s.dts, s) {
            self.bytes -= o.data.len() + 96;
        }
        self.stale = true;
    }
    /// Frames whose presentation time may lie in a span; it can be a few seconds from the decode time.
    fn near(&self, a: i64, b: i64) -> impl Iterator<Item = (&i64, &Sample)> {
        self.map.range(a.saturating_sub(3_000_000)..b.saturating_add(3_000_000))
    }
    fn drop_at(&mut self, d: i64) {
        if let Some(s) = self.map.remove(&d) {
            self.bytes -= s.data.len() + 96;
            self.stale = true;
        }
    }
    /// Remove a span; frames that need removed ones go as well.
    pub fn remove(&mut self, a: i64, b: i64) {
        let mut cut = false;
        let keys: Vec<(i64, i64, bool)> = self.near(a, b).map(|(d, f)| (*d, f.pts, f.key)).collect();
        for (d, pts, key) in keys {
            if key {
                cut = false;
            }
            if pts >= a && pts < b {
                cut = true;
            }
            if cut {
                self.drop_at(d);
            }
        }
        if cut {
            let after: Vec<i64> = self.map.range(b.saturating_add(3_000_000).min(i64::MAX - 1)..).take_while(|(_, f)| !f.key).map(|(d, _)| *d).collect();
            for d in after {
                self.drop_at(d);
            }
        }
        self.cuts += 1;
        if self.high.is_some_and(|h| h > a && h <= b) {
            self.restart();
        }
    }
    pub fn ranges(&mut self) -> &[(i64, i64)] {
        if std::mem::replace(&mut self.stale, false) {
            let mut v: Vec<(i64, i64)> = self.map.values().map(|f| (f.pts, f.pts + f.dur)).collect();
            v.sort_unstable();
            self.ranges.clear();
            for (a, b) in v {
                match self.ranges.last_mut() {
                    Some(l) if a <= l.1 + GAP => l.1 = l.1.max(b),
                    _ => self.ranges.push((a, b)),
                }
            }
        }
        &self.ranges
    }
    /// The frame to decode after decode time `d`.
    pub fn after(&self, d: i64) -> Option<&Sample> {
        self.map.range(d + 1..).next().map(|x| x.1)
    }
    /// Where decoding has to begin to show `t`.
    pub fn entry(&self, t: i64) -> Option<&Sample> {
        let mut hit = None;
        for (_, f) in self.map.range(..t.saturating_add(3_000_000)) {
            if f.key && (f.pts <= t || hit.is_none() && f.pts <= t + GAP) {
                hit = Some(f);
            }
        }
        hit
    }
    /// Free what has been played, up to the last key frame before `t`.
    pub fn evict(&mut self, t: i64) -> bool {
        let Some(k) = self.entry(t).map(|f| f.dts) else { return false };
        let old: Vec<i64> = self.map.range(..k).map(|x| *x.0).collect();
        let any = !old.is_empty();
        for d in old {
            self.drop_at(d);
        }
        any
    }
}

/// Common parts of two lists of spans.
pub fn overlap(a: &[(i64, i64)], b: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut v = vec![];
    for x in a {
        for y in b {
            let (s, e) = (x.0.max(y.0), x.1.min(y.1));
            if s < e {
                v.push((s, e));
            }
        }
    }
    v.sort_unstable();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(i: i64, key: bool) -> Sample {
        Sample { track: 1, dts: i * 40_000, pts: i * 40_000, dur: 40_000, key, data: Box::new([0; 10]) }
    }
    #[test]
    fn frames_replace_and_leave_ranges() {
        let mut f = Frames::new();
        f.add(s(0, false));
        assert!(f.ranges().is_empty());
        for i in 0..100 {
            f.add(s(i, i % 25 == 0));
        }
        assert_eq!(f.ranges(), [(0, 4_000_000)]);
        assert_eq!(f.entry(1_900_000).unwrap().dts, 1_000_000);
        // Overwriting the start of the second group removes what depended on it.
        f.restart();
        f.add(s(25, true));
        assert_eq!(f.ranges(), [(0, 1_040_000), (2_000_000, 4_000_000)]);
        f.remove(2_400_000, 2_500_000);
        assert_eq!(f.ranges(), [(0, 1_040_000), (2_000_000, 2_400_000), (3_000_000, 4_000_000)]);
        assert!(f.evict(3_500_000));
        assert_eq!(f.ranges(), [(3_000_000, 4_000_000)]);
        assert_eq!(f.bytes, 25 * 106);
    }
}
