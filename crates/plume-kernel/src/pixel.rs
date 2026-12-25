//! Arithmetic on pixels, `0xAARRGGBB` with colours multiplied by alpha. Two channels at a time
//! where that pays, and never a division.
use crate::needs;
#[cfg(verus_only)]
use crate::{proof::*, spec::*};
#[cfg(verus_only)]
use vstd::prelude::*;

/// `v / 255`, to the nearest.
#[inline(always)]
#[cfg_attr(verus_only, verus_spec(r =>
    requires v <= 255 * 255,
    ensures r == round255(v as int), r <= 255,
))]
pub fn div255(v: u32) -> u32 {
    needs!(v <= 255 * 255);
    #[cfg(verus_only)]
    proof! { div255_bits(v); }
    let v = v + 128;
    (v + (v >> 8)) >> 8
}

/// All four channels times `a / 255`, each to the nearest.
#[inline(always)]
#[cfg_attr(verus_only, verus_spec(r =>
    requires a <= 255,
    ensures
        forall|i: int| 0 <= i < 4 ==> #[trigger] channel(r, i) == round255(channel(p, i) * a),
        premultiplied(p) ==> premultiplied(r),
))]
pub fn scale(p: u32, a: u32) -> u32 {
    needs!(a <= 255);
    #[cfg(verus_only)]
    proof! { scale_bits(p, a); }
    let rb = (p & 0x00ff_00ff) * a + 0x0080_0080;
    let rb = ((rb + ((rb >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
    let ag = ((p >> 8) & 0x00ff_00ff) * a + 0x0080_0080;
    let ag = (ag + ((ag >> 8) & 0x00ff_00ff)) & 0xff00_ff00;
    rb | ag
}

/// `s` in front of `d`.
#[inline(always)]
#[cfg_attr(verus_only, verus_spec(r =>
    requires premultiplied(d), premultiplied(s),
    ensures
        forall|i: int| 0 <= i < 4 ==> #[trigger] channel(r, i) == channel(s, i) + round255(channel(d, i) * (255 - channel(s, 3))),
        premultiplied(r),
))]
pub fn over(d: u32, s: u32) -> u32 {
    let a = s >> 24;
    #[cfg(verus_only)]
    proof! {
        whole(d);
        whole(s);
        over_fits(d, s);
    }
    if a == 255 {
        s
    } else if a == 0 {
        d
    } else {
        let d = scale(d, 255 - a);
        #[cfg(verus_only)]
        proof! { sum(s, d); }
        s + d
    }
}

/// `s` in front of `d`, only where `d` is.
#[inline(always)]
#[cfg_attr(verus_only, verus_spec(r =>
    requires premultiplied(d), premultiplied(s),
    ensures
        forall|i: int| 0 <= i < 4 ==> #[trigger] channel(r, i) == round255(channel(s, i) * channel(d, 3)) + round255(channel(d, i) * (255 - channel(s, 3))),
        premultiplied(r),
))]
pub fn atop(d: u32, s: u32) -> u32 {
    #[cfg(verus_only)]
    proof! {
        whole(d);
        whole(s);
        both_fit(d, s, channel(d, 3), 255 - channel(s, 3));
    }
    let (s, d) = (scale(s, d >> 24), scale(d, 255 - (s >> 24)));
    #[cfg(verus_only)]
    proof! { sum(s, d); }
    s + d
}

/// `s` where `d` is not, and `d` where `s` is not.
#[inline(always)]
#[cfg_attr(verus_only, verus_spec(r =>
    requires premultiplied(d), premultiplied(s),
    ensures
        forall|i: int| 0 <= i < 4 ==> #[trigger] channel(r, i) == round255(channel(s, i) * (255 - channel(d, 3))) + round255(channel(d, i) * (255 - channel(s, 3))),
        premultiplied(r),
))]
pub fn xor(d: u32, s: u32) -> u32 {
    #[cfg(verus_only)]
    proof! {
        whole(d);
        whole(s);
        both_fit(d, s, 255 - channel(d, 3), 255 - channel(s, 3));
    }
    let (s, d) = (scale(s, 255 - (d >> 24)), scale(d, 255 - (s >> 24)));
    #[cfg(verus_only)]
    proof! { sum(s, d); }
    s + d
}

/// A colour multiplied by its alpha.
#[inline]
#[cfg_attr(verus_only, verus_spec(p =>
    ensures
        premultiplied(p),
        channel(p, 0) == round255(b * a), channel(p, 1) == round255(g * a),
        channel(p, 2) == round255(r * a), channel(p, 3) == a,
))]
pub fn premul(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let (r, g, b, a) = (r as u32, g as u32, b as u32, a as u32);
    #[cfg(verus_only)]
    proof! {
        premul_fits(r as int, a as int);
        premul_fits(g as int, a as int);
        premul_fits(b as int, a as int);
    }
    let (r, g, b) = if a == 255 { (r, g, b) } else { (div255(r * a), div255(g * a), div255(b * a)) };
    #[cfg(verus_only)]
    proof! { pack(b, g, r, a); }
    a << 24 | r << 16 | g << 8 | b
}

/// Two pixels mixed, `t / 256` of the second.
#[inline(always)]
#[cfg_attr(verus_only, verus_spec(r =>
    requires t <= 256,
    ensures
        forall|i: int| 0 <= i < 4 ==> #[trigger] channel(r, i) == (channel(p, i) * (256 - t) + channel(q, i) * t + 128) / 256,
        premultiplied(p) && premultiplied(q) ==> premultiplied(r),
))]
pub fn mix(p: u32, q: u32, t: u32) -> u32 {
    needs!(t <= 256);
    #[cfg(verus_only)]
    proof! { mix_bits(p, q, t); }
    let rb = (p & 0x00ff_00ff) * (256 - t) + (q & 0x00ff_00ff) * t + 0x0080_0080;
    let ag = ((p >> 8) & 0x00ff_00ff) * (256 - t) + ((q >> 8) & 0x00ff_00ff) * t + 0x0080_0080;
    ((rb >> 8) & 0x00ff_00ff) | (ag & 0xff00_ff00)
}
