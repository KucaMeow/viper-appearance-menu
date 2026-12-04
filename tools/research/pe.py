import struct,capstone,re
class PE:
    def __init__(s,p):
        s.d=open(p,'rb').read(); d=s.d
        e=struct.unpack_from('<I',d,60)[0]; n=struct.unpack_from('<H',d,e+6)[0]; o=struct.unpack_from('<H',d,e+20)[0]
        s.base=struct.unpack_from('<Q',d,e+48)[0]; s.sec=[]
        s.pdata=struct.unpack_from('<II',d,e+24+112+24)
        for i in range(n):
            a=e+24+o+40*i; nm=d[a:a+8].rstrip(b'\0').decode('latin1'); vs,va,rs,ro=struct.unpack_from('<IIII',d,a+8); s.sec.append((nm,va,vs,ro,rs))
    def off(s,r):
        for n,va,vs,ro,rs in s.sec:
            if va<=r<va+max(vs,rs): return r-va+ro
    def rva(s,o):
        for n,va,vs,ro,rs in s.sec:
            if ro<=o<ro+rs: return o-ro+va
    def get(s,r,n): o=s.off(r); return s.d[o:o+n]
    def cstr(s,r):
        o=s.off(r)
        if o is None: return None
        e=s.d.find(b'\0',o,o+300); b=s.d[o:e] if e>0 else b''
        return b.decode('latin1') if len(b)>3 and all(32<=c<127 or c>=0x80 for c in b) else None
    def funcs(s):
        r,n=s.pdata; b=s.get(r,n); return [struct.unpack_from('<III',b,i)[:2] for i in range(0,len(b)-11,12)]
    def fn(s,r):
        for a,b in s.funcs():
            if a<=r<b: return a,b
    def xref(s,t):
        out=[]
        for n,va,vs,ro,rs in s.sec:
            if n!='.text': continue
            t2=s.d[ro:ro+rs]
            for m in re.finditer(rb'[\x48\x4c]\x8d[\x05\x0d\x15\x1d\x25\x2d\x35\x3d]',t2):
                i=m.start()
                if va+i+7+struct.unpack_from('<i',t2,i+3)[0]==t: out.append(va+i)
        return out
    def dis(s,a,n,strs=True):
        md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_64)
        for i in md.disasm(s.get(a,n),a):
            x=''
            m=re.search(r'\[rip ([+-]) (0x[0-9a-f]+)\]',i.op_str)
            if m:
                t=i.address+i.size+int(m[2],16)*(1 if m[1]=='+' else -1); x=f' ; {t:x}'
                c=s.cstr(t) if strs and i.mnemonic=='lea' else None
                if c: x+=' "'+c[:110]+'"'
            print(f'{i.address:x} {i.mnemonic} {i.op_str}{x}')
