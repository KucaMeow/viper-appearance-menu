"""Fits a downloaded mask (.glb) onto the base mask and writes a custom model folder:
model.glb (shape in the base's space), texture.png + palette.png (colors through a palette)."""
import sys, os, io, json, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from PIL import Image
import glbinfo as G

src, base_glb, out, name, base_hash = sys.argv[1:6]
os.makedirs(out, exist_ok=True)
j, b = G.load(src)
mi, W, _ = G.world_meshes(j)[0]
p = j['meshes'][mi]['primitives'][0]
P = G.acc(j, b, p['attributes']['POSITION']).astype(float)
N = G.acc(j, b, p['attributes']['NORMAL']).astype(float)
UV = G.acc(j, b, p['attributes']['TEXCOORD_0']).astype(np.float32)
I = G.acc(j, b, p['indices']).astype(np.uint32)
Pw = (np.c_[P, np.ones(len(P))] @ W.T)[:, :3]
R = W[:3, :3]; Nw = N @ np.linalg.inv(R).T; Nw /= np.linalg.norm(Nw, axis=1, keepdims=True)
# Facing the other way: turn half round the up axis.
Pw[:, [0, 2]] *= -1; Nw[:, [0, 2]] *= -1
jb, bb = G.load(base_glb)
Q = G.acc(jb, bb, jb['meshes'][0]['primitives'][0]['attributes']['POSITION']).astype(float)
qmin, qmax, pmin, pmax = Q.min(0), Q.max(0), Pw.min(0), Pw.max(0)
s = (qmax[0] - qmin[0]) * 1.05 / (pmax[0] - pmin[0])
V = Pw * s
vmin, vmax = V.min(0), V.max(0)
shift = np.array([(qmin[0] + qmax[0]) / 2 - (vmin[0] + vmax[0]) / 2, qmax[1] + 0.01 - vmax[1], qmin[2] - vmin[2]])
V = (V + shift).astype(np.float32)
Nw = Nw.astype(np.float32)
print('scale', s, 'bounds', V.min(0).round(3), V.max(0).round(3), 'base', qmin.round(3), qmax.round(3))
# A plain glb: one mesh, positions, normals, uv, indices.
blobs = [V.tobytes(), Nw.tobytes(), UV.tobytes(), I.tobytes()]
views, offs, o = [], [], 0
for bl in blobs:
    offs.append(o); views.append({'buffer': 0, 'byteOffset': o, 'byteLength': len(bl)}); o += (len(bl) + 3) & ~3
binary = b''.join(bl + b'\0' * (((len(bl) + 3) & ~3) - len(bl)) for bl in blobs)
acc = [
    {'bufferView': 0, 'componentType': 5126, 'count': len(V), 'type': 'VEC3', 'min': V.min(0).tolist(), 'max': V.max(0).tolist()},
    {'bufferView': 1, 'componentType': 5126, 'count': len(V), 'type': 'VEC3'},
    {'bufferView': 2, 'componentType': 5126, 'count': len(V), 'type': 'VEC2'},
    {'bufferView': 3, 'componentType': 5125, 'count': len(I), 'type': 'SCALAR'},
]
gl = {'asset': {'version': '2.0'}, 'scene': 0, 'scenes': [{'nodes': [0]}], 'nodes': [{'mesh': 0, 'name': name}],
      'meshes': [{'primitives': [{'attributes': {'POSITION': 0, 'NORMAL': 1, 'TEXCOORD_0': 2}, 'indices': 3}]}],
      'accessors': acc, 'bufferViews': views, 'buffers': [{'byteLength': len(binary)}]}
js = json.dumps(gl).encode(); js += b' ' * ((4 - len(js) % 4) % 4)
glb = struct.pack('<III', 0x46546C67, 2, 12 + 8 + len(js) + 8 + len(binary)) + struct.pack('<II', len(js), 0x4E4F534A) + js + struct.pack('<II', len(binary), 0x004E4942) + binary
open(os.path.join(out, 'model.glb'), 'wb').write(glb)
# The color picture through a palette of 128 colors.
mat = j['materials'][p.get('material', 0)]
tex = j['textures'][mat['pbrMetallicRoughness']['baseColorTexture']['index']]
img = j['images'][tex['source']]
v = j['bufferViews'][img['bufferView']]
im = Image.open(io.BytesIO(b[v.get('byteOffset', 0):v.get('byteOffset', 0) + v['byteLength']])).convert('RGB')
side = 512
if max(im.size) > side:
    im = im.resize((side, side * im.size[1] // im.size[0]), Image.LANCZOS)
q = im.quantize(colors=128, method=Image.MEDIANCUT)
pal = np.array(q.getpalette()[:128 * 3], float).reshape(-1, 3)
idx = np.array(q)
order = np.argsort(pal @ [0.299, 0.587, 0.114])
rank = np.empty(128, int); rank[order] = np.arange(128)
idx = rank[idx]; pal = pal[order]
gray = np.round((2 * idx + 1) * 255 / 256).astype(np.uint8)
Image.fromarray(np.stack([gray, gray, gray, np.full_like(gray, 255)], -1), 'RGBA').save(os.path.join(out, 'texture.png'))
linear = np.round(255 * (pal / 255) ** 2.2).astype(np.uint8)
row = np.repeat(np.concatenate([linear, np.full((128, 1), 255, np.uint8)], 1), 2, 0)
Image.fromarray(np.tile(row[None], (8, 1, 1)), 'RGBA').save(os.path.join(out, 'palette.png'))
open(os.path.join(out, 'model.txt'), 'w', encoding='utf-8').write(f'name = {name}\nbase = {base_hash}\ntest = yes\n')
print('written', os.listdir(out))
