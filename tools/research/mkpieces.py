import sys,os,json,glob; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
A=json.load(open("<SixNG folder>/work/index/asset_drawables_v2.json",encoding='utf-8'))['by_guid']
good=set(json.load(open('diffuse.json'))['good'])
B=find_base(); t=u64(B+0xAB566C0); recs=u64(t+0x10); n=u32(t+0x18)&0xfffffff; gr=u64(t+0x20)
G=rd(gr,n*0xD0); P={}
for g in range(n):
    for i in range(16):
        if G[g*0xD0+i]<0x80:
            hh,ix=struct.unpack_from('<II',G,g*0xD0+16+12*i); P[hh]=ix
R=rd(recs,(max(P.values())+1)*0x58); V={}
def var(p,c):
    if p not in V: V[p]=rd(p,0xB8*c) or b''
    return V[p]
L={0xb4d9d470:'upper',0xe0622b84:'lower'}
cat={l.split('|')[0]:l.split('|') for l in open(glob.glob('<game folder>/mods/viper_appearance_menu/catalog.txt')[0],encoding='utf-8')}
out={}
for h0 in P:
    key='%08X'%h0
    if key not in cat: continue
    style=int(cat[key][4].split(',')[0],16); q=h0; guid=0; hid={}
    for _ in range(8):
        if q not in P: break
        o=P[q]*0x58; c=struct.unpack_from('<i',R,o+12)[0]; p=struct.unpack_from('<Q',R,o+16)[0]
        if 0<c<257:
            d=var(p,c)
            for j in range(c):
                if struct.unpack_from('<I',d,j*0xB8)[0]!=style: continue
                g_=struct.unpack_from('<Q',d,j*0xB8+8)[0]; guid=guid or g_
                m=struct.unpack_from('<Q',d,j*0xB8+0x60)[0]; k2=struct.unpack_from('<H',d,j*0xB8+0x68)[0]
                if m and k2 and k2<64:
                    x=rd(m,36*k2) or b''
                    for i in range(len(x)//36):
                        la=struct.unpack_from('<I',x,36*i)[0]
                        if la in L: hid.setdefault(L[la],int.from_bytes(x[36*i+4:36*i+36],'little'))
        q=struct.unpack_from('<I',R,o+4)[0]
        if not q: break
    if not guid: continue
    c=A.get('%016x'%guid)
    if not c: continue
    nm=max(c,key=lambda x:x[1])[0]
    e=out.setdefault(nm,{'ids':[],'picture':nm in good,'clear':len(c)==1})
    if len(e['ids'])<6: e['ids'].append([key,cat[key][3]])
    if hid and 'hide' not in e: e['hide']={k_:'%x'%v for k_,v in hid.items()}
json.dump(out,open("tools/blender/pieces.json",'w',encoding='utf-8'),separators=(',',':'),ensure_ascii=False)
print(len(out),sum(e['picture'] for e in out.values()),sum('hide' in e for e in out.values()),os.path.getsize("tools/blender/pieces.json"))
for k_ in ('tshirtcrop_fr1_010_regular_cc_un_short_full','hatbucket_fr1_007_regular_ws00_full'): print(k_,out.get(k_))
