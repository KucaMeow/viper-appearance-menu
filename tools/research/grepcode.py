"""grepcode.py exe start end regex: linear disassembly of an RVA range, print matching lines with 6 lines before."""
import sys, re, pefile, capstone
exe = sys.argv[1]; s, e = int(sys.argv[2], 16), int(sys.argv[3], 16); rx = re.compile(sys.argv[4])
pe = pefile.PE(exe, fast_load=True); data = open(exe, 'rb').read()
md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_64); md.skipdata = True
off = pe.get_offset_from_rva(s)
hist = []
for ins in md.disasm(data[off:off + (e - s)], s):
    line = '  %x  %-8s %s' % (ins.address, ins.mnemonic, ins.op_str)
    if rx.search(line):
        print('\n'.join(hist[-6:])); print('>' + line[1:]); print('--')
    hist.append(line)
    if len(hist) > 50: hist = hist[-10:]
