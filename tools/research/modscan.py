import sys,os,struct,re; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
B=find_base()
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
a=B; m=MBI(); found=[]
while a<B+0x20000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr in (0x04,0x08):
        d=rd(m.b,m.s)
        if d:
            q=np.frombuffer(d[:len(d)&~7],dtype='<u8')
            for i in range(len(q)-20):
                vt=int(q[i])
                if not (B<=vt<B+0x8000000): continue
                ext=int(q[i+14])&0xffffffff; hi=int(q[i+15])>>56
                e=ext.to_bytes(4,'little').rstrip(b'\0')
                if hi in (0x83,0x84) and 2<=len(e)<=4 and re.fullmatch(rb'[a-z]+',e):
                    p=m.b+8*i; nm=d[8*i+0x18:8*i+0x30].split(b'\0')[0]
                    if not re.fullmatch(rb'[A-Za-z]{3,}',nm or b'-'):
                        np_=int(q[i+3]); nm=(rd(np_,40) or b'').split(b'\0')[0] if 0x10000<np_<1<<47 else b'?'
                    found.append((hex(p-B),nm.decode('latin1')[:28],e.decode(),hex(int(q[i+6])&0xffffffff),hex(int(q[i+2])&0xffffffff),hex(int(q[i+9])&0xffffffff)))
    a=(m.b or 0)+m.s
for f in sorted(found,key=lambda x:x[2]): print(*f)
