import sys,os,struct,time; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
E=int(sys.argv[1],16); idxs=[int(x,16) for x in sys.argv[2:]]
found={}
t0=time.time()
while time.time()-t0<90 and len(found)<len(idxs):
    for idx in idxs:
        if idx in found: continue
        b=idx%503
        for s in (0,1):
            c=rd(E+b*0xa0+s*16+0x20,16)
            if not c: continue
            cap,n=struct.unpack_from('<II',c,0); arr=struct.unpack_from('<Q',c,8)[0]
            if not 0<n<=cap<10000: continue
            r=rd(arr,n*0x1c)
            if not r: continue
            v=np.frombuffer(r,dtype='<u4').reshape(n,7)
            i=np.nonzero((v[:,0]&0x0fffffff)==idx)[0]
            if len(i): found[idx]=r[int(i[0])*0x1c:int(i[0])*0x1c+0x1c]; print(hex(idx),found[idx].hex(' ',4),flush=True)
    time.sleep(0.005)
print('done',len(found))
