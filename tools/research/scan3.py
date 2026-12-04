import sys,os,glob,json,time; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
R="<SixNG exports>/worn/models/packs/"
pats={}
for d in sorted(glob.glob(R+'*/')):
    m=json.load(open(d+'model.json',encoding='utf-8'))
    for x,f in zip([x for x in m['drawable']['buffers']],sorted(glob.glob(d+'buffers/*'))):
        pass
    for f in sorted(glob.glob(d+'buffers/*')):
        q=open(f,'rb').read()
        if len(q)>20000: pats[os.path.basename(d[:-1])[-8:]+'/'+os.path.basename(f)]=(q[4096:4096+64],4096)
pats['name']=(b'tshirtcrop',0)
t0=time.time(); tot=0; a=0x100000000; m=MBI(); regs=[]
while a<0x700000000 and k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)):
    if m.st==0x1000 and m.pr&0x66 and not m.pr&0x100: regs.append((m.b,m.s,m.pr,m.t))
    a=(m.b or 0)+m.s
print(len(regs),sum(r[1] for r in regs)>>20,'MB',flush=True)
for b,s,pr,t in regs:
    for o in range(0,s,1<<24):
        d=rd(b+o,min((1<<24)+64,s-o))
        if not d: continue
        for n,(p,off) in pats.items():
            i=d.find(p)
            while i>=0:
                print(n,hex(b+o+i-off),'prot',hex(pr),'t%.0f'%(time.time()-t0),flush=True); i=d.find(p,i+1)
print('done %.0f s'%(time.time()-t0))
