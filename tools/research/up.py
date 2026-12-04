import sys,os,time; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
B=find_base(); m=MBI()
import numpy as np
def load():
    R=[]; a=0xd00000000
    while a<0xe80000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
        if m.st==0x1000 and m.pr&0x66 and not m.pr&0x100:
            for o in range(0,m.s,1<<26):
                d=rd(m.b+o,min(1<<26,m.s-o))
                if d: R.append((m.b+o,np.frombuffer(d[:len(d)&~7],dtype='<u8')))
        a=(m.b or 0)+m.s
    return R
R=load(); print(sum(len(x[1]) for x in R)>>17,'MB')
def refs(lo,hi):
    out=[]
    for b,x in R:
        for i in np.nonzero((x>=lo)&(x<=hi))[0]: out.append((b+8*int(i),int(x[i])))
    return out
for T in (0xd33ee45c8,0xd346bcad8,0xd37d93688):
    print('table',hex(T))
    d=rd(T-0x60,0x60+0x40); print('  before',d[:0x60].hex(' ',8))
    for at,v in refs(T-0x300,T)[:12]:
        print('   ref',hex(at),'->',hex(v),'(-%x)'%(T-v))
        ctx=rd(at-0x20,0x60); print('      ',[hex(q) for q in struct.unpack('<12Q',ctx)])
