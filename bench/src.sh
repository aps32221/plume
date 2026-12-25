#!/bin/sh
# src.sh n name...: result and stripped source of tests
cd "$(dirname "$0")/.."; n=$1; shift
python - $n "$@" <<'P'
import sys,re
L=[l.rstrip('\n').split('\t') for l in open('bench/out/all.tsv',encoding='utf8')]
for q in sys.argv[2:]:
    m=[l for l in L if re.search('/'+re.escape(q)+r'\.\w+$',l[0]) or l[0]==q][:1]
    for l in m:
        s=open('testdata/wpt/'+l[0],encoding='utf8',errors='replace').read()
        s=re.sub(r'<(link|meta|title|!DOCTYPE)[^>]*>(?:[^<]*</title>)?|<!--.*?-->','',s,flags=re.S);s=re.sub(r'[ \t]+',' ',s)
        print('=====',*l);print(re.sub(r'\s*\n\s*','\n',s).strip()[-int(sys.argv[1]):])
P
