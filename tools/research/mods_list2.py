import sys,pefile,struct
import numpy as np
exe=sys.argv[1]; ctor=int(sys.argv[2],16)
pe=pefile.PE(exe,fast_load=True); data=open(exe,'rb').read()
text=[s for s in pe.sections if s.Name.startswith(b'.text')][0]
va=text.VirtualAddress; po=text.PointerToRawData; ps=text.SizeOfRawData
t=np.frombuffer(data[po:po+ps],dtype=np.uint8)
idx=np.nonzero(t[:-5]==0xe8)[0]
rel=(t[idx+1].astype(np.int64)|(t[idx+2].astype(np.int64)<<8)|(t[idx+3].astype(np.int64)<<16)|(t[idx+4].astype(np.int64)<<24))
rel=np.where(rel>=1<<31,rel-(1<<32),rel)
calls=[va+int(i) for i in idx[(va+idx+5+rel)==ctor]]
def cstr(rva):
    o=pe.get_offset_from_rva(rva); e=data.find(b'\0',o); return data[o:e].decode('latin1')
for c in calls:
    o=pe.get_offset_from_rva(c); w=data[o-48:o]
    def lea(code):
        i=w.rfind(code)
        if i<0: return None
        d=struct.unpack('<i',w[i+3:i+7])[0]; return c-48+i+7+d
    def imm(code):
        i=w.rfind(code); return struct.unpack('<I',w[i+len(code):i+len(code)+4])[0] if i>=0 else None
    obj=lea(b'\x48\x8d\x0d'); nm=lea(b'\x48\x8d\x15')
    print('%x obj %s type %-5s %-30s a20=%s a28=%s'%(c,hex(obj) if obj else '?',hex(imm(b'\x41\xb8')) if imm(b'\x41\xb8') is not None else '?',cstr(nm) if nm else '?',imm(b'\xc7\x44\x24\x20'),imm(b'\xc7\x44\x24\x28')))
