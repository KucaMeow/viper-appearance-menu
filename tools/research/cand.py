import sys,os,struct,collections; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from PIL import Image
from mem import *
H=0x410000; N=0xb900000
d=b''.join(rd(H+o,min(1<<26,N-o)) or b'\0'*min(1<<26,N-o) for o in range(0,N,1<<26))
a=np.frombuffer(d,dtype='<u4').reshape(-1,8)
pl=a[(a[:,0]==0x45495676)&((a[:,2]>>30)==2)]
addr=(pl[:,2].astype(np.uint64)&0xff)<<32|pl[:,1].astype(np.uint64)
shape=(pl[:,2]>>8)&0x3fffff
pairs=collections.Counter(zip(addr.tolist(),shape.tolist()))
print('placed records',len(pl),'distinct',len(pairs),flush=True)
def q(rgb): return (rgb[...,0]>>5)*64+(rgb[...,1]>>5)*8+(rgb[...,2]>>5)
im=np.asarray(Image.open(sys.argv[1]).convert('RGB')).astype(np.int32)
blk=im.reshape(256,4,256,4,3).mean((1,3)).astype(np.int32)
ref=np.bincount(q(blk).ravel(),minlength=512).astype(float); ref/=ref.sum()
def dec(b):
    v=np.frombuffer(b,dtype='<u2').reshape(-1,4)
    c0=v[:,0].astype(np.int32); c1=v[:,1].astype(np.int32)
    def rgb(c): return np.stack([(c>>11&31)*255//31,(c>>5&63)*255//63,(c&31)*255//31],1)
    return (rgb(c0)+rgb(c1))//2
res=[]
for (ad,sh),n in pairs.items():
    b=rd(ad,16384)
    if not b or len(b)<16384: continue
    hst=np.bincount(q(dec(b)),minlength=512).astype(float); hst/=hst.sum()
    res.append((np.minimum(hst,ref).sum(),hex(ad),sh,n))
res.sort(reverse=True)
for r in res[:15]: print('%.3f'%r[0],*r[1:])
