import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
B=find_base()
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
def ok(P,b):
    hd=rd(P+0x14,4)
    if not hd: return False
    sel=struct.unpack('<I',hd)[0]
    if sel>1: return False
    c=rd(P+b*0xa0+sel*16+0x24,12)
    if not c: return False
    n=struct.unpack_from('<I',c,0)[0]; arr=struct.unpack_from('<Q',c,4)[0]
    if not (1<n<100000) or not (0x10000<arr<1<<47): return False
    d=rd(arr,n*0x1c)
    if not d: return False
    v=np.frombuffer(d,dtype='<u4').reshape(n,7)
    return ((v[:,0]&0x0fffffff)%503==b).mean()>0.9
cands=set(); a=B; m=MBI()
while a<B+0x20000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr in (0x4,0x8):
        d=rd(m.b,m.s)
        if d:
            v=np.frombuffer(d[:len(d)&~7],dtype='<u8')
            for x in np.unique(v[(v>0x10000)&(v<0x10000000000)]): cands.add(int(x))
    a=(m.b or 0)+m.s
print('candidates',len(cands),flush=True)
for P in cands:
    if sum(ok(P,b) for b in (1,74,200,400))>=2: print('engine?',hex(P))
