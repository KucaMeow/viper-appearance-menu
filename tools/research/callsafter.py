import sys,pefile,capstone,collections
exe=sys.argv[1]; refs=[int(x,16) for x in open(sys.argv[2]).read().split()]
pe=pefile.PE(exe,fast_load=True); data=open(exe,'rb').read()
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_64)
c=collections.Counter(); ex={}
for r in refs:
    off=pe.get_offset_from_rva(r)
    for ins in md.disasm(data[off:off+64],r):
        if ins.mnemonic=='call':
            c[ins.op_str]+=1; ex.setdefault(ins.op_str,hex(r)); break
for t,n in c.most_common(25): print(t,n,ex[t])
