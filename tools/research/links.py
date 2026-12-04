import sys,os,struct,collections; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
B=find_base(); VT=struct.pack('<Q',B+0x61ecda0)
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
a=0x100000000; m=MBI(); out=open(os.path.dirname(os.path.abspath(__file__))+'/links.txt','w'); vt=collections.Counter(); n=0
while a<0x1000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0x66 and not m.pr&0x100:
      for o in range(0,m.s,1<<28):
        d=rd(m.b+o,min(1<<28,m.s-o)) or b''; i=d.find(VT)
        while i>=0:
            if i%8==0 and i+0x20<=len(d):
                tex,flag,hp=struct.unpack_from('<QQQ',d,i+8)
                t=rd(tex,0x50) if 0x100000000<tex<0x1000000000 else None
                if t:
                    tv=struct.unpack_from('<Q',t,0)[0]-B; w_,h_,_,f=struct.unpack_from('<4H',t,0x38)
                    vt[hex(tv)]+=1; n+=1
                    out.write('%x %x %x %x %d %d %x %x\n'%(m.b+o+i,tex,hp,tv,w_,h_,f>>8,struct.unpack_from('<Q',t,0x18)[0]))
            i=d.find(VT,i+1)
    a=(m.b or 0)+m.s
print(n,vt.most_common(10))
