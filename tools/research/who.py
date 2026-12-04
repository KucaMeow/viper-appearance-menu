import sys,os,json; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
A=json.load(open("<SixNG folder>/work/index/asset_drawables_v2.json",encoding='utf-8'))['by_guid']
B=find_base(); t=u64(B+0xAB566C0); recs=u64(t+0x10); n=u32(t+0x18)&0xfffffff; gr=u64(t+0x20)
G=rd(gr,n*0xD0); P={}
for g in range(n):
    for i in range(16):
        if G[g*0xD0+i]<0x80:
            hh,ix=struct.unpack_from('<II',G,g*0xD0+16+12*i); P[hh]=recs+ix*0x58
for x in sys.argv[1:]:
    q=int(x,16)
    for _ in range(6):
        if q not in P: break
        r=P[q]; c=u32(r+0xc); p=u64(r+0x10)
        gs=set(u64(p+j*0xB8+8) for j in range(min(c,8)))
        print(x,'%08X'%q,['%016x'%g+' '+str(A.get('%016x'%g)) for g in gs if g]); q=u32(r+4)
