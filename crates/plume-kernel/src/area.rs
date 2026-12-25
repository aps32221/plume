//! Which rows, cells and texels belong to what: the arithmetic behind every index into a picture.
use crate::needs;
#[cfg(verus_only)]
use crate::proof::*;
#[cfg(verus_only)]
use vstd::prelude::*;

/// Rows a thread paints at a time.
#[cfg_attr(verus_only, verus_verify)]
pub const BAND: i32 = 64;

/// How many bands the rows from `y0` to `y1` make. See `proof::one_owner`.
#[cfg_attr(verus_only, verus_spec(n =>
    requires y0 < y1, y1 - y0 <= i32::MAX,
    ensures (n - 1) * BAND < y1 - y0 <= n * BAND,
))]
pub fn bands(y0: i32, y1: i32) -> usize {
    needs!(y0 < y1 && y1.checked_sub(y0).is_some());
    ((y1 - y0 - 1) / BAND) as usize + 1
}
/// The rows of band `i`, which are never none.
#[cfg_attr(verus_only, verus_spec(r =>
    requires y0 < y1, y1 - y0 <= i32::MAX, i * BAND < y1 - y0,
    ensures
        r.0 == y0 + i * BAND,
        r.1 == vstd::math::min(y0 + (i + 1) * BAND, y1 as int),
        r.0 < r.1,
))]
pub fn band(y0: i32, y1: i32, i: usize) -> (i32, i32) {
    needs!(i < bands(y0, y1));
    let a = y0 + i as i32 * BAND;
    (a, if y1 - a < BAND { y1 } else { a + BAND })
}

/// Where the cell at (`x`, `y`) is in a table, row after row, of the rectangle from (`x0`, `y0`)
/// to (`x1`, `y1`).
#[inline(always)]
#[cfg_attr(verus_only, verus_spec(r =>
    requires
        x0 <= x < x1, y0 <= y < y1,
        x1 - x0 <= i32::MAX, y1 - y0 <= i32::MAX, (x1 - x0) * (y1 - y0) <= usize::MAX,
    ensures r == (y - y0) * (x1 - x0) + (x - x0), r < (x1 - x0) * (y1 - y0),
))]
pub fn cell(x: i32, y: i32, x0: i32, y0: i32, x1: i32, y1: i32) -> usize {
    needs!(x0 <= x && x < x1 && y0 <= y && y < y1);
    #[cfg(verus_only)]
    proof! { inside(x - x0, y - y0, x1 - x0, y1 - y0); }
    (y - y0) as usize * (x1 - x0) as usize + (x - x0) as usize
}

/// `v`, or the nearest number from 0 to below `n`.
#[inline(always)]
#[cfg_attr(verus_only, verus_spec(r =>
    requires 0 < n <= i32::MAX,
    ensures r < n, r == (if v < 0 { 0 } else if v >= n { n - 1 } else { v as int }),
))]
fn clamp(v: i32, n: u32) -> usize {
    // Two choices without a jump, where three would take one.
    let last = n as i32 - 1;
    let v = if v < 0 { 0 } else { v };
    (if v > last { last } else { v }) as usize
}
/// Where the pixel at (`x`, `y`) of a picture is, or outside of it the nearest one.
#[inline(always)]
#[cfg_attr(verus_only, verus_spec(r =>
    requires 0 < w <= i32::MAX, 0 < h <= i32::MAX, w * h <= usize::MAX,
    ensures
        r < w * h,
        0 <= x < w && 0 <= y < h ==> r == y * w + x,
))]
pub fn texel(x: i32, y: i32, w: u32, h: u32) -> usize {
    needs!(0 < w && w <= i32::MAX as u32 && 0 < h && h <= i32::MAX as u32);
    let (x, y) = (clamp(x, w), clamp(y, h));
    #[cfg(verus_only)]
    proof! { inside(x as int, y as int, w as int, h as int); }
    y * w as usize + x
}

/// A row of `n` samples is stretched to `len` by repeating sample `m`: which one is shown at `v`?
#[inline(always)]
#[cfg_attr(verus_only, verus_spec(r =>
    requires m < n <= i32::MAX,
    ensures
        r is None <==> v < 0 || v >= len,
        r is Some ==> r->0 < n,
        0 <= v < len && v < m ==> r == Some(v as usize),
        m <= v < len && len - v < n - m ==> r == Some((n - (len - v)) as usize),
        m <= v < len && len - v >= n - m ==> r == Some(m as usize),
))]
pub fn stretch(v: i32, len: i32, m: u32, n: u32) -> Option<usize> {
    needs!(m < n && n <= i32::MAX as u32);
    if v < 0 || v >= len {
        return None;
    }
    let after = n as i32 - m as i32 - 1;
    Some(if v < m as i32 {
        v as usize
    } else if v >= len - after {
        (n as i32 - (len - v)) as usize
    } else {
        m as usize
    })
}
