#!/usr/bin/env bash
# Prove crates/plume-kernel with Verus, and proofs/Plume.lean with Lean where it is installed.
#
#   tools/verify.sh            check the proofs
#   tools/verify.sh mutants    also break the code in ways listed below; each has to be refused
#
# The first run fetches Verus and the Rust toolchain it needs into testdata/verus (about 1 GB).
set -euo pipefail
cd "$(dirname "$0")/.."
VERUS=0.2026.12.20.7c69201
RUST=1.100.1
case "$(uname -s)-$(uname -m)" in
  MINGW*|MSYS*) OS=x86-win HOST=x86_64-pc-windows-msvc ;;
  Linux-x86_64) OS=x86-linux HOST=x86_64-unknown-linux-gnu ;;
  Linux-*) OS=arm64-linux HOST=aarch64-unknown-linux-gnu ;;
  Darwin-arm64) OS=arm64-macos HOST=aarch64-apple-darwin ;;
  *) OS=x86-macos HOST=x86_64-apple-darwin ;;
esac
D=testdata/verus
mkdir -p $D
export RUSTUP_HOME="$PWD/$D/rustup"
[ "${OS#*-}" = win ] && RUSTUP_HOME="$(cygpath -m "$RUSTUP_HOME")"
if [ ! -d $D/verus-$OS ]; then
  curl -fsSLo $D/verus.zip "https://github.com/verus-lang/verus/releases/download/release/$VERUS/verus-$VERUS-$OS.zip"
  (cd $D && unzip -q verus.zip && rm verus.zip)
fi
rustup toolchain list 2>/dev/null | grep -q "^$RUST-" ||
  rustup toolchain install "$RUST-$HOST" --profile minimal --component rustc-dev,llvm-tools --no-self-update

prove() { "$D/verus-$OS/verus" --crate-type=lib --crate-name plume_kernel --edition=2021 "$1/lib.rs" "${@:2}" 2>&1; }
SRC=crates/plume-kernel/src

# A function without a contract would pass without being looked at.
awk '/^ *#\[/{a=1} /^\)\)\]/{c=1} /^(pub )?fn /{if(!c){print FILENAME": no contract: "$0; bad=1} c=0} END{exit bad}' $SRC/{area,budget,bytes,pixel}.rs

T=$(mktemp -d "$PWD/$D/run.XXXXXX")
trap 'rm -rf "$T"' EXIT
LEAN=$(command -v lean || ls testdata/lean/lean-*/bin/lean.exe 2>/dev/null | head -1 || true)
[ -z "$LEAN" ] || { "$LEAN" proofs/Plume.lean > "$T/lean" 2>&1 || echo "error: exit $?" >> "$T/lean"; } &
fail=0
# --no-cheating refuses `assume`, `admit` and everything else that would be taken on trust.
prove $SRC --no-cheating > "$T/verus" || fail=1
cat "$T/verus"
grep -q ' verified, 0 errors' "$T/verus" || fail=1
wait
if [ -z "$LEAN" ]; then
  echo "Lean: not installed, proofs/Plume.lean was not checked"
elif grep -qE 'sorryAx|error|warning' "$T/lean"; then
  cat "$T/lean"
  fail=1
else
  echo "Lean: proofs/Plume.lean holds, $(grep -c 'axioms' "$T/lean") theorems"
fi
[ "${1:-}" = mutants ] || exit $fail

# file: what to find => what to put there, once
cat > "$T/list" <<'M'
pixel: let v = v + 128; => let v = v + 127;
pixel: (v + (v >> 8)) >> 8 => v >> 8
pixel: (p & 0x00ff_00ff) * a + 0x0080_0080 => (p & 0x00ff_00ff) * a
pixel: scale(d, 255 - a); => scale(d, 256 - a);
pixel: scale(s, d >> 24) => scale(s, 255)
pixel: (p & 0x00ff_00ff) * (256 - t) => (p & 0x00ff_00ff) * (255 - t)
pixel: (ag & 0xff00_ff00) => (ag & 0xff00_ffff)
pixel: (r, g, b) } else => (r, b, g) } else
pixel: a << 24 | r << 16 => a << 24 | r << 15
area: (y1 - y0 - 1) / BAND => (y1 - y0) / BAND
area: if y1 - a < BAND => if y1 < a + BAND
area: if v > last { last } => if v > last { last + 1 }
area: (y - y0) as usize * (x1 - x0) as usize => (y - y0) as usize * (y1 - y0) as usize
area: m as i32 - 1; => m as i32 - 2;
bytes: o > b.len() - 4 => o > b.len() - 3
bytes: if head <= end && end => if end
bytes: len > have - o => len > have
bytes: if at < gone { => if at <= gone {
bytes: o > b.len() - 2 => o + 2 > b.len()
budget: && held[k].1 < now && => &&
budget: held[k].1 < held[best].1 => held[k].1 > held[best].1
budget: while total > budget { => while total >= budget {
budget: total -= held[best].0; => 
M
try() {
  local m=$2 file find put out
  file=${m%%: *} m=${m#*: }
  find=${m%% => *} put=${m#* => }
  mkdir "$T/$1"
  cp $SRC/*.rs "$T/$1"
  FIND=$find PUT=$put perl -0pi -e 's/\Q$ENV{FIND}\E/$ENV{PUT}/' "$T/$1/$file.rs"
  if cmp -s $SRC/$file.rs "$T/$1/$file.rs"; then echo "NOT APPLIED  $file: $find"; return; fi
  out=$(prove "$T/$1" --num-threads 2 --verify-only-module "$file") || true
  if grep -q ' verified, [1-9][0-9]* error' <<<"$out"; then echo "refused   $file: $find => $put"
  elif grep -q ' verified, 0 errors' <<<"$out"; then echo "ACCEPTED  $file: $find => $put"
  else echo "BROKEN    $file: $find => $put"; head -5 <<<"$out"; fi
}
i=100
while IFS= read -r m; do
  i=$((i + 1))
  try $i "$m" > "$T/$i.txt" &
  while [ "$(jobs -rp | wc -l)" -ge 5 ]; do sleep 0.2; done
done < "$T/list"
wait
cat "$T"/*.txt
! grep -qE '^(NOT|ACC|BRO)' "$T"/*.txt && [ $fail = 0 ]
