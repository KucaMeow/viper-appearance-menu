import sys,os,struct,glob; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
import piece_lib
B=find_base(); KEY=0x7e77f1f152779f09
style,rel,table=piece_lib.find(B,KEY,0x45C56B41)
out=[]
if style: out.append((style,8))
for r in rel: out.append((r,8))
# check table slot
hd=rd(table,0x20); arr=struct.unpack_from('<Q',hd,0x18)[0]; ng=struct.unpack_from('<I',hd,0x10)[0]
g=((KEY&0xffffffff)>>7)&(ng-1)
for _ in range(ng):
    grp=rd(arr+g*0x210,0x210); hit=False
    for j in range(16):
        if grp[j]<0x80 and struct.unpack_from('<Q',grp,16+j*0x20)[0]==KEY: out.append((arr+g*0x210+16+j*0x20,0x20)); hit=True
    if hit or 0x80 in grp[:16]: break
    g=(g+1)&(ng-1)
# read-only key array copies
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
a=0x10000; m=MBI()
while a<0x10000000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr==0x2 and m.s<(1<<28):
        d=rd(m.b,m.s)
        if d:
            v=np.frombuffer(d[:len(d)&~7],dtype='<u8')
            for i in np.nonzero(v==KEY)[0]: out.append((m.b+8*int(i),8))
    a=(m.b or 0)+m.s
# only distinct pages, at most 8
seen=set(); final=[]
for at,n in out:
    if (at&~0xfff) in seen: continue
    seen.add(at&~0xfff); final.append((at,n))
final=final[:8]
G=glob.glob('<game folder>')[0]
open(G+'/mods/viper_appearance_menu/trace.txt','w').write(''.join('%x %x\n'%x for x in final))
print([(hex(a),hex(n)) for a,n in final])
