import sys,os,glob,json; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
NM=b'tshirtcrop_fr1_010_regular_cc_un_short_full.#dr'
# addresses again
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
a=0x100000000; m=MBI(); hits=[]
while a<0x700000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0x66 and not m.pr&0x100:
        d=rd(m.b,m.s) or b''; i=d.find(NM)
        while i>=0: hits.append(m.b+i); i=d.find(NM,i+1)
    a=(m.b or 0)+m.s
print([hex(x) for x in hits])
def prot(a):
    k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)); return hex(m.pr or 0),hex(m.t or 0),hex(m.b or 0),hex(m.s),hex(m.st)
for d in sorted(glob.glob("<SixNG exports>/worn/models/packs/*/")):
    s=open(d+'sys.bin','rb').read(); j=json.load(open(d+'model.json',encoding='utf-8')); o=s.find(NM)
    raw=open(glob.glob("<SixNG exports>/worn/raw/packs/"+os.path.basename(d[:-1])+"*")[0],'rb').read()
    print(d[-10:-1],len(s),'name@',hex(o),'verts',[x['vertex_count'] for x in j['meshes']],'raw',len(raw))
    for x in hits:
        if (x-o)&0xf: continue
        for b in j['drawable']['buffers']:
            so=b['struct_off']; l=rd(x-o+so,96)
            if not l: continue
            f=s[so:so+96]
            if l[8:12]==f[8:12]:
                p=struct.unpack_from('<Q',l,24)[0]; g=rd(p,64) if p>0x10000 else None
                file=raw[len(s)+b['gfx_off']:][:64]
                print('  sys',hex(x-o),'buf',b['kind_hint'],b['bytes'],'ptr',hex(p),prot(p) if p>0x10000 else '', 'SAME' if g==file else 'other', (g or b'')[:16].hex(),file[:16].hex())
