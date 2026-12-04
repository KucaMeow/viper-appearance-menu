import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
pats=[bytes.fromhex(x) for x in sys.argv[1:]]
a=0x10000; m=MBI(); CH=1<<28; big=[]
while a<0x7fffffff0000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x100:
        if m.s>=1<<31: big.append((hex(m.b),hex(m.s),hex(m.pr),hex(m.t)))
        if m.s>=1<<31 or os.environ.get('ALL'):
          for o in range(0,m.s,CH):
            d=rd(m.b+o,min(CH+16,m.s-o)) or b''
            for p in pats:
                i=d.find(p)
                while i>=0:
                    if i%8==0: print(p.hex(),hex(m.b+o+i),flush=True)
                    i=d.find(p,i+1)
    a=(m.b or 0)+m.s
print('big',big)
