import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
B=find_base()
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
names=[n.encode() for n in sys.argv[1:]]
# image regions
regs=[]; a=B; m=MBI()
while a<B+0x20000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and not m.pr&0x701: regs.append((m.b,m.s,m.pr))
    a=(m.b or 0)+m.s
addr={}
for b,s,p in regs:
    d=rd(b,s) or b''
    for n in names:
        i=d.find(b'\0'+n+b'\0')
        if i>=0: addr[n]=b+i+1
print({k.decode():hex(v-B) for k,v in addr.items()})
# pointers to those strings anywhere in title memory (<1TiB) and image
want=set(addr.values())
a=0x10000; m=MBI()
while a<0x7fffffff0000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x701 and m.s<(1<<30) and (m.b<0x10000000000 or B<=m.b<B+0x20000000):
        d=rd(m.b,m.s)
        if d:
            v=np.frombuffer(d[:len(d)&~7],dtype='<u8')
            for w in want:
                for i in np.nonzero(v==w)[0]:
                    ad=m.b+8*int(i); n=[k for k,x in addr.items() if x==w][0].decode()
                    print(n,'ptr at',hex(ad),'(rva %x)'%(ad-B) if B<=ad<B+0x20000000 else '', ' '.join('%x'%x for x in struct.unpack('<6Q',rd(ad-0x18,0x30))))
    a=(m.b or 0)+m.s
