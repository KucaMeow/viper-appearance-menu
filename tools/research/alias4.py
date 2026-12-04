import sys, os, struct, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from mem import *

hw = k.OpenProcess(0x0438, False, P)


def wr(at, b):
    old = W.DWORD(); n = C.c_size_t(); o2 = W.DWORD()
    k.VirtualProtectEx(W.HANDLE(hw), C.c_void_p(at), len(b), 0x04, C.byref(old))
    ok = k.WriteProcessMemory(W.HANDLE(hw), C.c_void_p(at), b, len(b), C.byref(n))
    k.VirtualProtectEx(W.HANDLE(hw), C.c_void_p(at), len(b), old.value, C.byref(o2))
    return ok


B = find_base(); S = B + 0xa92e700; F = 'alias_save.json'
d = rd(S, 0xc0)
q = lambda o: struct.unpack_from('<Q', d, o)[0]
u = lambda o: struct.unpack_from('<I', d, o)[0]
pool, pn, bk, nb = q(0x80), q(0x88), q(0x90), u(0x98)
STYLE = None; OLD = 0x7e77f1f152779f09; K = 0x7e77f1f152779f0a; SLOT = 0xa187; E = pn - 1
u64 = lambda a: struct.unpack('<Q', rd(a, 8))[0]
if sys.argv[1] == 'do':
    import piece_lib
    STYLE, REL, T = piece_lib.find(B, OLD, 0x45C56B41)
    print('style', hex(STYLE), 'relations', [hex(x) for x in REL], 'table', hex(T))

if sys.argv[1] == 'do':
    Pm = np.frombuffer(rd(pool, pn * 16), dtype='<u8').reshape(-1, 2)
    assert not (Pm[:, 0] == K).any(), 'key exists'
    assert u64(STYLE) == OLD
    assert all(u64(r) == OLD for r in REL)
    e = rd(pool + 16 * E, 16); assert u64(pool + 16 * E) == 0, e.hex()
    b = K % nb; head = struct.unpack('<I', rd(bk + 4 * b, 4))[0]
    th = rd(T, 0x40); arr = struct.unpack_from('<Q', th, 0x18)[0]; ng = struct.unpack_from('<I', th, 0x10)[0]
    # the base's slot in the check table
    g = ((OLD & 0xffffffff) >> 7) & (ng - 1); val = None
    for _ in range(ng):
        grp = rd(arr + g * 0x210, 0x210)
        for j in range(16):
            if grp[j] < 0x80 and struct.unpack_from('<Q', grp, 16 + j * 0x20)[0] == OLD:
                val = grp[16 + j * 0x20:16 + j * 0x20 + 0x20]
        if val or 0x80 in grp[:16]:
            break
        g = (g + 1) & (ng - 1)
    assert val, 'base not in the check table'
    # an empty place for the new key
    g = ((K & 0xffffffff) >> 7) & (ng - 1)
    for _ in range(ng):
        ctrl = rd(arr + g * 0x210, 16)
        if 0x80 in ctrl:
            j = ctrl.index(0x80); break
        g = (g + 1) & (ng - 1)
    slot = arr + g * 0x210 + 16 + j * 0x20; cat = arr + g * 0x210 + j
    save = {}
    for name, a, n in (('r1', REL[0], 8), ('r2', REL[1], 8), ('entry', pool + 16 * E, 16), ('bucket', bk + 4 * b, 4),
                       ('style', STYLE, 8), ('ctrl', cat, 1), ('tslot', slot, 0x20), ('tcount', T + 0x14, 4)):
        save[name] = [a, rd(a, n).hex()]
    json.dump(save, open(F, 'w'))
    count = struct.unpack('<I', rd(T + 0x14, 4))[0]
    print('table', wr(slot, struct.pack('<Q', K) + val[8:]), wr(cat, bytes([K & 0x7f])), wr(T + 0x14, struct.pack('<I', count + 1)), 'group', g, 'place', j)
    print('store', wr(pool + 16 * E, struct.pack('<QII', K, SLOT, head)), wr(bk + 4 * b, struct.pack('<I', E)))
    print('style', wr(STYLE, struct.pack('<Q', K)), 'records', wr(REL[0], struct.pack('<Q', K)), wr(REL[1], struct.pack('<Q', K)))
else:
    for name, (a, v) in json.load(open(F)).items():
        print(name, wr(a, bytes.fromhex(v)))
