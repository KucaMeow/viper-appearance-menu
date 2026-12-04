import sys, os, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mem import *
B = find_base(); print('base', hex(B))
ped = u64(B + 0xAB56E38); D = u64(ped + 0x28)
rows = []
for off in (0x300, 0x5c0):
    A = u64(D + off)
    for k_ in range(30):
        r = rd(A + 0x68 + 0x80 * k_, 0x80); q = struct.unpack('<16Q', r)
        if q[0] != 0xffffffffffffffff: break
        rows.append((off, k_, q))
    break

def show(a, n=0x100, tag=''):
    d = rd(a, n)
    if not d: print(tag, hex(a), 'unreadable'); return []
    print(tag, hex(a)); ptrs = []
    for i in range(0, n, 8):
        v = struct.unpack_from('<Q', d, i)[0]
        w = struct.unpack_from('<4H', d, i)
        x = ' rva %x' % (v - B) if B < v < B + 0x10000000 else ''
        mark = ' <1024' if 0x400 in w or 0x200 in w or 0x800 in w else ''
        print('   +%02x %016x%s%s' % (i, v, x, mark))
        if 0x100000000 <= v < 0x7fffffffffff and not x and v % 8 == 0: ptrs.append(v)
    return ptrs

# a streamed picture of a row (head) and our own picture object
for off, k_, q in rows[:1] + [r for r in rows if not r[2][3] >> 63][:1]:
    h = q[3]; a = h & 0x7fffffffffffffff
    print('== row', hex(off), k_, 'color', hex(h))
    p = show(a, 0x100, 'L0')
    for x in p[:6]:
        show(x, 0x80, '  L1')
