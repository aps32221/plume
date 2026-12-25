//! Painting: display lists and their rasterization.
pub mod build;
pub mod list;
pub mod raster;

use crate::css::props::{Style, TOp};
pub use crate::layout::Rect;

/// 2D affine transform: x' = a x + c y + e, y' = b x + d y + f.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}
impl Mat {
    pub const ID: Mat = Mat { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
    pub fn translate(x: f32, y: f32) -> Mat {
        Mat { e: x, f: y, ..Mat::ID }
    }
    pub fn scale(x: f32, y: f32) -> Mat {
        Mat { a: x, d: y, ..Mat::ID }
    }
    pub fn rotate(deg: f32) -> Mat {
        // Exact for multiples of 90 degrees.
        let q = deg.rem_euclid(360.0);
        let (s, c) = match q {
            0.0 => (0.0, 1.0),
            90.0 => (1.0, 0.0),
            180.0 => (0.0, -1.0),
            270.0 => (-1.0, 0.0),
            _ => deg.to_radians().sin_cos(),
        };
        Mat { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 }
    }
    /// `self` applied after `o` (matrix product self * o).
    pub fn mul(&self, o: &Mat) -> Mat {
        Mat {
            a: self.a * o.a + self.c * o.b,
            b: self.b * o.a + self.d * o.b,
            c: self.a * o.c + self.c * o.d,
            d: self.b * o.c + self.d * o.d,
            e: self.a * o.e + self.c * o.f + self.e,
            f: self.b * o.e + self.d * o.f + self.f,
        }
    }
    pub fn pt(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }
    pub fn det(&self) -> f32 {
        self.a * self.d - self.b * self.c
    }
    pub fn invert(&self) -> Option<Mat> {
        let d = self.det();
        if d.abs() < 1e-12 || !d.is_finite() {
            return None;
        }
        let (a, b, c, dd) = (self.d / d, -self.b / d, -self.c / d, self.a / d);
        Some(Mat { a, b, c, d: dd, e: -(a * self.e + c * self.f), f: -(b * self.e + dd * self.f) })
    }
    pub fn is_translation(&self) -> bool {
        self.a == 1.0 && self.d == 1.0 && self.b == 0.0 && self.c == 0.0
    }
    /// Keeps axis-aligned rectangles axis-aligned.
    pub fn is_rectilinear(&self) -> bool {
        (self.b == 0.0 && self.c == 0.0) || (self.a == 0.0 && self.d == 0.0)
    }
    pub fn bounds(&self, r: &Rect) -> Rect {
        let p = [self.pt(r.x, r.y), self.pt(r.right(), r.y), self.pt(r.x, r.bottom()), self.pt(r.right(), r.bottom())];
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in p {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }
}

pub fn ops_matrix(ops: &[TOp<crate::css::values::Lp>], w: f32, h: f32) -> Mat {
    let mut m = Mat::ID;
    for o in ops {
        let n = match o {
            TOp::Translate(x, y) => Mat::translate(x.resolve(w), y.resolve(h)),
            TOp::Scale(x, y) => Mat::scale(*x, *y),
            TOp::Rotate(a) => Mat::rotate(*a),
            TOp::Skew(x, y) => Mat { a: 1.0, b: y.to_radians().tan(), c: x.to_radians().tan(), d: 1.0, e: 0.0, f: 0.0 },
            TOp::Matrix(m) => Mat { a: m[0], b: m[1], c: m[2], d: m[3], e: m[4], f: m[5] },
        };
        m = m.mul(&n);
    }
    m
}

/// The transform of a box, in the coordinates of its border box `r`.
pub fn box_transform(s: &Style, r: &Rect) -> Mat {
    let f = &s.fx;
    let (ox, oy) = (r.x + f.origin.0.resolve(r.w), r.y + f.origin.1.resolve(r.h));
    let mut m = Mat::translate(ox, oy);
    if let Some((x, y)) = &f.translate {
        m = m.mul(&Mat::translate(x.resolve(r.w), y.resolve(r.h)));
    }
    if let Some(a) = f.rotate {
        m = m.mul(&Mat::rotate(a));
    }
    if let Some((x, y)) = f.scale {
        m = m.mul(&Mat::scale(x, y));
    }
    m.mul(&ops_matrix(&f.transform, r.w, r.h)).mul(&Mat::translate(-ox, -oy))
}
