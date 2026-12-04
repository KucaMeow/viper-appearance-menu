import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
B=find_base(); NAME=b'_full.#dr\0'
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
def joaat(s):
    h=0
    for c in s.lower().encode(): h=(h+c)&0xffffffff; h=(h+(h<<10))&0xffffffff; h^=h>>6
    h=(h+(h<<3))&0xffffffff; h^=h>>11; return (h+(h<<15))&0xffffffff
W2={joaat(x):x for x in ('bumpiness','fresnel','tintoverride','specularfresnel','dirtuvscale','lyr0detailsettings','maxwetness')}
a=0x100000000; m=MBI(); done=0
while a<0x700000000 and done<6 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0x66 and not m.pr&0x100:
        d=rd(m.b,m.s) or b''; i=d.find(NAME)
        while i>=0 and done<6:
            A=m.b+i; base=None
            for p in range(A&~0xfff,(A&~0xfff)-0x40000,-0x1000):
                q=u64(p+8)
                if q and p<q<p+0x40000:
                    w=u64(q+16)
                    if w and w&0xffffffffffff==p and A<p+((w>>48)<<4): base,ln=p,(w>>48)<<4; break
            if base:
                s=rd(base,ln); Q=[x[0] for x in struct.iter_unpack('<Q',s[:ln&~7])]; j0=d.rfind(b'\0',0,i)+1; print(d[j0:i+5],hex(base)); done+=1
                for n_,x in enumerate(Q):
                    hh,word=x&0xffffffff,x>>32
                    if hh in W2 and word&0xff==3:
                        # find the infos start: walk back until a header whose pointer exists
                        for back in range(1,90):
                            inf=base+8*(n_-back); 
                            hit=[y for y,v in enumerate(Q) if v in (inf,0x50000000+inf-base)]
                            hit=[y for y in hit if (u64(base+8*y-0x20) or 0)>0x10000 and s[8*(n_-back)+1]<30 and s[8*(n_-back)+4]>=back-1]
                            if hit:
                                sh=base+8*hit[0]-0x20; blk=u64(sh+8); cb=u64(blk); off=(word>>8)&0x3fff; nf=word>>22
                                print('  ',W2[hh],'shader',hex(sh),'cb',hex(cb or 0),'off',off,'n',nf,struct.unpack('<%df'%nf,rd(cb+off,4*nf)) if cb and rd(cb+off,4) and nf<9 else None); break
            i=d.find(NAME,i+1)
    a=(m.b or 0)+m.s
