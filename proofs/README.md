# What is proved, and what you have to trust

Plume has two kinds of proofs.

| | Proved in | About | Tie to the engine |
|---|---|---|---|
| [`crates/plume-kernel`](../crates/plume-kernel/src/lib.rs) | [Verus](https://github.com/verus-lang/verus) | The Rust source the engine is compiled from | None needed: it is the same text |
| [`Plume.lean`](Plume.lean) | Lean 4 | Models of nine algorithms | Random tests in [`model.rs`](../crates/plume/tests/model.rs) |

The first follows [Rattle](https://github.com/anthropics/rattle), Anthropic's verified language. Rattle itself only
makes programs for x86-64 Linux and cannot be linked into a Rust crate, so Plume takes over its method, not its code:

- **Prove the code, not a copy.** Contracts (`requires`, `ensures`) stand on the functions the engine calls.
- **Fast code, slow specification.** `div255` shifts and adds. Its contract says "the whole number nearest to v / 255".
- **Read contracts, not proofs.** [`spec.rs`](../crates/plume-kernel/src/spec.rs) and the contracts are enough to know what is claimed. `proof.rs` is for the checker.
- **No holes.** Verus runs with `--no-cheating`, which refuses `assume`, `admit` and unchecked functions.
- **Break it on purpose.** A contract can be too weak and still hold. `tools/verify.sh mutants` breaks the code in 23 ways, and each has to be refused.

```sh
bash tools/verify.sh            # check all proofs; the first run downloads Verus and a Rust toolchain, about 1 GB
bash tools/verify.sh mutants    # and that broken code is refused, about a minute
```

## What the contracts say

| Function | For every input it accepts |
|---|---|
| `pixel::div255`, `scale` | Each channel is the exact product rounded to the nearest, though two channels are computed at once without a division |
| `pixel::over`, `atop`, `xor`, `mix`, `premul` | No channel overflows into the next one, and no colour becomes stronger than its alpha |
| `area::bands`, `band` | The bands that threads paint cover every row once |
| `area::cell`, `texel`, `stretch` | The index lies inside the picture |
| `bytes::u16_at`, `u32_at`, `u64_at` | The number at that place, or `None`. Never a panic |
| `bytes::box_at` | Agrees with the MP4 standard's definition of a box, stays inside the file, and moves on by at least 8 bytes, so that reading ends |
| `bytes::place` | A sample is handed out only if all of its bytes are there |
| `budget::evict` | Pictures stay within the budget unless what is in use alone exceeds it. Nothing in use is dropped, the oldest go first, and no more than necessary |

All of them end, never panic and never overflow.

## What you have to trust

- **Verus, the solver Z3 and `rustc`.** Unlike Rattle, nothing is proved about the machine code.
- **The definitions** in `spec.rs`, and that the contracts say what they should.
- **The callers.** The engine around the kernel is ordinary Rust, and the proof holds for calls that meet `requires`.
  Debug builds check most of these conditions, but not that pixels are premultiplied. The functions in `bytes` have no conditions.
- **Memory.** Running out of it is not covered.

Only the parts of the MP4 reader named above are proved. The rest of it is tested with hostile and randomly damaged
files in [`hostile.rs`](../crates/plume-media/tests/hostile.rs).

Not covered at all: layout, styles, text, scripts, video decoding, everything in floating point such as blurring and
gradients, and all `unsafe` code. How fast anything runs is measured, not proved.
