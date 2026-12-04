import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
B=find_base()
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
IDX=0xd86c; b=IDX%503
a=B; m=MBI()
while a<B+0x20000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr in (0x4,0x8):
        d=rd(m.b,m.s)
        if d:
            L=len(d)
            for sel in (0,1):
                o_cnt=b*0xa0+sel*16+0x24
                # candidate starts P (8-aligned) with [P+0x14]==sel
                u=np.frombuffer(d[:L&~3],dtype='<u4')
                Ps=np.nonzero(u[5:]==sel)[0]*4  # P where u32 at P+0x14 == sel
                Ps=Ps[(Ps%8==0)&(Ps+o_cnt+12<L)]
                for P in Ps:
                    n=struct.unpack_from('<I',d,P+o_cnt)[0]
                    if not 0<n<20000: continue
                    arr=struct.unpack_from('<Q',d,P+o_cnt+4)[0]
                    if not 0x10000<arr<1<<40: continue
                    r=rd(arr,n*0x1c)
                    if not r: continue
                    v=np.frombuffer(r,dtype='<u4').reshape(n,7)
                    if ((v[:,0]&0x0fffffff)%503==b).mean()>0.9 and ((v[:,0]&0x0fffffff)==IDX).any():
                        print('engine at rva %x'%(m.b+P-B),'sel',sel,'n',n,hex(arr)); 
    a=(m.b or 0)+m.s
print('done')
