import sys,os,json; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
B=find_base(); print(hex(B) if B else None)
t=u64(B+0xAB566C0); recs=u64(t+0x10); n=u32(t+0x18)&0xfffffff; gr=u64(t+0x20)
G=rd(gr,n*0xD0); P={}
for g in range(n):
    for i in range(16):
        if G[g*0xD0+i]<0x80:
            hh,ix=struct.unpack_from('<II',G,g*0xD0+16+12*i); P[hh]=recs+ix*0x58
L={0xb4d9d470,0xe0622b84}
cand=[int(x,16) for x in sys.argv[1:]]
for hh in cand:
    q=hh
    for _ in range(5):
        if q not in P: print('%08X not loaded'%q); break
        r=P[q]; d=rd(r,0x58); print('%08X'%q,d.hex(' ',8)); c=u32(r+12); p=u64(r+16)
        for j in range(min(c,2)):
            v=rd(p+j*0xB8,0xB8); print('  style',v.hex(' ',8))
            for off in range(0x30,0xb8,8):
                x=struct.unpack_from('<Q',v,off)[0]
                if 0x10000<x<1<<47 and x&3==0:
                    k2=rd(x,96); print('    +%02x ->'%off,k2.hex(' ',4) if k2 else None)
                    if k2:
                        for o2 in range(0,96,8):
                            y=struct.unpack_from('<Q',k2,o2)[0]
                            if 0xd00000000<y<0xe80000000: 
                                k3=rd(y,48); print('       [+%02x] ->'%o2,k3.hex(' ',4) if k3 else None)
        q=u32(r+4)
        if not q: break
