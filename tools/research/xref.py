import sys,re,mmap,pefile,struct
import numpy as np
exe=sys.argv[1]; names=[n.encode() for n in sys.argv[2:]]
pe=pefile.PE(exe,fast_load=True)
data=open(exe,'rb').read()
secs=[(s.Name.rstrip(b'\0').decode(),s.VirtualAddress,s.Misc_VirtualSize,s.PointerToRawData,s.SizeOfRawData) for s in pe.sections]
def off2rva(o):
    for n,va,vs,po,ps in secs:
        if po<=o<po+ps: return va+o-po
def rva2off(r):
    for n,va,vs,po,ps in secs:
        if va<=r<va+ps: return po+r-va
tgt={}
for n in names:
    i=data.find(b'\0'+n+b'\0')
    if i>=0: tgt[off2rva(i+1)]=n.decode()
print({k:hex(v) for v,k in tgt.items()})
text=[s for s in secs if s[0]=='.text'][0]
_,va,vs,po,ps=text
t=np.frombuffer(data[po:po+ps],dtype=np.uint8)
# lea r64,[rip+disp32]: 48/4c 8d modrm(00 xxx 101)
for pfx in (0x48,0x4c):
    idx=np.nonzero((t[:-7]==pfx)&(t[1:-6]==0x8d)&((t[2:-5]&0xc7)==0x05))[0]
    disp=t[idx+3].astype(np.int64)|(t[idx+4].astype(np.int64)<<8)|(t[idx+5].astype(np.int64)<<16)|(t[idx+6].astype(np.int64)<<24)
    disp=np.where(disp>=1<<31,disp-(1<<32),disp)
    target=va+idx+7+disp
    for r,n in tgt.items():
        for j in np.nonzero(target==r)[0]: print(n,'lea at rva %x'%(va+int(idx[j])))
