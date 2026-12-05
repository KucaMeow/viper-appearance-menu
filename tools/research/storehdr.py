import sys, os, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mem import *
B = find_base(); D = B + 0xa92e700
d = rd(D, 0xc0)
for o in range(0, 0xc0, 8):
    print(hex(o), d[o:o+8].hex(' ', 4))
objs = struct.unpack_from('<Q', d, 0x38)[0]
pool, pn, bk = struct.unpack_from('<QQQ', d, 0x80); nb = struct.unpack_from('<I', d, 0x98)[0]
OLD = 0x7e77f1f152779f09
b = OLD % nb; e = u32(bk + 4 * b)
while e != 0xffffffff:
    key, slot, nx = struct.unpack('<QII', rd(pool + 16 * e, 16))
    if key == OLD: print('mask slot', hex(slot)); break
    e = nx
print('objs[mask]', hex(u64(objs + 8 * slot)))
ext = struct.unpack_from('<Q', d, 0x70)[0]
print('ext', hex(ext)); print(rd(ext, 0x80).hex(' ', 8) if ext else '')
