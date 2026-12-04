import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
B=find_base()
mods=dict(Dwd=0xa92e700,Drawable=0xa92e7d0,Fragment=0xa92e8a0,Txd=0xab42e88,MetaData=0xabcc4b8,KitMeta=0x98d49e0,BvhDwd=0x76d5be8,BvhDrawable=0x84208c0,Clip=0xab3cdf8,Anim=0x8004810,MapTypes=0x7c21ac8,CoverMeta=0x924f850,FacialIdentity=0x875a080,ImageMask=0x76b9178)
keys=[int(x,16) for x in sys.argv[1:]]
for nm,r in mods.items():
    d=rd(B+r,0xc0); pool,pn=struct.unpack_from('<2Q',d,0x80)
    if not 0<pn<0x400000: continue
    P=np.frombuffer(rd(pool,pn*16),dtype='<u8').reshape(-1,2)
    for kk in keys:
        i=np.nonzero(P[:,0]==kk)[0]
        if len(i): print('%016x in %s slot %x'%(kk,nm,int(P[i[0],1])&0x3fffff))
