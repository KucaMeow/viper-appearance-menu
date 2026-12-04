import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
BUMP=struct.pack('<Q',0x8000000d0be23040)
a=0x100000000; m=MBI()
while a<0x7fff00000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0x66 and not m.pr&0x100 and m.s<1<<30:
        d=rd(m.b,m.s) or b''; i=d.find(BUMP)
        while i>=0:
            t=m.b+i-40
            print(hex(t),[hex(struct.unpack_from('<Q',d,i-40+8*j)[0]) if i-40+8*j>=0 else '?' for j in range(7)])
            i=d.find(BUMP,i+1)
    a=(m.b or 0)+m.s
