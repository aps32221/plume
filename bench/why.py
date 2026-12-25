"""Group script-test failures: why.py list.tsv [n] shows the commonest messages and the worst files."""
import sys,re,collections
c=collections.Counter(); ex={}; bad=[]; cur=''
for l in open(sys.argv[1],encoding='utf8',errors='replace'):
    p=l.rstrip('\n').split('\t')
    if p[0]:
        cur=p[0]
        if len(p)<4: continue
        if p[1]!='0' or p[2]!=p[3]: bad.append((int(p[3])-int(p[2]),p[1],p[2]+'/'+p[3],cur))
    else:
        m=re.sub(r'"[^"]*"|\d+','_',p[2])[:110]; c[m]+=1; ex.setdefault(m,(cur,p[1][:60]))
n=int(sys.argv[2]) if len(sys.argv)>2 else 30
for m,k in c.most_common(n): print(k,m,'|',*ex[m])
print('--')
for b in sorted(bad,reverse=True)[:n]: print(*b)
print('no result:',[b[3] for b in bad if b[1] in('-1','-2','-3')][:n])
