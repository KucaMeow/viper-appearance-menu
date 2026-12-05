"""Search memory for a table slot -> file number: the mask (0x4C604) and its two related models
(0x4C5B0 at index -0x20, 0x4C60F at +0x84) must sit at the same stride."""
import sys, os, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
M = 0xFFFFF  # compare 20 bits too, in case flags sit above
a = 0x10000; m = MBI(); n = 0
while a < 0x10000000000 and k.VirtualQueryEx(W.HANDLE(h), C.c_void_p(a), C.byref(m), C.sizeof(m)):
    if m.st == 0x1000 and m.pr & 0xee and not m.pr & 0x700 and m.s < (1 << 30):
        d = rd(m.b, m.s)
        if d:
            v = np.frombuffer(d[:len(d) & ~3], dtype='<u4')
            for mask, tag in ((0xFFFFFFFF, 'exact'), (M, 'low20')):
                for i in np.nonzero((v & mask) == 0x4C604)[0]:
                    i = int(i)
                    for s in range(1, 17):  # stride in u32 words
                        j1 = i - 0x20 * s; j2 = i + 0x84 * s
                        if j1 >= 0 and j2 < len(v) and (int(v[j1]) & mask) == 0x4C5B0 and (int(v[j2]) & mask) == 0x4C60F:
                            ad = m.b + 4 * i
                            print(tag, 'at', hex(ad), 'stride', 4 * s, 'region', hex(m.b), hex(m.s), 'word', hex(int(v[i])))
                            n += 1
    a = (m.b or 0) + m.s
print('done', n)
