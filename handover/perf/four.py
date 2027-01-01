# old, a2 and b side by side, and what the plan calls real. Usage: four.py FILE ROUNDS
import json,sys,statistics as S
n=int(sys.argv[2]); r=[x for x in map(json.loads,open(sys.argv[1])) if x['round']<=n]
D=('old','a2','a2x','b'); g={(x['dir'],x['part'],x['round']):x for x in r}
R=[i for i in range(1,n+1) if all((d,p,i) in g for d in D for p in('work','todo'))]; print('whole rounds',R)
def v(d,k,p): return [sum(g[(d,p,i)][q] for q in k) for i in R]
def real(b,a,x):
  ma,mx,mb=map(S.median,(a,x,b)); low=sum(q<w for q,w in zip(b,a)); side=max(low,len(R)-low)
  return f"{(mb/ma-1)*100 if ma else 0:+4.0f}% {side}/{len(R)}"+('*' if ma and abs(mb/ma-1)>.1 and abs(mb-ma)>2*abs(mx-ma) and side>=5 else ' ')
f=lambda v:f"{S.median(v):7.2f} {min(v):6.1f}-{max(v):<6.1f}"
print(f"{'':18}{'old':>22}{'a2 (both)':>22}{'b':>22}   b to a2     b to old    a2 to old")
def line(name,k,p):
  o,a,x,b=(v(d,k,p) for d in D); print(f"{name:18}{f(o):>22}{f(a+x):>22}{f(b):>22}   {real(b,a,x)}  {real(b,o,[S.median(o)+S.median(x)-S.median(a)])}  {real(a,o,[S.median(o)+S.median(x)-S.median(a)])}")
for a in ['step','fling','letter','add','toggle','hover','delete','filter','toggleAll','caret','idle']:
  p='work' if a in('step','fling','idle') else 'todo'; q=lambda *z:[f'{a}.{y}' for y in z]
  line(a+' ALL',q('work'),p); line('  page',q('page'),p); line('  worker',q('worker'),p); line('  page+worker',q('page','worker'),p); line('  gpu process',q('gpu'),p); line('  software GPU',q('fake','queue'),p); line('  shown',q('shown'),p)
  if p=='todo' and a!='caret': line('  until',q('until'),p)
  if a in('step','fling'): line('  pageMost',q('pageMost'),p)
line('fling total',['fling.all'],'work')
