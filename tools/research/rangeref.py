import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
lo,hi=int(sys.argv[1],16),int(sys.argv[2],16)
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
a=0x10000; m=MBI(); n=0
while a<0x7fffffff0000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x700 and m.s<(1<<30):
        d=rd(m.b,m.s)
        if d:
            v=np.frombuffer(d[:len(d)&~7],dtype='<u8')
            for i in np.nonzero((v>=lo)&(v<hi))[0]:
                ad=m.b+8*int(i)
                if lo<=ad<hi: continue
                n+=1
                if n<40: print(hex(ad),'->',hex(int(v[i])),' '.join('%x'%x for x in struct.unpack('<6Q',rd(ad-0x10,0x30))))
    a=(m.b or 0)+m.s
print('total',n)
