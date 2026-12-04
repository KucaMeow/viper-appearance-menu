import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
B=find_base(); NAME=sys.argv[1].encode()
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
a=0x100000000; m=MBI(); H=[]
while a<0x700000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0x66 and not m.pr&0x100:
        d=rd(m.b,m.s) or b''; i=d.find(NAME)
        while i>=0: H.append(m.b+i); i=d.find(NAME,i+1)
    a=(m.b or 0)+m.s
P={0xc8e8c282:'COLOR',0x1e77bf4c:'BUMP',0xc6f46e79:'SHINE',0x739e3d0d:'SHINE2'}
for A in H:
    print(hex(A),rd(A-8,70)); base=None
    for p in range(A&~0xfff,(A&~0xfff)-0x40000,-0x1000):
        q=u64(p+8)
        if q and p<q<p+0x40000:
            w=u64(q+16)
            if w and w&0xffffffffffff==p and A<p+((w>>48)<<4): base,ln=p,(w>>48)<<4; break
    print('  base',base and hex(base))
    if not base: continue
    s=rd(base,ln); Q=[x[0] for x in struct.iter_unpack('<Q',s[:ln&~7])]
    for i,x in enumerate(Q):
        if (x&0xffffffff) in P and (x>>32)%4==0 and (x>>32)<=64:
            pl=(x>>32)//4; inf=base+8*i-8-8*pl
            for j,y in enumerate(Q):
                if y in (inf,0x50000000+inf-base):
                    sh=base+8*j-0x20; tb=u64(sh+16); v=u64(tb+8*pl); o=rd(v&0x7fffffffffffffff,0x50) if v else b''
                    print('  shader',hex(sh),'eff',hex(u64(sh)),P[x&0xffffffff],'place',pl,'at',hex(tb+8*pl),'val',hex(v),o[:8].hex() if o else '',struct.unpack_from('<HH',o,0x38) if o and not v>>63 else '')
