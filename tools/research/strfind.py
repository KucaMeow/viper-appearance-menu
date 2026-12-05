import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
pats=[p.encode() for p in sys.argv[1:]]+[p.encode('utf-16-le') for p in sys.argv[1:]]
a=0x10000; m=MBI(); CH=1<<26; n=0
while a<0x10000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x700:
        for c in range(0,m.s,CH):
            d=rd(m.b+c,min(CH,m.s-c))
            if not d: continue
            for p in pats:
                i=d.find(p)
                while i!=-1 and n<30:
                    print(hex(m.b+c+i), d[max(0,i-48):i+64]); n+=1
                    i=d.find(p,i+1)
    a=(m.b or 0)+m.s
