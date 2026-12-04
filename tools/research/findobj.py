import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
B=find_base(); S=B+0xa92e7d0
d=rd(S,0xc0); q=lambda o: struct.unpack_from('<Q',d,o)[0]
objs=q(0x38); n=q(0x40)>>32
O=np.frombuffer(rd(objs,n*8),dtype='<u8')
print('nonzero objs',int((O!=0).sum()))
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
names=[x.encode()+b'.#dr\0' for x in sys.argv[1:]]
a=0x10000; m=MBI(); hits=[]
while a<0x10000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x700 and m.s<(1<<28):
        dd=rd(m.b,m.s)
        if dd:
            for nm in names:
                i=dd.find(nm)
                while i>=0: hits.append((nm,m.b+i)); i=dd.find(nm,i+1)
    a=(m.b or 0)+m.s
nz=np.sort(O[O!=0]); 
for nm,at in hits:
    j=np.searchsorted(nz,at)-1
    ob=int(nz[j]) if j>=0 else 0
    slot=int(np.nonzero(O==ob)[0][0]) if ob else -1
    print(nm[:30],hex(at),'nearest obj below',hex(ob),'dist',hex(at-ob),'slot',hex(slot))
