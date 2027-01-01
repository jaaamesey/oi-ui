# The table: for each action the sum and its parts, and whether the plan calls the difference real. Usage: say.py FILE ROUNDS
import json,sys,statistics as S
n=int(sys.argv[2]); r=[x for x in map(json.loads,open(sys.argv[1])) if x['round']<=n]
g={(x['dir'],x['part'],x['round']):x for x in r}
rounds=[i for i in range(1,n+1) if all((d,p,i) in g for d in('a2','a2x','b') for p in('work','todo'))]; print('whole rounds',rounds)
def v(d,k,p): return [sum(g[(d,p,i)][q] for q in k) for i in rounds]
def line(name,k,p):
  a,x,b=(v(d,k,p) for d in('a2','a2x','b')); ma,mx,mb=map(S.median,(a,x,b)); both=S.median(a+x)
  low=sum(q<w for q,w in zip(b,a)); side=max(low,len(rounds)-low)
  diff=mb/ma-1; real=abs(diff)>.1 and abs(mb-ma)>2*abs(mx-ma) and side>=5
  print(f"{name:16} a2 {ma:7.2f} a2x {mx:7.2f} [{min(a+x):6.1f}-{max(a+x):6.1f}]  b {mb:7.2f} [{min(b):6.1f}-{max(b):6.1f}]  {diff*100:+5.0f}%  same side {side}/{len(rounds)} {'REAL' if real else ''}")
for a in ['step','fling','letter','add','toggle','hover','delete','filter','toggleAll','caret','idle']:
  p='work' if a in('step','fling','idle') else 'todo'; f=lambda *q:[f'{a}.{z}' for z in q]
  line(a+' ALL',f('work'),p); line('  page',f('page'),p); line('  worker',f('worker'),p); line('  page+worker',f('page','worker'),p); line('  gpu process',f('gpu'),p); line('  softw. GPU',f('fake','queue'),p); line('  old way',f('work','queue'),p); line('  shown',f('shown'),p)
  if p=='todo' and a!='caret': line('  until',f('until'),p)
  if a in('step','fling'): line('  pageMost',f('pageMost'),p)
line('fling total',['fling.all'],'work')
