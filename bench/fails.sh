#!/bin/sh
# fails.sh pattern every-n count: contact sheet of a sample of failing tests
cd "$(dirname "$0")/.."
T=$(grep "$1.*FAIL" bench/out/all.tsv | cut -f1 | grep -v "${4:-@@}" | awk -v n=$2 'NR%n==(n>1?1:0)' | head -$3); echo "$T"; python bench/show.py bench/out/a.png $T
