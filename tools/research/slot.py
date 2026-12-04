import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
B=find_base(); S=B+int(sys.argv[1],16)
d=rd(S,0xc0); q=lambda o: struct.unpack_from('<Q',d,o)[0]
objs=q(0x38); n=q(0x40)>>32; esz=q(0x40)&0xffffffff; pool=q(0x80); pn=q(0x88)
P=np.frombuffer(rd(pool,pn*16),dtype='<u8').reshape(-1,2)
for g in sys.argv[2:]:
    g=int(g,16); i=np.nonzero(P[:,0]==g)[0]
    if not len(i): print(hex(g),'not in map'); continue
    slot=int(P[i[0],1])&0xffffffff
    o=rd(objs+esz*slot,esz).hex()
    f=rd(q(0x60)+slot*8,8)
    print(hex(g),'slot',hex(slot),'entry',o,'+0x60 arr',f.hex() if f else None)
    ob=struct.unpack('<Q',bytes.fromhex(o)[:8])[0]
    if ob: print('   obj',hex(ob),(rd(ob,0x40) or b'').hex())
