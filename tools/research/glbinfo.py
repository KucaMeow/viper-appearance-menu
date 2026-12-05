import sys,json,struct
import numpy as np
def load(p):
    d=open(p,'rb').read(); n=struct.unpack_from('<I',d,12)[0]; j=json.loads(d[20:20+n])
    off=20+n; bl=struct.unpack_from('<I',d,off)[0]; b=d[off+8:off+8+bl]; return j,b
def acc(j,b,i):
    a=j['accessors'][i]; v=j['bufferViews'][a['bufferView']]
    comp={5126:'<f4',5123:'<u2',5125:'<u4',5121:'u1'}[a['componentType']]; nc={'SCALAR':1,'VEC2':2,'VEC3':3,'VEC4':4}[a['type']]
    st=v.get('byteStride'); o=v.get('byteOffset',0)+a.get('byteOffset',0)
    if st and st!=np.dtype(comp).itemsize*nc:
        return np.array([np.frombuffer(b,comp,nc,o+k*st) for k in range(a['count'])])
    return np.frombuffer(b,comp,a['count']*nc,o).reshape(a['count'],nc) if nc>1 else np.frombuffer(b,comp,a['count'],o)
def mat(nd):
    if 'matrix' in nd: return np.array(nd['matrix'],float).reshape(4,4).T
    M=np.eye(4)
    if 'scale' in nd: M=M@np.diag(list(nd['scale'])+[1])
    if 'rotation' in nd:
        x,y,z,w=nd['rotation']; R=np.array([[1-2*(y*y+z*z),2*(x*y-z*w),2*(x*z+y*w)],[2*(x*y+z*w),1-2*(x*x+z*z),2*(y*z-x*w)],[2*(x*z-y*w),2*(y*z+x*w),1-2*(x*x+y*y)]])
        R4=np.eye(4); R4[:3,:3]=R; M=R4@M
    if 'translation' in nd: T=np.eye(4); T[:3,3]=nd['translation']; M=T@M
    return M
def world_meshes(j):
    out=[]
    def walk(i,P):
        nd=j['nodes'][i]; W=P@mat(nd)
        if 'mesh' in nd: out.append((nd['mesh'],W,nd.get('skin')))
        for c in nd.get('children',[]): walk(c,W)
    sc=j['scenes'][j.get('scene',0)]
    for r in sc['nodes']: walk(r,np.eye(4))
    return out
if __name__=='__main__':
    j,b=load(sys.argv[1])
    for mi,W,sk in world_meshes(j):
        for p in j['meshes'][mi]['primitives']:
            P=acc(j,b,p['attributes']['POSITION']).astype(float)
            Pw=(np.c_[P,np.ones(len(P))]@W.T)[:,:3] if sk is None else P
            print('mesh',mi,'skin',sk,'n',len(P),'min',Pw.min(0).round(4),'max',Pw.max(0).round(4),'center',((Pw.min(0)+Pw.max(0))/2).round(4))
