import sys,pefile,capstone
exe=sys.argv[1]; pe=pefile.PE(exe,fast_load=True); data=open(exe,'rb').read()
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_64)
for a in sys.argv[2:]:
    r,before,after=[int(x,16) for x in a.split(':')]
    off=pe.get_offset_from_rva(r-before)
    print('=== %x'%r)
    for ins in md.disasm(data[off:off+before+after],r-before):
        print('  %x  %-8s %s'%(ins.address,ins.mnemonic,ins.op_str))
