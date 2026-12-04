import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
from PIL import Image
im=Image.open(sys.argv[1]).convert('RGB'); px=im.load(); W,H=im.size
fmts=set(int(x,16) for x in sys.argv[2].split(','))
def c565(v):
    r=(v>>11)&31; g=(v>>5)&63; b=v&31; return ((r<<3)|(r>>2),(g<<2)|(g>>4),(b<<3)|(b>>2))
def dec(b):
    a,c,idx=struct.unpack('<HHI',b[:8]); A,Bc=c565(a),c565(c)
    p=[A,Bc]+([tuple((2*A[k]+Bc[k])//3 for k in range(3)),tuple((A[k]+2*Bc[k])//3 for k in range(3))] if a>c else [tuple((A[k]+Bc[k])//2 for k in range(3)),(0,0,0)])
    return [p[(idx>>(2*i))&3] for i in range(16)]
ref=[px[i%4,i//4] for i in range(16)]
seen=set(); res=[]
for l in open(os.path.dirname(os.path.abspath(__file__))+'/links.txt'):
    L,tex,hp,tv,w,hh,f,data=l.split()
    if int(w)!=W or int(hh)!=H or int(f,16) not in fmts or data in seen: continue
    seen.add(data); d=rd(int(data,16),16)
    if not d: continue
    blk=d if int(f,16) in (0x47,0x48) else d[8:]
    e=sum(abs(x[k]-y[k]) for x,y in zip(dec(blk),ref) for k in range(3))
    res.append((e,data,tex,hp,L))
res.sort(); print(len(res)); [print(*r) for r in res[:8]]
