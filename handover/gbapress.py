import re,sys,filecmp
n=int(sys.argv[1]); V=sys.argv[2:]
print(f'{n} todos')
for d in V:
    L=open(f'/tmp/gba-{d}-{n}.log',errors='replace').read(); r=re.findall(r'T([! .+]) ([\d.]+) (\d+)',L); c=0
    for i,x in enumerate(r):
        c+=x[0]=='!'
        if c==2*n+1: break
    q=r[i:]; g=lambda k:[float(x[1]) for x in q if x[0]==k]
    p=sorted(g('!')); f=sorted(g('!')+g(' '))
    same=all(filecmp.cmp(f'/tmp/base-{n}-{w}.ppm',f'/tmp/{d}-{n}-{w}.ppm',False) for w in('down','up'))
    print(f"{d:7} panics {L.count('panicked')} presses {len(p)} middle {p[len(p)//2]} most {p[-1]} | frames {len(f)} sum {sum(f):.0f} | work only {len(g('.'))} {sum(g('.')):.0f} | ready {len(g('+'))} {sum(g('+')):.0f} | memory {max(int(x[2]) for x in r)} | same picture {same}")
