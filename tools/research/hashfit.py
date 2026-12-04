import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
o=0x54f880000; hd=rd(o,0x40); arr=struct.unpack_from('<Q',hd,0x18)[0]; ng=struct.unpack_from('<I',hd,0x10)[0]
d=rd(arr,ng*0x210); samples=[]
for g in range(ng):
    ctrl=d[g*0x210:g*0x210+16]
    for j in range(16):
        c=ctrl[j]
        if c<0x80:
            key=struct.unpack_from('<Q',d,g*0x210+16+j*0x20)[0]
            samples.append((key,g,c))
print('groups',ng,'entries',len(samples)); print([(hex(k_),g,hex(c)) for k_,g,c in samples[:5]])
M=(1<<64)-1
def fmix64(k):
    k^=k>>33; k=(k*0xff51afd7ed558ccd)&M; k^=k>>33; k=(k*0xc4ceb9fe1a85ec53)&M; k^=k>>33; return k
def h_id(k): return k
def h_xor(k): return (k^(k>>32))&0xffffffff
def h_lo(k): return k&0xffffffff
def h_hi(k): return k>>32
def h_mul(k): return (k*0x9E3779B97F4A7C15)&M
def h_mulhi(k): return ((k*0x9E3779B97F4A7C15)>>64)
def h_fmix(k): return fmix64(k)
def h_fmix32(k):
    h=k&0xffffffff; h^=h>>16; h=(h*0x85ebca6b)&0xffffffff; h^=h>>13; h=(h*0xc2b2ae35)&0xffffffff; h^=h>>16; return h
def h_xorfmix32(k):
    return h_fmix32((k^(k>>32))&0xffffffff)
for name,f in list(globals().items()):
    if not name.startswith('h_'): continue
    for shift in (0,32,57):
        ok=0
        for key,g,c in samples:
            h=f(key)>>shift
            if (h&0x7f)==c: ok+=1
        print('%-12s shift %2d ctrl match %d/%d'%(name,shift,ok,len(samples)))
ok=0; disp=[]
for key,g,c in samples:
    g0=((key&0xffffffff)>>7)&(ng-1)
    dd=(g-g0)&(ng-1); disp.append(dd); ok+= dd==0
import collections
print('group exact',ok,'displacements',collections.Counter(disp).most_common(5))
