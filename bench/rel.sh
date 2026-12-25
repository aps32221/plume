#!/bin/sh
# Build the CLI quickly, run the reftests and list what changed since the last full run.
cd "$(dirname "$0")/.." && cargo build -p plume-cli --profile fast 2>&1 | grep -E "^error" -A9 && exit 1
if [ $# -gt 0 ]; then target/fast/plume.exe reftest testdata/wpt "$@"; exit; fi
mv bench/out/all.tsv bench/out/prev.tsv
target/fast/plume.exe reftest testdata/wpt --slow --list bench/out/all.tsv > bench/out/all.txt; tail -${N:-1} bench/out/all.txt; head -4 bench/out/all.txt
python - <<'P'
r=lambda f:{l.split('\t')[0]:l.split('\t')[1].strip() for l in open(f'bench/out/{f}.tsv',encoding='utf8')}
a,b=r('prev'),r('all');ok={'PASS','BLANK'}
lost=[k for k in b if b[k] not in ok and a.get(k) in ok];won=[k for k in b if b[k] in ok and a.get(k) not in ok]
print('gained',len(won),'lost',len(lost));print('\n'.join(lost[:25]))
print('crash/hang:',[k for k in b if b[k] in('CRASH','TIMEOUT')][:12])
P
