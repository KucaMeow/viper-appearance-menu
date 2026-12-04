import sys,os,struct,collections; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
pat=bytes.fromhex('0004000000000000'+'00040000'+'0100')
a=0x10000; m=MBI(); hits=[]
while a<0x7fffffff0000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0xee and not m.pr&0x700 and m.b>=0x10000000000 and m.t==0x20000 and m.s<=(1<<30):
        for o in range(0,m.s,1<<26):
            d=rd(m.b+o,min(1<<26,m.s-o)) or b''; i=d.find(pat)
            while i>=0: hits.append(m.b+o+i-16); i=d.find(pat,i+1)
    a=(m.b or 0)+m.s
print(len(hits),flush=True)
for x in hits[:40]: print(hex(x), rd(x,56).hex())
hs=sorted(hits); print(collections.Counter(b-a for a,b in zip(hs,hs[1:])).most_common(8))
print(collections.Counter(struct.unpack_from('<HI',rd(x+30,6)) for x in hits).most_common(20))
