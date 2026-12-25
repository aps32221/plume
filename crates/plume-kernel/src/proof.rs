//! Proofs. Verus checks them, so nobody has to read them.
use crate::spec::*;
use vstd::prelude::*;

verus! {

/// `round255` is what its comment says: no whole number is as close to `v / 255`.
pub proof fn nearest(v: int, other: int)
    requires other != round255(v),
    ensures
        vstd::math::abs(2 * (255 * round255(v) - v)) < vstd::math::abs(2 * (255 * other - v)),
{
}
pub proof fn div255_bits(v: u32)
    requires v <= 65025,
    ensures
        ((((v + 128) as u32 + ((v + 128) as u32 >> 8)) as u32) >> 8) == round255(v as int),
        ((v + 128) as u32 + ((v + 128) as u32 >> 8)) <= u32::MAX,
        round255(v as int) <= 255,
{
    let w = (v + 128) as u32;
    assert(w >> 8 == w / 256) by (bit_vector);
    let x = (w + (w >> 8)) as u32;
    assert(x >> 8 == x / 256) by (bit_vector);
}

/// Two products side by side in one word, 16 bits apart, are rounded without touching each other.
proof fn lanes(u: u32, w: u32)
    requires u <= 65025, w <= 65025,
    ensures ({
        let x = (u + w * 65536 + 0x0080_0080) as u32;
        let y = (x + ((x >> 8) & 0x00ff_00ff)) as u32;
        &&& u + w * 65536 + 0x0080_0080 <= u32::MAX
        &&& x + ((x >> 8) & 0x00ff_00ff) <= u32::MAX
        &&& (y >> 8) & 0x00ff_00ff == round255(u as int) + round255(w as int) * 65536
        &&& y & 0xff00_ff00 == (round255(u as int) + round255(w as int) * 65536) * 256
    }),
{
    div255_bits(u);
    div255_bits(w);
    let x = (u + w * 65536 + 0x0080_0080) as u32;
    let (m, n) = ((u + 128) as u32, (w + 128) as u32);
    let (e, f) = (((m + (m >> 8)) as u32) >> 8, ((n + (n >> 8)) as u32) >> 8);
    assert(m >> 8 <= 255 && n >> 8 <= 255) by (bit_vector) requires m <= 65153, n <= 65153;
    assert(x == add(m, mul(n, 65536)));
    assert(((x >> 8) & 0x00ff_00ff) == add(m >> 8, mul(n >> 8, 65536))) by (bit_vector)
        requires x == add(m, mul(n, 65536)), m <= 65153, n <= 65153;
    let y = (x + ((x >> 8) & 0x00ff_00ff)) as u32;
    let (g, h) = ((m + (m >> 8)) as u32, (n + (n >> 8)) as u32);
    assert(g <= 65535 && h <= 65535) by {
        assert(m >> 8 <= 254 && n >> 8 <= 254) by (bit_vector) requires m <= 65153, n <= 65153;
    }
    assert(y == add(g, mul(h, 65536)));
    assert((y >> 8) & 0x00ff_00ff == add(g >> 8, mul(h >> 8, 65536)) && y & 0xff00_ff00 == mul(add(g >> 8, mul(h >> 8, 65536)), 256)) by (bit_vector)
        requires y == add(g, mul(h, 65536)), g <= 65535, h <= 65535;
}
/// Words put together from four bytes, and taken apart.
pub proof fn whole(p: u32)
    ensures
        forall|i: int| 0 <= i < 4 ==> 0 <= #[trigger] channel(p, i) <= 255,
        p == channel(p, 0) + channel(p, 1) * 0x100 + channel(p, 2) * 0x1_0000 + channel(p, 3) * 0x100_0000,
        p & 0x00ff_00ff == channel(p, 0) + channel(p, 2) * 0x1_0000,
        (p >> 8) & 0x00ff_00ff == channel(p, 1) + channel(p, 3) * 0x1_0000,
{
    assert(p & 255 <= 255 && (p >> 8) & 255 <= 255 && (p >> 16) & 255 <= 255 && p >> 24 <= 255
        && p == add(add(p & 255, mul((p >> 8) & 255, 0x100)), add(mul((p >> 16) & 255, 0x1_0000), mul(p >> 24, 0x100_0000)))
        && p & 0x00ff_00ff == add(p & 255, mul((p >> 16) & 255, 0x1_0000))
        && (p >> 8) & 0x00ff_00ff == add((p >> 8) & 255, mul(p >> 24, 0x1_0000))) by (bit_vector);
}
/// The bytes a word is put together from are its channels.
pub proof fn parts(p: u32, b: int, g: int, r: int, a: int)
    requires
        0 <= b <= 255, 0 <= g <= 255, 0 <= r <= 255, 0 <= a <= 255,
        p == b + g * 0x100 + r * 0x1_0000 + a * 0x100_0000,
    ensures channel(p, 0) == b, channel(p, 1) == g, channel(p, 2) == r, channel(p, 3) == a,
{
    whole(p);
}
pub proof fn scale_bits(p: u32, a: u32)
    requires a <= 255,
    ensures ({
        let c = |i: int| round255(channel(p, i) * a);
        let x = ((p & 0x00ff_00ff) * a + 0x0080_0080) as u32;
        let rb = (((x + ((x >> 8) & 0x00ff_00ff)) as u32) >> 8) & 0x00ff_00ff;
        let y = (((p >> 8) & 0x00ff_00ff) * a + 0x0080_0080) as u32;
        let ag = ((y + ((y >> 8) & 0x00ff_00ff)) as u32) & 0xff00_ff00;
        &&& (p & 0x00ff_00ff) * a + 0x0080_0080 <= u32::MAX
        &&& x + ((x >> 8) & 0x00ff_00ff) <= u32::MAX
        &&& ((p >> 8) & 0x00ff_00ff) * a + 0x0080_0080 <= u32::MAX
        &&& y + ((y >> 8) & 0x00ff_00ff) <= u32::MAX
        &&& forall|i: int| 0 <= i < 4 ==> #[trigger] channel(rb | ag, i) == c(i)
        &&& forall|i: int| 0 <= i < 4 ==> #[trigger] channel(rb | ag, i) <= channel(p, i)
        &&& premultiplied(p) ==> premultiplied(rb | ag)
    }),
{
    whole(p);
    let (b, g, r, t) = (channel(p, 0), channel(p, 1), channel(p, 2), channel(p, 3));
    assert forall|i: int| 0 <= i < 4 implies 0 <= #[trigger] channel(p, i) * a <= channel(p, i) * 255 by {
        assert(0 <= channel(p, i) * a <= channel(p, i) * 255) by (nonlinear_arith) requires 0 <= channel(p, i), 0 <= a <= 255;
    }
    assert(0 <= b * a <= 65025 && 0 <= g * a <= 65025 && 0 <= r * a <= 65025 && 0 <= t * a <= 65025);
    assert((b + r * 0x1_0000) * a == b * a + (r * a) * 65536) by (nonlinear_arith);
    assert((g + t * 0x1_0000) * a == g * a + (t * a) * 65536) by (nonlinear_arith);
    lanes((b * a) as u32, (r * a) as u32);
    lanes((g * a) as u32, (t * a) as u32);
    let x = ((p & 0x00ff_00ff) * a + 0x0080_0080) as u32;
    let rb = (((x + ((x >> 8) & 0x00ff_00ff)) as u32) >> 8) & 0x00ff_00ff;
    let y = (((p >> 8) & 0x00ff_00ff) * a + 0x0080_0080) as u32;
    let ag = ((y + ((y >> 8) & 0x00ff_00ff)) as u32) & 0xff00_ff00;
    assert(rb == rb & 0x00ff_00ff && ag == ag & 0xff00_ff00) by {
        let (v, w) = (((x + ((x >> 8) & 0x00ff_00ff)) as u32) >> 8, (y + ((y >> 8) & 0x00ff_00ff)) as u32);
        assert(v & 0x00ff_00ff == (v & 0x00ff_00ff) & 0x00ff_00ff && w & 0xff00_ff00 == (w & 0xff00_ff00) & 0xff00_ff00) by (bit_vector);
    }
    assert(rb | ag == add(rb, ag)) by (bit_vector)
        requires rb == rb & 0x00ff_00ff, ag == ag & 0xff00_ff00;
    parts(rb | ag, round255(b * a), round255(g * a), round255(r * a), round255(t * a));
    if premultiplied(p) {
        assert forall|i: int| 0 <= i < 3 implies #[trigger] channel(rb | ag, i) <= channel(rb | ag, 3) by {
            assert(channel(p, i) * a <= t * a) by (nonlinear_arith) requires channel(p, i) <= t, 0 <= a;
        }
    }
}
/// Adding pixels adds their channels as long as each sum fits.
pub proof fn sum(p: u32, q: u32)
    requires forall|i: int| 0 <= i < 4 ==> #[trigger] channel(p, i) + channel(q, i) <= 255,
    ensures
        p + q <= u32::MAX,
        forall|i: int| 0 <= i < 4 ==> #[trigger] channel((p + q) as u32, i) == channel(p, i) + channel(q, i),
{
    whole(p);
    whole(q);
    assert(channel(p, 0) + channel(q, 0) <= 255 && channel(p, 1) + channel(q, 1) <= 255 && channel(p, 2) + channel(q, 2) <= 255 && channel(p, 3) + channel(q, 3) <= 255);
    parts((p + q) as u32, channel(p, 0) + channel(q, 0), channel(p, 1) + channel(q, 1), channel(p, 2) + channel(q, 2), channel(p, 3) + channel(q, 3));
}

/// What `s` leaves of `d` has room beside it.
pub proof fn over_fits(d: u32, s: u32)
    requires premultiplied(d), premultiplied(s),
    ensures
        forall|i: int| 0 <= i < 4 ==> 0 <= #[trigger] channel(s, i) + round255(channel(d, i) * (255 - channel(s, 3))) <= 255,
        forall|i: int| 0 <= i < 3 ==> #[trigger] round255(channel(d, i) * (255 - channel(s, 3))) <= round255(channel(d, 3) * (255 - channel(s, 3))),
        channel(s, 3) == 255 ==> forall|i: int| 0 <= i < 4 ==> #[trigger] round255(channel(d, i) * (255 - channel(s, 3))) == 0,
        channel(s, 3) == 0 ==> forall|i: int| 0 <= i < 4 ==> #[trigger] round255(channel(d, i) * (255 - channel(s, 3))) == channel(d, i) && channel(s, i) == 0,
{
    whole(d);
    whole(s);
    let k = 255 - channel(s, 3);
    assert forall|i: int| 0 <= i < 4 implies 0 <= #[trigger] channel(d, i) * k <= channel(d, 3) * k && channel(d, 3) * k <= 255 * k by {
        assert(0 <= channel(d, i) * k <= channel(d, 3) * k <= 255 * k) by (nonlinear_arith)
            requires 0 <= channel(d, i) <= channel(d, 3) <= 255, 0 <= k;
    }
}

/// Parts of two pixels that add up to no more than a whole.
pub proof fn both_fit(d: u32, s: u32, j: int, k: int)
    requires
        premultiplied(d), premultiplied(s),
        k == 255 - channel(s, 3), j == channel(d, 3) || j == 255 - channel(d, 3),
    ensures
        forall|i: int| 0 <= i < 4 ==> 0 <= #[trigger] round255(channel(s, i) * j) + round255(channel(d, i) * k) <= 255,
        forall|i: int| 0 <= i < 3 ==> #[trigger] round255(channel(s, i) * j) <= round255(channel(s, 3) * j),
        forall|i: int| 0 <= i < 3 ==> #[trigger] round255(channel(d, i) * k) <= round255(channel(d, 3) * k),
{
    whole(d);
    whole(s);
    let (a, b) = (channel(s, 3), channel(d, 3));
    assert forall|i: int| 0 <= i < 4 implies 0 <= #[trigger] channel(s, i) * j <= a * j && 0 <= channel(d, i) * k <= b * k by {
        assert(0 <= channel(s, i) * j <= a * j && 0 <= channel(d, i) * k <= b * k) by (nonlinear_arith)
            requires 0 <= channel(s, i) <= a, 0 <= channel(d, i) <= b, 0 <= j, 0 <= k;
    }
    if j == b {
        assert(a * b + b * (255 - a) == 255 * b) by (nonlinear_arith);
        assert(b == 255 ==> a * b == 255 * a && b * k == 255 * k) by (nonlinear_arith);
    } else {
        assert(a * (255 - b) + b * (255 - a) + a * b + (255 - a) * (255 - b) == 255 * 255) by (nonlinear_arith);
        assert(0 <= a * b && 0 <= (255 - a) * (255 - b)) by (nonlinear_arith) requires 0 <= a <= 255, 0 <= b <= 255;
    }
}
pub proof fn premul_fits(c: int, a: int)
    requires 0 <= c <= 255, 0 <= a <= 255,
    ensures 0 <= c * a <= 65025, round255(c * a) <= a, a == 255 ==> round255(c * a) == c,
{
    assert(0 <= c * a <= 255 * a <= 65025) by (nonlinear_arith) requires 0 <= c <= 255, 0 <= a <= 255;
}
/// Four bytes put together make the pixel with these channels.
pub proof fn pack(b: u32, g: u32, r: u32, a: u32)
    requires b <= 255, g <= 255, r <= 255, a <= 255,
    ensures ({
        let p = a << 24 | r << 16 | g << 8 | b;
        channel(p, 0) == b && channel(p, 1) == g && channel(p, 2) == r && channel(p, 3) == a
    }),
{
    let p = a << 24 | r << 16 | g << 8 | b;
    assert(p & 255 == b && (p >> 8) & 255 == g && (p >> 16) & 255 == r && p >> 24 == a) by (bit_vector)
        requires p == a << 24 | r << 16 | g << 8 | b, b <= 255, g <= 255, r <= 255, a <= 255;
}

/// Two mixed channels side by side, 16 bits apart.
proof fn mixed(p: int, q: int, x: int, y: int, t: int)
    requires 0 <= p <= 255, 0 <= q <= 255, 0 <= x <= 255, 0 <= y <= 255, 0 <= t <= 256,
    ensures ({
        let (u, w) = (p * (256 - t) + x * t + 128, q * (256 - t) + y * t + 128);
        let v = (p + q * 0x1_0000) * (256 - t) + (x + y * 0x1_0000) * t + 0x0080_0080;
        &&& 0 <= (p + q * 0x1_0000) * (256 - t) <= v <= u32::MAX
        &&& 0 <= (x + y * 0x1_0000) * t
        &&& 0 <= u / 256 <= 255 && 0 <= w / 256 <= 255
        &&& (v as u32 >> 8) & 0x00ff_00ff == u / 256 + (w / 256) * 0x1_0000
        &&& v as u32 & 0xff00_ff00 == (u / 256 + (w / 256) * 0x1_0000) * 256
    }),
{
    assert(0 <= p * (256 - t) <= 255 * (256 - t) && 0 <= x * t <= 255 * t && 0 <= q * (256 - t) <= 255 * (256 - t) && 0 <= y * t <= 255 * t) by (nonlinear_arith)
        requires 0 <= p <= 255, 0 <= q <= 255, 0 <= x <= 255, 0 <= y <= 255, 0 <= t <= 256;
    assert((p + q * 0x1_0000) * (256 - t) == p * (256 - t) + (q * (256 - t)) * 0x1_0000) by (nonlinear_arith);
    assert((x + y * 0x1_0000) * t == x * t + (y * t) * 0x1_0000) by (nonlinear_arith);
    let (u, w) = ((p * (256 - t) + x * t + 128) as u32, (q * (256 - t) + y * t + 128) as u32);
    let v = (u + w * 0x1_0000) as u32;
    assert((v >> 8) & 0x00ff_00ff == add(u / 256, mul(w / 256, 0x1_0000)) && v & 0xff00_ff00 == mul(add(u / 256, mul(w / 256, 0x1_0000)), 256)) by (bit_vector)
        requires v == add(u, mul(w, 0x1_0000)), u <= 65408, w <= 65408;
}
pub proof fn mix_bits(p: u32, q: u32, t: u32)
    requires t <= 256,
    ensures ({
        let rb = (p & 0x00ff_00ff) * (256 - t) + (q & 0x00ff_00ff) * t + 0x0080_0080;
        let ag = ((p >> 8) & 0x00ff_00ff) * (256 - t) + ((q >> 8) & 0x00ff_00ff) * t + 0x0080_0080;
        let r = ((rb as u32 >> 8) & 0x00ff_00ff) | (ag as u32 & 0xff00_ff00);
        &&& 0 <= (p & 0x00ff_00ff) * (256 - t) <= rb <= u32::MAX
        &&& 0 <= ((p >> 8) & 0x00ff_00ff) * (256 - t) <= ag <= u32::MAX
        &&& 0 <= (q & 0x00ff_00ff) * t && 0 <= ((q >> 8) & 0x00ff_00ff) * t
        &&& forall|i: int| 0 <= i < 4 ==> #[trigger] channel(r, i) == (channel(p, i) * (256 - t) + channel(q, i) * t + 128) / 256
        &&& premultiplied(p) && premultiplied(q) ==> premultiplied(r)
    }),
{
    whole(p);
    whole(q);
    mixed(channel(p, 0), channel(p, 2), channel(q, 0), channel(q, 2), t as int);
    mixed(channel(p, 1), channel(p, 3), channel(q, 1), channel(q, 3), t as int);
    let rb = ((p & 0x00ff_00ff) * (256 - t) + (q & 0x00ff_00ff) * t + 0x0080_0080) as u32;
    let ag = (((p >> 8) & 0x00ff_00ff) * (256 - t) + ((q >> 8) & 0x00ff_00ff) * t + 0x0080_0080) as u32;
    let r = ((rb >> 8) & 0x00ff_00ff) | (ag & 0xff00_ff00);
    assert(((rb >> 8) & 0x00ff_00ff) | (ag & 0xff00_ff00) == add((rb >> 8) & 0x00ff_00ff, ag & 0xff00_ff00)) by (bit_vector);
    let c = |i: int| (channel(p, i) * (256 - t) + channel(q, i) * t + 128) / 256;
    parts(r, c(0), c(1), c(2), c(3));
    if premultiplied(p) && premultiplied(q) {
        assert forall|i: int| 0 <= i < 3 implies #[trigger] channel(r, i) <= channel(r, 3) by {
            assert(channel(p, i) * (256 - t) <= channel(p, 3) * (256 - t) && channel(q, i) * t <= channel(q, 3) * t) by (nonlinear_arith)
                requires channel(p, i) <= channel(p, 3), channel(q, i) <= channel(q, 3), 0 <= t <= 256;
        }
    }
}

// ---------- areas ----------

/// Each row is in one band and in no other.
pub proof fn one_owner(y0: int, y1: int, n: int, y: int)
    requires y0 <= y < y1, (n - 1) * 64 < y1 - y0 <= n * 64,
    ensures
        0 <= (y - y0) / 64 < n,
        forall|i: int| 0 <= i < n ==> (#[trigger] (y0 + i * 64) <= y < vstd::math::min(y0 + (i + 1) * 64, y1) <==> i == (y - y0) / 64),
{
}
pub proof fn inside(x: int, y: int, w: int, h: int)
    requires 0 <= x < w, 0 <= y < h,
    ensures 0 <= y * w, y * w + x < w * h,
{
    assert(y * w + x < w * h && 0 <= y * w) by (nonlinear_arith) requires 0 <= x < w, 0 <= y < h;
}

// ---------- numbers in files ----------

pub proof fn number2(b: Seq<u8>, o: int)
    requires 0 <= o, o + 2 <= b.len(),
    ensures number(b.subrange(o, o + 2)) == b[o] * 256 + b[o + 1],
{
    let s = b.subrange(o, o + 2);
    reveal_with_fuel(number, 3);
    assert(s.drop_last().drop_last().len() == 0);
}
/// A number is made of the number in its first `m` bytes and that in its last `n`.
pub proof fn number_split(b: Seq<u8>, o: int, m: int, n: int)
    requires 0 <= o, 0 <= m, 0 <= n, o + m + n <= b.len(),
    ensures
        number(b.subrange(o, o + m + n)) == number(b.subrange(o, o + m)) * vstd::arithmetic::power::pow(256, n as nat) + number(b.subrange(o + m, o + m + n)),
        vstd::arithmetic::power::pow(256, 2) == 0x1_0000,
        vstd::arithmetic::power::pow(256, 4) == 0x1_0000_0000,
    decreases n,
{
    use vstd::arithmetic::power::*;
    reveal(pow);
    assert(pow(256, 2) == 0x1_0000) by (compute);
    assert(pow(256, 4) == 0x1_0000_0000) by (compute);
    let (all, x, y) = (b.subrange(o, o + m + n), b.subrange(o, o + m), b.subrange(o + m, o + m + n));
    if n == 0 {
        assert(all =~= x);
        assert(y.len() == 0);
    } else {
        number_split(b, o, m, n - 1);
        assert(all.drop_last() =~= b.subrange(o, o + m + n - 1));
        assert(y.drop_last() =~= b.subrange(o + m, o + m + n - 1));
        let (u, v, w) = (number(x), pow(256, (n - 1) as nat), number(y.drop_last()));
        assert(pow(256, n as nat) == 256 * v);
        assert((u * v + w) * 256 == u * (256 * v) + w * 256) by (nonlinear_arith);
    }
}

// ---------- the budget ----------

pub proof fn kept_next(h: Seq<(usize, u64)>, d: Seq<bool>, k: int)
    requires 0 <= k < h.len(), h.len() == d.len(),
    ensures kept(h.take(k + 1), d.take(k + 1)) == kept(h.take(k), d.take(k)) + if d[k] { 0 } else { h[k].0 as int },
{
    assert(h.take(k + 1).drop_last() =~= h.take(k));
    assert(d.take(k + 1).drop_last() =~= d.take(k));
}
pub proof fn kept_part(h: Seq<(usize, u64)>, d: Seq<bool>, k: int)
    requires 0 <= k <= h.len(), h.len() == d.len(),
    ensures 0 <= kept(h.take(k), d.take(k)) <= kept(h, d),
    decreases h.len() - k + h.len(),
{
    if k < h.len() {
        kept_part(h, d, k + 1);
        kept_next(h, d, k);
        kept_nonneg(h.take(k), d.take(k));
    } else {
        assert(h.take(k) =~= h && d.take(k) =~= d);
        kept_nonneg(h, d);
    }
}
proof fn kept_nonneg(h: Seq<(usize, u64)>, d: Seq<bool>)
    ensures 0 <= kept(h, d),
    decreases h.len(),
{
    if h.len() > 0 {
        kept_nonneg(h.drop_last(), d.drop_last());
    }
}
pub proof fn kept_drop(h: Seq<(usize, u64)>, d: Seq<bool>, i: int)
    requires 0 <= i < h.len(), h.len() == d.len(), !d[i],
    ensures kept(h, d.update(i, true)) == kept(h, d) - h[i].0, h[i].0 <= kept(h, d),
    decreases h.len(),
{
    let e = d.update(i, true);
    kept_nonneg(h.drop_last(), d.drop_last());
    if i == h.len() - 1 {
        assert(e.drop_last() =~= d.drop_last());
    } else {
        kept_drop(h.drop_last(), d.drop_last(), i);
        assert(e.drop_last() =~= d.drop_last().update(i, true));
    }
}
/// Entries not dropped: what the loop runs out of.
pub open spec fn kept_count(d: Seq<bool>) -> nat
    decreases d.len()
{
    if d.len() == 0 { 0 } else { kept_count(d.drop_last()) + if d.last() { 0nat } else { 1nat } }
}
pub proof fn count_drop(d: Seq<bool>, i: int)
    requires 0 <= i < d.len(), !d[i],
    ensures kept_count(d.update(i, true)) < kept_count(d),
    decreases d.len(),
{
    let e = d.update(i, true);
    if i == d.len() - 1 {
        assert(e.drop_last() =~= d.drop_last());
    } else {
        count_drop(d.drop_last(), i);
        assert(e.drop_last() =~= d.drop_last().update(i, true));
    }
}

}
