"""Copy test: a new slot S whose own entry keeps the mask's original id (so the game finds its
file), a new id K pointing at S, the registry entry for K, and the mask style switched to K."""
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


F = 'alias7_save.json'
OLD = 0x7e77f1f152779f09; K = 0x7e77f1f152779f0a
u64 = lambda a: struct.unpack('<Q', rd(a, 8))[0]
u32 = lambda a: struct.unpack('<I', rd(a, 4))[0]

if sys.argv[1] == 'do':
    import piece_lib
    B = find_base()
    rec = piece_lib.record(B, 0x45C56B41); style = piece_lib.g(rec + 0x10, '<Q') + 8
    assert u64(style) == OLD
    D = B + 0xa92e700; d = rd(D, 0xc0)
    objs = struct.unpack_from('<Q', d, 0x38)[0]; bits = struct.unpack_from('<Q', d, 0x60)[0]
    pool, pn, bk = struct.unpack_from('<QQQ', d, 0x80); nb = struct.unpack_from('<I', d, 0x98)[0]
    S = pn - 1; A = pn - 2
    assert u64(pool + 16 * S) == 0 and u64(pool + 16 * A) == 0
    print('objs[S] was', hex(u64(objs + 8 * S)))
    bitat = bits + S // 8; bit = 1 << (S % 8)
    assert rd(bitat, 1)[0] & bit == 0
    # registry
    R = u64(B + 0x9DC62C8); n = u32(R); arr = u64(R + 8)

    def place(key, empty):
        g = ((key & 0xffffffff) >> 7) & (n - 1)
        for _ in range(n):
            grp = rd(arr + g * 0x290, 0x290)
            for j in range(16):
                if not empty and grp[j] < 0x80 and struct.unpack_from('<Q', grp, 16 + j * 0x28)[0] == key:
                    return g, j, grp[16 + j * 0x28:16 + j * 0x28 + 0x28]
            if 0x80 in grp[:16]:
                return (g, grp[:16].index(0x80), None) if empty else None
            g = (g + 1) & (n - 1)
    base = place(OLD, False); assert base
    assert place(K, False) is None
    g, j, _ = place(K, True)
    rslot = arr + g * 0x290 + 16 + j * 0x28; rctrl = arr + g * 0x290 + j
    b = K % nb; head = u32(bk + 4 * b)
    save = {}
    for name, a, ln in (('style', style, 8), ('S', pool + 16 * S, 16), ('A', pool + 16 * A, 16), ('bucket', bk + 4 * b, 4),
                        ('bit', bitat, 1), ('rslot', rslot, 0x28), ('rctrl', rctrl, 1), ('rcount', R + 4, 4)):
        save[name] = [a, rd(a, ln).hex()]
    save['objs'] = [objs + 8 * S, rd(objs + 8 * S, 8).hex()]
    G = 0x36E5 + S; GM = 0x36E5 + 0xa187
    T = u64(B + 0xABCC598); BM = u64(B + 0xABCC5B0)
    assert u32(T + 4 * G) == 0xffffffff
    save['file'] = [T + 4 * G, rd(T + 4 * G, 4).hex()]
    save['fbit'] = [BM + 4 * (G >> 5), rd(BM + 4 * (G >> 5), 4).hex()]
    save['prev'] = [objs + 8 * (S - 1), rd(objs + 8 * (S - 1), 8).hex()]
    json.dump(save, open(F, 'w'))
    # slot S: its own entry names the original model, not chained into any bucket
    print('S entry', wr(pool + 16 * S, struct.pack('<QII', OLD, S, 0xffffffff)))
    print('S in use', wr(bitat, bytes([rd(bitat, 1)[0] | bit])), wr(objs + 8 * S, struct.pack('<Q', 0)))
    # K -> S through a second entry chained into K's bucket
    print('alias', wr(pool + 16 * A, struct.pack('<QII', K, S, head)), wr(bk + 4 * b, struct.pack('<I', A)))
    # registry entry for K, a copy of the mask's
    value = struct.pack('<QQ', K, K) + base[2][16:]
    print('registry', wr(rslot, value), wr(rctrl, bytes([K & 0x7f])), wr(R + 4, struct.pack('<I', u32(R + 4) + 1)))
    print('file', hex(u32(T + 4 * GM)), wr(T + 4 * G, rd(T + 4 * GM, 4)), wr(BM + 4 * (G >> 5), struct.pack('<I', u32(BM + 4 * (G >> 5)) | 1 << (G & 31))))
    if u64(objs + 8 * (S - 1)) == S:
        print('free list end', wr(objs + 8 * (S - 1), struct.pack('<Q', 0xfffffffe)))
    print('style', wr(style, struct.pack('<Q', K)))
    print('slot S =', hex(S), 'objs entry', hex(objs + 8 * S), 'mask slot objs', hex(u64(objs + 8 * 0xa187)))
elif sys.argv[1] == 'look':
    B = find_base(); D = B + 0xa92e700; d = rd(D, 0xc0)
    objs = struct.unpack_from('<Q', d, 0x38)[0]; pn = struct.unpack_from('<Q', d, 0x88)[0]
    print('S obj', hex(u64(objs + 8 * (pn - 1))), 'mask obj', hex(u64(objs + 8 * 0xa187)))
    T = u64(B + 0xABCC598); print('file S', hex(u32(T + 4 * (0x36E5 + pn - 1))))
else:
    s = json.load(open(F))
    for name in ('style', 'rslot', 'rctrl', 'rcount', 'bucket', 'A', 'bit', 'S', 'objs', 'file', 'fbit', 'prev'):
        a, v = s[name]
        print(name, wr(a, bytes.fromhex(v)))
