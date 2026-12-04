import sys,re,pefile,capstone
exe=sys.argv[1]; pe=pefile.PE(exe,fast_load=True); data=open(exe,'rb').read()
text=[s for s in pe.sections if s.Name.startswith(b'.text')][0]
va=text.VirtualAddress; po=text.PointerToRawData; ps=text.SizeOfRawData
t=data[po:po+ps]
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_64)
pat=re.compile(rb'[\x40-\x4f]?\x89[\x40-\x7f]\x08')
add=re.compile(rb'[\x40-\x4f]?\x03[\x40-\x7f]\x10')
out=0
for m_ in pat.finditer(t):
    i=m_.start()
    win=t[i-24:i+24]
    if add.search(win):
        ins=list(md.disasm(t[i-24:i+30],va+i-24))
        s=' | '.join('%s %s'%(x.mnemonic,x.op_str) for x in ins if va+i-24<=x.address<=va+i+20)
        if '+ 0x10]' in s and '+ 8], ' in s and ('add' in s):
            print('%x'%(va+i),s[:300]); out+=1
            if out>60: break
