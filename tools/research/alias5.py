import sys, os, struct, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mem import *

hw = k.OpenProcess(0x0438, False, P)


def wr(at, b):
    old = W.DWORD(); n = C.c_size_t(); o2 = W.DWORD()
    k.VirtualProtectEx(W.HANDLE(hw), C.c_void_p(at), len(b), 0x04, C.byref(old))
    ok = k.WriteProcessMemory(W.HANDLE(hw), C.c_void_p(at), b, len(b), C.byref(n))
    k.VirtualProtectEx(W.HANDLE(hw), C.c_void_p(at), len(b), old.value, C.byref(o2))
    return ok


F = 'alias5_save.json'
OLD = 0x7e77f1f152779f09; K = 0x7e77f1f152779f0a
u64 = lambda a: struct.unpack('<Q', rd(a, 8))[0]

if sys.argv[1] == 'do':
    import piece_lib
    B = find_base()
    rec = piece_lib.record(B, 0x45C56B41); lst = piece_lib.g(rec + 0x10, '<Q')
    style = lst + 8
    assert u64(style) == OLD, hex(u64(style))
    S = u64(B + 0x9DC62C8)
    n = struct.unpack('<I', rd(S, 4))[0]; arr = u64(S + 8)

    def place(key, want_empty):
        g = ((key & 0xffffffff) >> 7) & (n - 1)
        for _ in range(n):
            grp = rd(arr + g * 0x290, 0x290)
            for j in range(16):
                if not want_empty and grp[j] < 0x80 and struct.unpack_from('<Q', grp, 16 + j * 0x28)[0] == key:
                    return g, j, grp[16 + j * 0x28:16 + j * 0x28 + 0x28]
            if want_empty and 0x80 in grp[:16]:
                return g, grp[:16].index(0x80), None
            if not want_empty and 0x80 in grp[:16]:
                return None
            g = (g + 1) & (n - 1)
    base = place(OLD, False); assert base, 'mask not in the registry'
    assert place(K, False) is None, 'new key already there'
    g, j, _ = place(K, True)
    slot = arr + g * 0x290 + 16 + j * 0x28; ctrl = arr + g * 0x290 + j
    value = struct.pack('<QQ', K, K) + base[2][16:]
    save = {}
    for name, a, ln in (('style', style, 8), ('slot', slot, 0x28), ('ctrl', ctrl, 1), ('count', S + 4, 4)):
        save[name] = [a, rd(a, ln).hex()]
    json.dump(save, open(F, 'w'))
    count = struct.unpack('<I', rd(S + 4, 4))[0]
    print('registry', wr(slot, value), wr(ctrl, bytes([K & 0x7f])), wr(S + 4, struct.pack('<I', count + 1)), 'group', g, 'place', j)
    print('value', value.hex(' ', 8))
    print('style', wr(style, struct.pack('<Q', K)))
    # the store of worn models: the new key names the mask's slot
    D = B + 0xa92e700; d = rd(D, 0xc0)
    pool, pn, bk = struct.unpack_from('<QQQ', d, 0x80); nb = struct.unpack_from('<I', d, 0x98)[0]
    E = pn - 1; SLOT = None
    import numpy as np
    Pm = np.frombuffer(rd(pool, pn * 16), dtype='<u8').reshape(-1, 2)
    i = np.nonzero(Pm[:, 0] == OLD)[0]; SLOT = int(Pm[int(i[0]), 1]) & 0x3fffff
    assert u64(pool + 16 * E) == 0
    b = K % nb; head = struct.unpack('<I', rd(bk + 4 * b, 4))[0]
    save['entry'] = [pool + 16 * E, rd(pool + 16 * E, 16).hex()]; save['bucket'] = [bk + 4 * b, rd(bk + 4 * b, 4).hex()]
    json.dump(save, open(F, 'w'))
    print('store', wr(pool + 16 * E, struct.pack('<QII', K, SLOT, head)), wr(bk + 4 * b, struct.pack('<I', E)), 'slot', hex(SLOT))
else:
    for name, (a, v) in json.load(open(F)).items():
        print(name, wr(a, bytes.fromhex(v)))
