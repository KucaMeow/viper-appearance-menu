import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
B=find_base()
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
IDX=0xd86c; b=IDX%503
def test(P):
    hd=rd(P+0x14,4)
    if not hd: return None
    sel=struct.unpack('<I',hd)[0]
    if sel>1: return None
    c=rd(P+b*0xa0+sel*16+0x24,12)
    if not c: return None
    n=struct.unpack_from('<I',c,0)[0]; arr=struct.unpack_from('<Q',c,4)[0]
    if not (0<n<100000) or not (0x10000<arr<1<<47): return None
    d=rd(arr,n*0x1c)
    if not d: return None
    v=np.frombuffer(d,dtype='<u4').reshape(n,7)
    if n<2 or ((v[:,0]&0x0fffffff)%503==b).mean()<0.9: return None
    i=np.nonzero((v[:,0]&0x0fffffff)==IDX)[0]
    return (sel,n,hex(arr),int(i[0])) if len(i) else None
cands=set()
a=B; m=MBI()
while a<B+0x20000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr in (0x4,0x8):
        d=rd(m.b,m.s)
        if d:
            v=np.frombuffer(d[:len(d)&~7],dtype='<u8')
            for x in np.unique(v[(v>0x10000)&(v<0x10000000000)]): cands.add(int(x))
            # the engine may also be an object inside the image
            for off in range(0,m.s,0x10):
                pass
    a=(m.b or 0)+m.s
print('candidates',len(cands),flush=True)
for P in cands:
    r=test(P)
    if r: print('engine?',hex(P),r)
# also objects inside the image data: test every 16-byte aligned start in writable image sections
a=B; m=MBI()
while a<B+0x20000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr in (0x4,0x8) and m.s<0x4000000:
        for off in range(0,m.s-0x14000,0x8):
            pass
    a=(m.b or 0)+m.s
