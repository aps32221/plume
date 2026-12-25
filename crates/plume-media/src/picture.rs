//! Decoded pictures: 4:2:0 to pixels, scaled to where they are shown in one step.

/// A decoded frame in NV12: full-size luma, then interleaved chroma at half size.
pub struct Yuv {
    pub w: usize,
    pub h: usize,
    pub stride: usize,
    /// First visible column and row.
    pub crop: (usize, usize),
    /// Rows of luma before the chroma starts.
    pub rows: usize,
    pub data: Vec<u8>,
    /// Coefficients of BT.709 rather than BT.601, and whether values use all 256 steps.
    pub bt709: bool,
    pub full: bool,
}

/// Opaque pixels, 0xffRRGGBB.
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u32>,
}

impl Yuv {
    pub fn picture(&self, w: u32, h: u32) -> Picture {
        let (w, h) = (w.clamp(1, 8192) as usize, h.clamp(1, 8192) as usize);
        let mut px = vec![0u32; w * h];
        // Position and weight of the samples each column reads.
        let axis = |n: usize, src: usize| -> Vec<(u32, u32)> {
            (0..n)
                .map(|i| {
                    let p = ((i as f64 + 0.5) * src as f64 / n as f64 - 0.5).clamp(0.0, src as f64 - 1.0);
                    let a = (p as usize).min(src.saturating_sub(2));
                    (a as u32, ((p - a as f64) * 128.0) as u32)
                })
                .collect()
        };
        let (xs, ys) = (axis(w, self.w), axis(h, self.h));
        let plain = w == self.w && h == self.h;
        let (y0, ky) = if self.full { (0, 1 << 14) } else { (16, 19077) };
        // Fixed point, 14 bits: Cr→R, Cb→G, Cr→G, Cb→B.
        let k: [i32; 4] = match (self.bt709, self.full) {
            (true, false) => [29372, 3494, 8731, 34610],
            (true, true) => [25802, 3069, 7670, 30402],
            (false, false) => [26149, 6419, 13320, 33050],
            (false, true) => [22970, 5638, 11700, 29032],
        };
        let chroma = self.rows * self.stride;
        let threads = if w * h > 200_000 { 3 } else { 1 };
        let band = h.div_ceil(threads);
        std::thread::scope(|sc| {
            for (part, out) in px.chunks_mut(band * w).enumerate() {
                let (xs, ys) = (&xs, &ys);
                let mut run = move || {
                    let mut mix = vec![0u16; self.w + 1];
                    let mut lum = vec![0u8; w];
                    for (i, line) in out.chunks_mut(w).enumerate() {
                        let (sy, fy) = ys[part * band + i];
                        let row = |y: usize| {
                            let o = (y + self.crop.1) * self.stride + self.crop.0;
                            &self.data[o..o + self.w]
                        };
                        if plain {
                            lum.copy_from_slice(row(part * band + i));
                        } else {
                            let (a, b) = (row(sy as usize), row((sy as usize + 1).min(self.h - 1)));
                            for ((m, a), b) in mix.iter_mut().zip(a).zip(b) {
                                *m = (*a as u32 * (128 - fy) + *b as u32 * fy) as u16;
                            }
                            mix[self.w] = mix[self.w - 1];
                            for (l, &(x, f)) in lum.iter_mut().zip(xs) {
                                let x = x as usize;
                                *l = ((mix[x] as u32 * (128 - f) + mix[x + 1] as u32 * f) >> 14) as u8;
                            }
                        }
                        let cy = (sy as usize + (fy >= 64) as usize).min(self.h - 1);
                        let o = chroma + ((cy + self.crop.1) / 2) * self.stride;
                        let uv = &self.data[o..(o + self.stride).min(self.data.len())];
                        for ((p, &l), &(x, _)) in line.iter_mut().zip(&lum).zip(xs) {
                            let c = (x as usize + self.crop.0) & !1;
                            let (u, v) = (uv[c] as i32 - 128, uv[c + 1] as i32 - 128);
                            let y = (l as i32 - y0) * ky + 8192;
                            let r = ((y + k[0] * v) >> 14).clamp(0, 255) as u32;
                            let g = ((y - k[1] * u - k[2] * v) >> 14).clamp(0, 255) as u32;
                            let b = ((y + k[3] * u) >> 14).clamp(0, 255) as u32;
                            *p = 0xff00_0000 | r << 16 | g << 8 | b;
                        }
                    }
                };
                if threads == 1 {
                    run();
                } else {
                    sc.spawn(run);
                }
            }
        });
        Picture { w: w as u32, h: h as u32, px }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colours() {
        let y = |l: u8, u: u8, v: u8| Yuv { w: 4, h: 4, stride: 4, crop: (0, 0), rows: 4, data: [vec![l; 16], [u, v].repeat(4)].concat(), bt709: true, full: false };
        for (c, want) in [((16, 128, 128), 0xff000000), ((235, 128, 128), 0xffffffff), ((63, 102, 240), 0xffff0000u32)] {
            for size in [(4, 4), (7, 3)] {
                let p = y(c.0, c.1, c.2).picture(size.0, size.1);
                assert!(p.px.iter().all(|p| (0..4).all(|i| ((p >> (i * 8) & 255) as i32 - (want >> (i * 8) & 255) as i32).abs() <= 2)), "{:x} {want:x}", p.px[0]);
            }
        }
    }
}
