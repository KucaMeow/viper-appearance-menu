import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
arr=(C.c_void_p*4096)(); need=W.DWORD()
ps.EnumProcessModulesEx(W.HANDLE(h),arr,C.sizeof(arr),C.byref(need),3)
class MI(C.Structure): _fields_=[('b',C.c_void_p),('s',W.DWORD),('e',C.c_void_p)]
dar=None
for x in arr[:need.value//8]:
    if not x: continue
    nm=C.create_unicode_buffer(260); ps.GetModuleBaseNameW(W.HANDLE(h),C.c_void_p(x),nm,260)
    if nm.value.lower().startswith('.victory'):
        mi=MI(); ps.GetModuleInformation(W.HANDLE(h),C.c_void_p(x),C.byref(mi),C.sizeof(mi)); dar=(x,mi.s); print(nm.value,hex(x),hex(mi.s))
B=find_base(); print('game',hex(B))
lo,hi=dar[0],dar[0]+dar[1]
inD=lambda v: lo<=v<hi
# scan game image data for pointers to objects whose vtable is in darner with 139+ code slots
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
a=B; m=MBI(); seen=set()
while a<B+0x20000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr in (0x04,0x08,0x40) :
        d=rd(m.b,m.s)
        if d:
            v=np.frombuffer(d[:len(d)&~7],dtype='<u8')
            for i in np.nonzero((v>0x10000)&(v<0x7fffffffffff)&(v%8==0))[0]:
                p=int(v[i])
                if p in seen: continue
                vt=rd(p,8)
                if not vt: continue
                vt=struct.unpack('<Q',vt)[0]
                if not inD(vt): continue
                seen.add(p)
                t=rd(vt,160*8)
                if not t: continue
                n=sum(1 for j in range(160) if inD(struct.unpack_from('<Q',t,8*j)[0]))
                if n>=139: print('global rva %x -> obj %x vt %x(+%x) slots %d srv %x'%(m.b+8*int(i)-B,p,vt,vt-lo,n,struct.unpack_from('<Q',t,0x90)[0]-lo))
    a=(m.b or 0)+m.s
