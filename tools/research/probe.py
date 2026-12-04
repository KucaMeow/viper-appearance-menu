import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
B=find_base(); print('base',hex(B))
def joaat(s):
    h=0
    for c in s.lower().encode(): h=(h+c)&0xffffffff; h=(h+(h<<10))&0xffffffff; h^=h>>6
    h=(h+(h<<3))&0xffffffff; h^=h>>11; return (h+(h<<15))&0xffffffff
name=sys.argv[1]; H=joaat(name)
for st in (0x7BDF040,0x7BDF118,0x875A080):
    s=B+st; e,b,n=u64(s+0x80),u64(s+0x90),u32(s+0x98); slots,size,cnt=u64(s+0x38),u32(s+0x40),u32(s+0x44)
    print(hex(st),'module',u32(s+8),'buckets',n,'slots',hex(slots or 0),'size',size,'count',cnt)
    if not n: continue
    i=u32(b+4*(H%n))
    while i is not None and i!=0xffffffff:
        h,sl,nx=struct.unpack('<3I',rd(e+12*i,12))
        if h==H:
            sl&=0x3fffff; p=rd(slots+size*sl,size); print('  found slot',sl,p.hex(' ',8)); d=struct.unpack_from('<Q',p)[0]
            if d>0x10000: print('  object',rd(d,256).hex(' ',8))
        i=nx
