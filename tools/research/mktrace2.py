import sys,os,struct,glob; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
B=find_base(); d=rd(B+0xa92e700,0xc0); q=lambda o: struct.unpack_from('<Q',d,o)[0]
objs,pool,pn=q(0x38),q(0x80),q(0x88)
P=np.frombuffer(rd(pool,pn*16),dtype='<u8').reshape(-1,2)
i=np.nonzero(P[:,0]==0x35908cf2bb6b7827)[0]; sl=int(P[int(i[0]),1])&0x3fffff
at=objs+8*sl; print('slot',hex(sl),'objs entry',hex(at),'now',hex(struct.unpack('<Q',rd(at,8))[0]))
G=glob.glob('<game folder>')[0]
open(G+'/mods/viper_appearance_menu/trace.txt','w').write('%x 8\n'%at)
