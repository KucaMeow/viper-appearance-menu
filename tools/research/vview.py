import sys,os,struct,collections; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
T=b'vVIE'; a=0x10000; m=MBI(); regs=collections.Counter(); ex=[]
while a<0x1000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x100:
        for o in range(0,m.s,1<<28):
            d=rd(m.b+o,min(1<<28,m.s-o)) or b''; i=d.find(T)
            while i>=0:
                if i%16==0:
                    regs[(m.b, hex(m.s))]+=1
                    if len(ex)<40: ex.append((hex(m.b+o+i),d[i:i+32].hex()))
                i=d.find(T,i+1)
    a=(m.b or 0)+m.s
for r,c in regs.most_common(20): print(hex(r[0]),r[1],c)
for e in ex: print(*e)
