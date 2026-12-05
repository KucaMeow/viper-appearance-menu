"""Writes trace.txt (argument: <game folder>): the entries of the mask's texture names in the game's texture name table."""
import sys, os, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
want = [0x6899A8228D14F535, 0xDF3615ADFB1F4787]
hits = []
a = 0x10000; m = MBI(); CH = 1 << 26
while a < 0x10000000000 and k.VirtualQueryEx(W.HANDLE(h), C.c_void_p(a), C.byref(m), C.sizeof(m)):
    if m.st == 0x1000 and m.pr & 0xee and not m.pr & 0x700:
        for c in range(0, m.s, CH):
            d = rd(m.b + c, min(CH, m.s - c))
            if not d: continue
            v = np.frombuffer(d[:len(d) // 8 * 8], dtype='<u8')
            for w in want:
                for i in np.nonzero(v == w)[0]:
                    i = int(i)
                    # The sorted table: both neighbours share the top byte.
                    if 0 < i < len(v) - 1 and (int(v[i - 1]) >> 56) == (w >> 56) == (int(v[i + 1]) >> 56):
                        hits.append(m.b + c + 8 * i)
    a = (m.b or 0) + m.s
print([hex(x) for x in hits])
open(os.path.join(sys.argv[1], 'mods', 'viper_appearance_menu', 'trace.txt'), 'w').write(''.join('%x 8\n' % x for x in hits[:8]))
