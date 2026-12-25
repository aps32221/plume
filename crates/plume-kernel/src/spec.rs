//! What the contracts mean. Together with the contracts, this is all there is to read and believe.
use vstd::prelude::*;

verus! {

// ---------- pixels: 0xAARRGGBB, colours already multiplied by alpha ----------

/// Channel `i` of a pixel: blue, green, red, alpha.
pub open spec fn channel(p: u32, i: int) -> int {
    if i == 0 { (p & 255) as int }
    else if i == 1 { ((p >> 8) & 255) as int }
    else if i == 2 { ((p >> 16) & 255) as int }
    else { (p >> 24) as int }
}
/// The whole number nearest to `v / 255`. There is never a tie: `proof::nearest`.
pub open spec fn round255(v: int) -> int {
    (2 * v + 255) / 510
}
/// No colour is stronger than its alpha.
pub open spec fn premultiplied(p: u32) -> bool {
    forall|i: int| 0 <= i < 3 ==> #[trigger] channel(p, i) <= channel(p, 3)
}

// ---------- numbers in files, most significant byte first ----------

pub open spec fn number(b: Seq<u8>) -> int
    decreases b.len()
{
    if b.len() == 0 { 0 } else { number(b.drop_last()) * 256 + b.last() }
}
/// The number in the `n` bytes at `o`, if they are all there.
pub open spec fn number_at(b: Seq<u8>, o: int, n: int) -> Option<int> {
    if o + n <= b.len() { Some(number(b.subrange(o, o + n))) } else { None }
}
/// Where the contents of the first MP4 box in `b` begin and end (ISO/IEC 14496-12, 4.2).
pub open spec fn first_box(b: Seq<u8>) -> Option<(int, int)> {
    if b.len() < 8 {
        None
    } else {
        let short = number(b.subrange(0, 4));
        let (head, end) = if short == 1 {
            // A 64-bit size follows the kind.
            (16, if b.len() >= 16 { number(b.subrange(8, 16)) } else { 0 })
        } else if short == 0 {
            // To the end of the file.
            (8, b.len() as int)
        } else {
            (8, short)
        };
        if head <= end <= b.len() { Some((head, end)) } else { None }
    }
}

// ---------- a budget of memory ----------

/// `n` entries, none dropped.
pub open spec fn none(n: nat) -> Seq<bool> {
    Seq::new(n, |i: int| false)
}
/// Bytes of the entries that are not dropped.
pub open spec fn kept(held: Seq<(usize, u64)>, dropped: Seq<bool>) -> int
    decreases held.len()
{
    if held.len() == 0 {
        0
    } else {
        kept(held.drop_last(), dropped.drop_last()) + if dropped.last() { 0 } else { held.last().0 as int }
    }
}

}
