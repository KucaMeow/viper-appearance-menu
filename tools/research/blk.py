import sys,os,struct,collections; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
want=[int(x,16) for x in sys.argv[1:]]
a=0x10000; m=MBI(); c=collections.Counter()
while a<0x10000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x700:
        for o in range(0,m.s,1<<26):
            d=rd(m.b+o,min(1<<26,m.s-o))
            if not d or len(d)<64: continue
            v=np.frombuffer(d[:len(d)&~3],dtype='<u4')
            for w in want:
                for i in np.nonzero(v[:-8]==w)[0]:
                    if v[i+3]==0x20: c[(w,)+tuple(int(x) for x in v[i:i+7])]+=1; print(hex(m.b+o+4*int(i)),flush=True)
    a=(m.b or 0)+m.s
for kk,n in c.most_common(10): print(n,' '.join('%x'%x for x in kk))
