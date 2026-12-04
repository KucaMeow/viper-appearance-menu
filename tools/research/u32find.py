import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
want=[int(x,16) for x in sys.argv[1:]]
a=0x10000; m=MBI(); n=0
while a<0x10000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x700 and m.s<(1<<28):
        d=rd(m.b,m.s)
        if d:
            v=np.frombuffer(d[:len(d)&~3],dtype='<u4')
            for w in want:
                for i in np.nonzero(v==w)[0]:
                    ad=m.b+4*int(i); n+=1
                    if n<60: print(hex(w),hex(ad),rd(ad-16,48).hex(' ',4))
    a=(m.b or 0)+m.s
print('total',n)
