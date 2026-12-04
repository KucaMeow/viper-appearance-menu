import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
B=find_base()
mods={'MetaData':0xabcc4b8,'KitMeta':0x98d49e0,'Dwd':0xa92e700,'Drawable':0xa92e7d0,'Fragment':0xa92e8a0,'Txd':0xab42e88,'MapTypes':0x7c21ac8}
addrs=[int(x,16) for x in sys.argv[1:]]
for nm,r in mods.items():
    d=rd(B+r,0xc0); q=lambda o: struct.unpack_from('<Q',d,o)[0]
    objs,cap=q(0x38),q(0x40)>>32; esz=q(0x40)&0xffffffff
    O=np.frombuffer(rd(objs,cap*esz),dtype='<u8')[::esz//8] if esz>=8 else None
    for slot in np.nonzero(O)[0]:
        ob=int(O[slot]); pm=rd(ob+8,8)
        if not pm: continue
        pm=struct.unpack('<Q',pm)[0]; hd=rd(pm,0x10)
        if not hd or hd[:8]!=b'\0'*8: continue
        nv,np_=hd[8],hd[9]
        if nv+np_>64: continue
        ents=rd(pm+0x10,8*(nv+np_))
        if not ents: continue
        for i in range(nv+np_):
            e=struct.unpack_from('<Q',ents,8*i)[0]
            if e>>63: continue
            a=e&((1<<40)-1); s=(e>>40)>>4
            for x in addrs:
                if a<=x<a+max(s,0x1000)*1: print(nm,'slot',hex(int(slot)),'obj',hex(ob),'chunk',i,hex(a),hex(s),'has',hex(x))
