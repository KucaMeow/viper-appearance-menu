import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
H=0x410000
want={H+32*int(s,16):s for s in sys.argv[1:]}
a=0x10000; m=MBI(); out=[]
while a<0x10000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x700:
        for o in range(0,m.s,1<<26):
            d=rd(m.b+o,min(1<<26,m.s-o))
            if not d or len(d)<8: continue
            v=np.frombuffer(d[:len(d)&~7],dtype='<u8')
            for w,s in want.items():
                for i in np.nonzero(v==w)[0]: out.append((s,m.b+o+8*int(i)))
    a=(m.b or 0)+m.s
for s,ad in sorted(out):
    tex=ad-0x18-0x50
    print(s,hex(ad),'tex?',hex(tex),rd(tex,0x40).hex() if rd(tex,0x40) else '')
