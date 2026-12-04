import sys,os,struct,collections; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
w=int(sys.argv[1],16); a=0x10000; m=MBI(); c=collections.Counter()
while a<0x10000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x700 and m.s<(1<<28):
        d=rd(m.b,m.s)
        if d:
            v=np.frombuffer(d[:len(d)&~3],dtype='<u4')
            for i in np.nonzero(v==w)[0]:
                i=int(i)
                if i>=8 and i+8<len(v) and (0xe4e4e4e4 in v[i-16:i].tolist()): c[' '.join('%x'%x for x in v[i-8:i+8])]+=1
    a=(m.b or 0)+m.s
for s_,n in c.most_common(12): print(n,s_)
