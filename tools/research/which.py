import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from PIL import Image
from mem import *
H=0x410000
def q(rgb): return (rgb[...,0]>>5)*64+(rgb[...,1]>>5)*8+(rgb[...,2]>>5)
im=np.asarray(Image.open('maskx/textures/ttpf/6899a8228d14f535.png').convert('RGB')).astype(np.int32)
ref=np.bincount(q(im.reshape(256,4,256,4,3).mean((1,3)).astype(np.int32)).ravel(),minlength=512).astype(float); ref/=ref.sum()
def rgb(c): return np.stack([(c>>11&31)*255//31,(c>>5&63)*255//63,(c&31)*255//31],1)
for s in [int(x,16) for x in sys.argv[1:]]:
    r=rd(H+32*s,32); w1,w2=struct.unpack_from('<II',r,4); ad=((w2&0xff)<<32)|w1
    b=rd(ad,16384); 
    if not b: print(hex(s),'unreadable',hex(ad)); continue
    v=np.frombuffer(b,dtype='<u2').reshape(-1,4); c=(rgb(v[:,0].astype(np.int32))+rgb(v[:,1].astype(np.int32)))//2
    hs=np.bincount(q(c),minlength=512).astype(float); hs/=hs.sum()
    print(hex(s),hex(ad),(w2>>8)&0x3fffff,'score %.3f'%np.minimum(hs,ref).sum(), 'zero' if not any(b) else '', b[:16].hex())
