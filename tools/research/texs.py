import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
B=find_base(); VT=struct.pack('<Q',B+0x61ecdb0)
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
a=0x100000000; m=MBI(); n=0; fm={}
out=open(os.path.dirname(os.path.abspath(__file__))+'/texs.txt','w')
while a<0x7fff00000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0x66 and not m.pr&0x100 and m.s<1<<30 and m.b<0x1000000000:
        d=rd(m.b,m.s) or b''; i=d.find(VT)
        while i>=0:
            if i%8==0 and i+0x50<=len(d):
                w,hh,depth,f=struct.unpack_from('<4H',d,i+0x38); data=struct.unpack_from('<Q',d,i+0x18)[0]
                fmt=f>>8; fm[(fmt,w,hh)]=fm.get((fmt,w,hh),0)+1; n+=1
                out.write('%x %x %d %d %x %s\n'%(m.b+i,data,w,hh,fmt,d[i:i+0x50].hex()))
            i=d.find(VT,i+1)
    a=(m.b or 0)+m.s
print(n); print(sorted(fm.items(),key=lambda x:-x[1])[:30])
