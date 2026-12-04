import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
H=0x410000
def dump(a,n):
    d=rd(a,n); print('==',hex(a))
    for i in range(0,n,4):
        w=struct.unpack_from('<I',d,i)[0]; tag=''
        if 1000<w<0x5c8000:
            r=rd(H+32*w,12)
            if r and r[:4]==b'vVIE':
                w1,w2=struct.unpack_from('<II',r,4); k_=w2>>30
                tag=' slot kind%d'%k_ + (' addr %x shape %d'%(((w2&0xff)<<32)|w1,(w2>>8)&0x3fffff) if k_==2 else ' %08x %08x'%(w1,w2))
        if tag or i%32==0: print('  +%03x %08x%s'%(i,w,tag))
for a in sys.argv[1:]: dump(int(a,16)&~0xff,0x300)
