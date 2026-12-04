import sys,os,struct,collections; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
L=0xd38adb2d0
l=rd(L,0x20); tex,rec=struct.unpack_from('<Q',l,8)[0],struct.unpack_from('<Q',l,0x18)[0]
print('link',l.hex()); print('tex',hex(tex),'rec',hex(rec))
t=rd(tex,0x60); print('texobj',t.hex())
print('data',hex(struct.unpack_from('<Q',t,0x18)[0]), 'dims',struct.unpack_from('<4H',t,0x38))
r=rd(rec,32); print('rec',r.hex())
H=0x410000; N=0xb900000
d=b''.join(rd(H+o,min(1<<26,N-o)) or b'\0'*min(1<<26,N-o) for o in range(0,N,1<<26))
open('heap2.bin','wb').write(d)
w1,w2=struct.unpack_from('<II',r,4)
hits=[]; i=0
for i in range(0,len(d),32):
    if d[i:i+4]==b'vVIE' and d[i+4:i+12]==r[4:12]: hits.append(hex(H+i))
print('same record at',hits[:20],len(hits))
# kinds census
c=collections.Counter()
for i in range(0,len(d),32):
    if d[i:i+4]==b'vVIE': c[struct.unpack_from('<I',d,i+8)[0]>>30]+=1
print(c)
