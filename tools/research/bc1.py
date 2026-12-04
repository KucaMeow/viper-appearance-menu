import sys,struct
from PIL import Image
im=Image.open(sys.argv[1]).convert('RGB'); W,H=im.size; px=im.load()
def to565(c): return (c[0]>>3)<<11|(c[1]>>2)<<5|(c[2]>>3)
def fr565(v):
    r=(v>>11)&31; g=(v>>5)&63; b=v&31
    return ((r<<3)|(r>>2),(g<<2)|(g>>4),(b<<3)|(b>>2))
out=[]
import random; random.seed(1)
for t in range(4000):
    bx=random.randrange(8,W//4-8); by=random.randrange(8,H//4-8)
    blk=[px[bx*4+i%4,by*4+i//4] for i in range(16)]
    cs=sorted(set(blk))
    if len(cs)<3: continue
    # endpoints: colours exactly 565-representable, pick pair whose interpolations cover all
    ok=None
    cand=[c for c in cs if fr565(to565(c))==c]
    for a in cand:
        for b in cand:
            if a==b: continue
            A,Bv=to565(a),to565(b)
            if A<=Bv: continue
            p=[a,b]+[tuple((2*a[k]+b[k]+1)//3 for k in range(3)),tuple((a[k]+2*b[k]+1)//3 for k in range(3))]
            p2=[a,b]+[tuple((2*a[k]+b[k])//3 for k in range(3)),tuple((a[k]+2*b[k])//3 for k in range(3))]
            for pp in (p,p2):
                def near(c):
                    d=[sum(abs(c[k]-q[k]) for k in range(3)) for q in pp]; i=min(range(4),key=lambda j:d[j]); return i,d[i]
                r=[near(c) for c in blk]
                if all(x[1]<=3 for x in r):
                    idx=0
                    for i,(j,_) in enumerate(r): idx|=j<<(2*i)
                    ok=struct.pack('<HHI',A,Bv,idx); break
            if ok: break
        if ok: break
    if ok: out.append((bx,by,ok.hex()))
    if len(out)>=12: break
for o in out: print(*o)
