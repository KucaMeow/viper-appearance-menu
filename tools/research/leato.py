import sys,pefile
import numpy as np
exe=sys.argv[1]; targets=[int(x,16) for x in sys.argv[2:]]
pe=pefile.PE(exe,fast_load=True); data=open(exe,'rb').read()
text=[s for s in pe.sections if s.Name.startswith(b'.text')][0]
va=text.VirtualAddress; po=text.PointerToRawData; ps=text.SizeOfRawData
t=np.frombuffer(data[po:po+ps],dtype=np.uint8)
# any rip-relative modrm (mod=00 rm=101) after opcode bytes: check disp32 at positions where (target - (pos+4+tail)) ... brute: for every pos, disp = int32 at pos; ip_end in {pos+4, pos+5}
d=(t[:-4].astype(np.int64)|(t[1:-3].astype(np.int64)<<8)|(t[2:-2].astype(np.int64)<<16)|(t[3:-1].astype(np.int64)<<24))
d=np.where(d>=1<<31,d-(1<<32),d)
pos=np.arange(len(d))+va
for tg in targets:
    for tail in (4,5,8):
        for i in np.nonzero(pos+tail+d==tg)[0]:
            # require preceding modrm byte with mod=00 rm=101
            if (t[i-1]&0xc7)==0x05: print(hex(tg),'ref at %x (disp at %x, tail %d)'%(va+int(i)-2,va+int(i),tail))
