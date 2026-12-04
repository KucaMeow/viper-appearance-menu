import json,struct
exec(open(__import__('os').path.dirname(__import__('os').path.abspath(__file__))+'/glb.py').read().split("print('pos0'")[0])
q=open(B+'buffers/02_0.bin','rb').read(); d=json.load(open(B+'model.json',encoding='utf-8'))['drawable']['buffers'][2]['mesh_blob']
base,step=d['position_base'],d['position_step']
bad=0; mx=0
for i in range(2281):
    v=struct.unpack_from('<Q',q,128+8*i)[0]
    for name,(a,b,c) in {'24-24-16':(v&0xffffff,(v>>24)&0xffffff,v>>48)}.items():
        z,x,y=[base[k]+step[k]*t for k,t in enumerate((a,b,c))]
        p=pos[i]; e=max(abs(p[0]-x),abs(p[1]-z),abs(-p[2]-y)); mx=max(mx,e); bad+=e>1e-4
print('bad',bad,'max err',mx)
def joaat(s):
    h=0
    for c in s.lower().encode(): h=(h+c)&0xffffffff; h=(h+(h<<10))&0xffffffff; h^=h>>6
    h=(h+(h<<3))&0xffffffff; h^=h>>11; return (h+(h<<15))&0xffffffff
n='player_story000_00_tshirtcrop_fr1_000_regular_cc_un_short_full'
print('%08X'%joaat(n)); s=open(B+'sys.bin','rb').read()
for e in d: pass
for x in json.load(open(B+'model.json',encoding='utf-8'))['drawable']['buffers']: print(x['struct_off'],x['gfx_off'],s[x['struct_off']:x['struct_off']+96].hex(' ',4))
want=[]
for i in range(40,60):
    p=pos[i]; want.append([round((c-base[k])/step[k]) for k,c in enumerate((-p[2] if 0 else p[1],p[0],-p[2]))])
def fetch(i,o,n,swap):
    v=struct.unpack_from('<Q',q,o0+8*i)[0]
    if swap: v=(v>>32)|((v&0xffffffff)<<32)
    return (v>>o)&((1<<n)-1)
for o0 in (128,):
  for swap in (0,1):
    for k,n in ((0,24),(1,24),(2,16)):
      for o in range(0,65-n):
        e=sum(abs(fetch(40+j,o,n,swap)-want[j][k])<(400 if n==24 else 3) for j in range(20))
        if e>5: print('swap',swap,'axis',k,'bits',o,n,e)
# split: 16 low bits in one place, 8 high bits elsewhere
for k,n in ((0,24),(1,24)):
    for lo in range(0,49):
        e=sum(abs(fetch(40+j,lo,16,0)-(want[j][k]>>8))<3 for j in range(20))
        if e>5: print('axis',k,'top16 at',lo,e)
    for lo in range(0,49):
        e=sum(abs(fetch(40+j,lo,16,0)-(want[j][k]&0xffff))<300 for j in range(20))
        if e>8: print('axis',k,'low16 at',lo,e)
# is the vertex order the same at all
import collections
a=set((w[2]) for w in [[0,0,round((-p[2]-base[2])/step[2])] for p in pos])
for o in (0,16,32,48):
    b=set(struct.unpack_from('<H',q,128+8*i+o//8)[0] for i in range(2281)); print('u16 at',o,'shared',len(a&b),len(a))
