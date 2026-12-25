//! Keeping what can be made again within a budget of memory.
use alloc::vec::Vec;
#[cfg(verus_only)]
use crate::{proof::*, spec::*};
#[cfg(verus_only)]
use vstd::prelude::*;

/// Which entries, each with its size and the time it was last used, to drop so that the others take
/// up no more than `budget` bytes. What is in use `now` stays, whatever the budget.
#[cfg_attr(verus_only, verus_spec(r =>
    requires kept(held@, none(held.len() as nat)) <= usize::MAX,
    ensures
        r.len() == held.len(),
        // Nothing in use is dropped.
        forall|i: int| 0 <= i < r.len() && #[trigger] r[i] ==> held[i].1 < now,
        // The budget holds, unless what is in use alone exceeds it.
        kept(held@, r@) <= budget || forall|i: int| 0 <= i < r.len() && held[i].1 < now ==> #[trigger] r[i],
        // What was used longest ago goes first.
        forall|i: int, j: int| 0 <= i < r.len() && 0 <= j < r.len() && #[trigger] r[i] && !#[trigger] r[j] && held[j].1 < now ==> held[i].1 <= held[j].1,
        // No more goes than has to: without the last one, the budget would not hold.
        (forall|i: int| 0 <= i < r.len() ==> !#[trigger] r[i]) || exists|i: int| 0 <= i < r.len() && #[trigger] r[i] && kept(held@, r@.update(i, false)) > budget,
))]
pub fn evict(held: &[(usize, u64)], budget: usize, now: u64) -> Vec<bool> {
    let n = held.len();
    let mut dropped: Vec<bool> = Vec::with_capacity(n);
    let (mut total, mut k) = (0usize, 0usize);
    #[cfg_attr(verus_only, verus_spec(
        invariant
            k <= n, n == held.len(), dropped.len() == k,
            kept(held@, none(n as nat)) <= usize::MAX,
            forall|i: int| 0 <= i < k ==> !#[trigger] dropped[i],
            total == kept(held@.take(k as int), none(n as nat).take(k as int)),
        decreases n - k,
    ))]
    while k < n {
        #[cfg(verus_only)]
        proof! {
            kept_next(held@, none(n as nat), k as int);
            kept_part(held@, none(n as nat), k + 1);
        }
        total += held[k].0;
        dropped.push(false);
        k += 1;
    }
    #[cfg(verus_only)]
    proof! {
        assert(held@.take(n as int) =~= held@ && none(n as nat).take(n as int) =~= none(n as nat));
        assert(dropped@ =~= none(n as nat));
    }
    #[cfg_attr(verus_only, verus_spec(
        invariant
            n == held.len(), dropped.len() == n,
            total == kept(held@, dropped@),
            forall|i: int| 0 <= i < n && #[trigger] dropped[i] ==> held[i].1 < now,
            forall|i: int, j: int| 0 <= i < n && 0 <= j < n && #[trigger] dropped[i] && !#[trigger] dropped[j] && held[j].1 < now ==> held[i].1 <= held[j].1,
            (forall|i: int| 0 <= i < n ==> !#[trigger] dropped[i]) || exists|i: int| 0 <= i < n && #[trigger] dropped[i] && kept(held@, dropped@.update(i, false)) > budget,
        ensures
            total <= budget || forall|i: int| 0 <= i < n && held[i].1 < now ==> #[trigger] dropped[i],
        decreases kept_count(dropped@),
    ))]
    while total > budget {
        let (mut best, mut k) = (n, 0usize);
        #[cfg_attr(verus_only, verus_spec(
            invariant
                k <= n, n == held.len(), dropped.len() == n,
                best < n ==> !dropped[best as int] && held[best as int].1 < now,
                best <= n,
                forall|i: int| 0 <= i < k && !#[trigger] dropped[i] && held[i].1 < now ==> best < n && held[best as int].1 <= held[i].1,
            decreases n - k,
        ))]
        while k < n {
            if !dropped[k] && held[k].1 < now && (best == n || held[k].1 < held[best].1) {
                best = k;
            }
            k += 1;
        }
        if best == n {
            break;
        }
        #[cfg(verus_only)]
        proof! {
            kept_drop(held@, dropped@, best as int);
            count_drop(dropped@, best as int);
            assert(dropped@.update(best as int, true).update(best as int, false) =~= dropped@);
        }
        total -= held[best].0;
        dropped[best] = true;
    }
    dropped
}
