//! Small functions the engine runs, proved correct as they stand here.
//!
//! The approach is that of Anthropic's Rattle, for Rust and with [Verus](https://github.com/verus-lang/verus):
//!
//! - Every function has a contract. A caller, or a reader, needs that and [`spec`], never a proof.
//! - What a fast function returns is said by a slow, plain definition.
//! - Nothing is assumed: `tools/verify.sh` runs Verus with `--no-cheating`.
//!
//! An ordinary build sees plain Rust without any dependency: all contracts are behind
//! `cfg(verus_only)`. `proofs/README.md` lists what has to be trusted.
#![no_std]
#![cfg_attr(verus_only, feature(proc_macro_hygiene))]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod area;
pub mod budget;
pub mod bytes;
pub mod pixel;
#[cfg(verus_only)]
pub mod proof;
#[cfg(verus_only)]
pub mod spec;

/// What the contract of a function demands of callers that are not verified, checked in debug builds.
macro_rules! needs {
    ($($t:tt)*) => {
        #[cfg(not(verus_only))]
        debug_assert!($($t)*);
    };
}
pub(crate) use needs;
