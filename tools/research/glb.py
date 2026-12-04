import json,struct,sys
B="<SixNG exports>/raw/models/packs/player_story000_00_tshirtcrop_fr1_000_regular_cc_un_short_full_c6c8d010/"
b=open(B+'model.glb','rb').read(); n=struct.unpack_from('<I',b,12)[0]; j=json.loads(b[20:20+n]); bn=b[28+n:]
for m in j['meshes']:
    for p in m['primitives']:
        print(m['name'],{k:(j['accessors'][v]['count'],j['accessors'][v]['componentType'],j['accessors'][v]['type']) for k,v in p['attributes'].items()},'idx',j['accessors'][p['indices']]['count'])
p=j['meshes'][0]['primitives'][0]
def acc(i):
    a=j['accessors'][i]; v=j['bufferViews'][a['bufferView']]; return bn[v.get('byteOffset',0)+a.get('byteOffset',0):],a
d,a=acc(p['attributes']['POSITION']); pos=[struct.unpack_from('<3f',d,12*i) for i in range(a['count'])]
ix,ai=acc(p['indices']); w={5123:'H',5125:'I'}[ai['componentType']]; I=struct.unpack_from('<%d%s'%(ai['count'],w),ix,0)
print('pos0',pos[:3],'idx',I[:12])
import glob,os
for f in sorted(glob.glob(B+'buffers/*'))+[B+'sys.bin']:
    q=open(f,'rb').read(); r=(pos[0][0],-pos[0][2],pos[0][1])
    k=q.find(struct.pack('<3f',*r)); k2=q.find(struct.pack('<f',pos[0][0])); kk=q.find(struct.pack('<6H',*I[:6]))
    print(os.path.basename(f),len(q),'pos at',k,k2,'idx at',kk,'head',q[:64].hex(' ',4))
