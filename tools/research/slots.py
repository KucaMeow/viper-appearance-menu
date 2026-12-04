import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
want=[int(x) for x in sys.argv[1:]]
a=0x10000; m=MBI(); out=[]
while a<0x10000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x700:
        for o in range(0,m.s,1<<26):
            d=rd(m.b+o,min(1<<26,m.s-o))
            if not d or len(d)<4: continue
            v=np.frombuffer(d[:len(d)&~3],dtype='<u4')
            for w in want:
                for i in np.nonzero(v==w)[0]: out.append((m.b+o+4*int(i),w))
    a=(m.b or 0)+m.s
out.sort(); print(len(out))
# clusters: hits of different wanted values within 0x400
for i,(ad,w) in enumerate(out):
    near={w2 for ad2,w2 in out[max(0,i-20):i+20] if abs(ad2-ad)<0x400}
    if len(near)>=2: print(hex(ad),w,sorted(near))
