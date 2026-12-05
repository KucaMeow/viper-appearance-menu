import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
T=[int(x,16) for x in sys.argv[1:]]; SPAN=0x300
a=0x10000; m=MBI(); CH=1<<26
while a<0x10000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x700:
        for c in range(0,m.s,CH):
            d=rd(m.b+c,min(CH,m.s-c))
            if not d: continue
            v=np.frombuffer(d[:len(d)//8*8],dtype='<u8')
            for t in T:
                for i in np.nonzero((v<=t)&(v>t-SPAN))[0][:6]:
                    print(hex(t),'from',hex(m.b+c+8*int(i)),'=',hex(int(v[i])),flush=True)
    a=(m.b or 0)+m.s
