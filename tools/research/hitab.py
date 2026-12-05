import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
a=0x10000; m=MBI(); n=0
want=[(0x1E3,0),(0x18F,-0x20),(0x1EE,0x84)]
while a<0x10000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x700 and m.s<(1<<30):
        d=rd(m.b,m.s)
        if d:
            for dt,sh in (('<u2',0),('<u4',16),('<u4',0)):
                sz=2 if dt=='<u2' else 4
                v=np.frombuffer(d[:len(d)//sz*sz],dtype=dt).astype(np.int64)
                for i in np.nonzero(((v>>sh)&0xFFFF)==0x1E3)[0]:
                    i=int(i)
                    for s in range(1,64//sz+1):
                        j1=i-0x20*s; j2=i+0x84*s
                        if j1>=0 and j2<len(v) and ((v[j1]>>sh)&0xFFFF)==0x18F and ((v[j2]>>sh)&0xFFFF)==0x1EE:
                            print(dt,sh,'at',hex(m.b+sz*i),'stride',sz*s,'val',hex(int(v[i])),flush=True); n+=1
    a=(m.b or 0)+m.s
print('done',n)
