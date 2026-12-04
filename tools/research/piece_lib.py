import struct, numpy as np
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
def g(a,f): b=rd(a,struct.calcsize(f)); return struct.unpack(f,b)[0] if b else None
def record(B,hsh):
    t=g(B+0xAB566C0,'<Q'); records=g(t+0x10,'<Q'); n=g(t+0x18,'<I')&0x0fffffff; groups=g(t+0x20,'<Q')
    for gi in range(n):
        base=groups+gi*0xd0; ctrl=rd(base,16); keys=rd(base+0x10,12*16)
        for j in range(16):
            if ctrl[j]<0x80 and keys[12*j:12*j+4]==struct.pack('<I',hsh):
                return records+struct.unpack_from('<I',keys,12*j+4)[0]*0x58
def find(B,key,piece):
    rec=record(B,piece); n=g(rec+0xc,'<i'); lst=g(rec+0x10,'<Q'); style=None
    for k_ in range(n):
        if g(lst+k_*0xb8+8,'<Q')==key: style=lst+k_*0xb8+8
    vt=B+0x65C3408; rel=[]; table=None
    a=0x10000; m=MBI()
    while a<0x10000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
        if m.st==0x1000 and m.pr&0xee and not m.pr&0x700 and m.s<(1<<28):
            d=rd(m.b,m.s)
            if d:
                v=np.frombuffer(d[:len(d)&~7],dtype='<u8')
                for i in np.nonzero(v==vt)[0]:
                    o=m.b+8*int(i); hd=rd(o,0x20); ng=struct.unpack_from('<I',hd,0x10)[0]; arr=struct.unpack_from('<Q',hd,0x18)[0]
                    if 0<ng<=0x10000 and ng&(ng-1)==0 and table is None:
                        dd=rd(arr,ng*0x210)
                        if dd and struct.pack('<Q',key) in dd: table=o
                for i in np.nonzero(v[:-5]==key)[0]:
                    i=int(i)
                    if int(v[i+1])==1 and int(v[i+2])==0 and int(v[i+4])==key and m.pr==0x4:
                        rel=[m.b+8*i,m.b+8*(i+4)]
        a=(m.b or 0)+m.s
    return style,rel,table
