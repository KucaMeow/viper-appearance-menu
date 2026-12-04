import sys,pefile
import numpy as np
exe=sys.argv[1]; tg=int(sys.argv[2],16)
pe=pefile.PE(exe,fast_load=True); data=open(exe,'rb').read()
text=[s for s in pe.sections if s.Name.startswith(b'.text')][0]
va=text.VirtualAddress; po=text.PointerToRawData; ps=text.SizeOfRawData
t=np.frombuffer(data[po:po+ps],dtype=np.uint8)
for op in (0xe8,0xe9):
    idx=np.nonzero(t[:-5]==op)[0]
    rel=(t[idx+1].astype(np.int64)|(t[idx+2].astype(np.int64)<<8)|(t[idx+3].astype(np.int64)<<16)|(t[idx+4].astype(np.int64)<<24))
    rel=np.where(rel>=1<<31,rel-(1<<32),rel)
    for i in idx[(va+idx+5+rel)==tg]: print('call' if op==0xe8 else 'jmp','%x'%(va+int(i)))
