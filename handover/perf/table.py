import json,sys,statistics as S
r=[json.loads(l) for l in open(sys.argv[1])]
g=lambda d,k:[x[k] for x in r if x['dir']==d and k in x]
print({(d,p):sum(x['dir']==d and x['part']==p for x in r) for d in ('a2','a2x','b') for p in ('work','todo')})
f=lambda v:f"{S.median(v):7.2f} ({min(v):.1f}-{max(v):.1f})" if v else '-'
for a in ['step','fling','idle','letter','add','toggle','hover','delete','filter','toggleAll','caret']:
  for p in ['work','page','worker','gpu','queue','pageRest','fake','pageMost','shown','until','all']:
    k=f'{a}.{p}'
    if g('a2',k): print(f'{k:18}',*[f'{f(g(d,k)):26}' for d in ('a2','a2x','b')])
