# Route-B read-only probe: confirm the runtime-only facts of the archive/device layer.
# READ ONLY (ReadProcessMemory). No writes, no function calls. Safe with the game up.
# Usage: py rb_probe.py        (mem.py picks the largest viper-darner / .victory.viper process)
# NOTE: the device-table global 0x98D4B30 holds a POINTER to the table (mov rcx,[rip+..] in the
#       archive ctor at RVA 0xFC2464), NOT the table itself -- dereference it first.
import sys, os, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mem

if not mem.P:
    print("Runner not running. Launch the game, load a character, then re-run."); sys.exit(1)
base = mem.find_base()
if not base:
    print("Game image base not found (build pattern mismatch). Stop."); sys.exit(1)
print("image base: 0x%x" % base)

def u16(rva):
    x = mem.rd(base + rva, 2); return struct.unpack('<H', x)[0] if x else None
def u32(rva):
    x = mem.rd(base + rva, 4); return struct.unpack('<I', x)[0] if x else None
def u64(rva):
    x = mem.rd(base + rva, 8); return struct.unpack('<Q', x)[0] if x else None
def u16a(a):
    x = mem.rd(a, 2); return struct.unpack('<H', x)[0] if x else None
def u32a(a):
    x = mem.rd(a, 4); return struct.unpack('<I', x)[0] if x else None
def u64a(a):
    x = mem.rd(a, 8); return struct.unpack('<Q', x)[0] if x else None

print("\n== 1. Context global 0x74539F6 (archive-open ctor rdx) ==")
raw = mem.rd(base + 0x74539F6, 0x20)
print("  first0x20: %s" % (raw.hex() if raw else None))
print("  (expect an ASCII path like 'appdata0.rpf' + image pointers => context populated)")

print("\n== 2. Device/archive registry: table = *(0x98D4B30) ==")
VT = base + 0x62FD890
table = u64(0x98D4B30)
print("  table ptr = 0x%x   archive vtable VA = 0x%x (RVA 0x62FD890)" % (table or 0, VT))
if table:
    cap = u16a(table); cnt = u16a(table + 2)
    la = u64a(table + 0x10); lb = u64a(table + 0x20)
    print("  cap[+0]=%s count[+2]=%s listA[+0x10]=0x%x listB[+0x20]=0x%x" % (cap, cnt, la or 0, lb or 0))
    shown = vtmatch = 0
    for i in range(1, 0x3e8):
        ent = u64a(la + i * 8)
        if ent and 0x1000 < ent < 0x7fffffffffff:
            vt = u64a(ent)
            if vt == VT: vtmatch += 1
            dev = u16a(ent + 0xc); sz = u32a(ent + 0x28)
            nm = (mem.rd(ent + 0x38, 0x28) or b'').split(bytes([0]))[0]
            if shown < 12:
                print("    A[%d] obj=0x%x vt=0x%x%s +0xc(dev)=%s +0x28=%s name=%r"
                      % (i, ent, vt or 0, " VT!" if vt == VT else "", dev,
                         ('0x%x' % sz) if sz is not None else None, nm))
            shown += 1
    print("  populated listA entries: %d   archive-vtable matches: %d" % (shown, vtmatch))

print("\n== 3. DWD_STORE 0xA92E700 header ==")
print("  objects=0x%x in_use=0x%x pool=0x%x buckets=0x%x bucket_count=%s"
      % (u64(0xA92E700 + 0x38) or 0, u64(0xA92E700 + 0x60) or 0, u64(0xA92E700 + 0x80) or 0,
         u64(0xA92E700 + 0x90) or 0, u32(0xA92E700 + 0x98)))

print("\n== 4. FILES 0xABCC598 / FILE_BITS 0xABCC5B0 ==")
print("  FILES=0x%x  FILE_BITS=0x%x" % (u64(0xABCC598) or 0, u64(0xABCC5B0) or 0))
print("\nDone (read-only).")
