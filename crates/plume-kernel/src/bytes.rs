//! Reading files nobody vouches for. No function here has a `requires`: any bytes will do.
#[cfg(verus_only)]
use crate::{proof::*, spec::*};
#[cfg(verus_only)]
use vstd::prelude::*;

/// The 16-bit number at `o`.
#[inline]
#[cfg_attr(verus_only, verus_spec(r =>
    ensures match number_at(b@, o as int, 2) { Some(n) => r is Some && r->0 == n, None => r is None },
))]
pub fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    if b.len() < 2 || o > b.len() - 2 {
        return None;
    }
    #[cfg(verus_only)]
    proof! { number2(b@, o as int); }
    Some(b[o] as u16 * 256 + b[o + 1] as u16)
}
/// The 32-bit number at `o`.
#[inline]
#[cfg_attr(verus_only, verus_spec(r =>
    ensures match number_at(b@, o as int, 4) { Some(n) => r is Some && r->0 == n, None => r is None },
))]
pub fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    if b.len() < 4 || o > b.len() - 4 {
        return None;
    }
    #[cfg(verus_only)]
    proof! { number_split(b@, o as int, 2, 2); }
    Some(u16_at(b, o)? as u32 * 0x1_0000 + u16_at(b, o + 2)? as u32)
}
/// The 64-bit number at `o`.
#[inline]
#[cfg_attr(verus_only, verus_spec(r =>
    ensures match number_at(b@, o as int, 8) { Some(n) => r is Some && r->0 == n, None => r is None },
))]
pub fn u64_at(b: &[u8], o: usize) -> Option<u64> {
    if b.len() < 8 || o > b.len() - 8 {
        return None;
    }
    #[cfg(verus_only)]
    proof! { number_split(b@, o as int, 4, 4); }
    Some(u32_at(b, o)? as u64 * 0x1_0000_0000 + u32_at(b, o + 4)? as u64)
}

/// Where the contents of the first box in `b` begin and end. The next box begins where they end,
/// at least eight bytes on, so that walking over boxes comes to an end.
#[cfg_attr(verus_only, verus_spec(r =>
    ensures
        match first_box(b@) { Some(s) => r is Some && (r->0).0 == s.0 && (r->0).1 == s.1, None => r is None },
        r is Some ==> 8 <= (r->0).0 <= (r->0).1 <= b.len(),
))]
pub fn box_at(b: &[u8]) -> Option<(usize, usize)> {
    if b.len() < 8 {
        return None;
    }
    let short = u32_at(b, 0)?;
    let (head, end) = if short == 1 {
        let Some(n) = u64_at(b, 8) else { return None };
        if n > b.len() as u64 {
            return None;
        }
        (16, n as usize)
    } else if short == 0 {
        (8, b.len())
    } else {
        (8, short as usize)
    };
    if head <= end && end <= b.len() {
        Some((head, end))
    } else {
        None
    }
}

/// Where a sample is, when `have` bytes from `gone` on are at hand.
#[cfg_attr(verus_only, verus_verify)]
pub enum Place {
    /// It began before them.
    Gone,
    /// It does not end within them.
    Later,
    /// It is there, from the first index to the second.
    Here(usize, usize),
}
#[cfg_attr(verus_only, verus_spec(r =>
    ensures match r {
        Place::Gone => at < gone,
        Place::Later => at >= gone && at + len > gone + have,
        Place::Here(a, z) => a == at - gone && z == a + len && z <= have,
    },
))]
pub fn place(at: u64, len: u32, gone: u64, have: usize) -> Place {
    if at < gone {
        return Place::Gone;
    }
    let (o, len, have) = (at - gone, len as u64, have as u64);
    if o > have || len > have - o {
        return Place::Later;
    }
    Place::Here(o as usize, (o + len) as usize)
}
