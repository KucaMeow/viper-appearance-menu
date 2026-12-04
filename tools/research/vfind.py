import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
H0=0x410000; N=0xb900000
d=b''.join(rd(H0+o,1<<24) or b'\0'*(1<<24) for o in range(0,N,1<<24))
open(os.path.dirname(os.path.abspath(__file__))+'/heap.bin','wb').write(d)
want=[int(x,16) for x in sys.argv[1:]]
for i in range(0,len(d),32):
    if d[i:i+4]!=b'vVIE': continue
    w1,w2=struct.unpack_from('<II',d,i+4)
    addr=w1|(w2&0xffff)<<32
    if addr in want or (addr&~0xff) in want: print(hex(H0+i),'slot',hex(i//32),d[i:i+32].hex())
