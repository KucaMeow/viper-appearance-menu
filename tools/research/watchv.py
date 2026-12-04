import sys,os,struct,time; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
tex=int(sys.argv[1],16); secs=float(sys.argv[2])
link=tex+0x50; view=struct.unpack('<Q',rd(link+0x18,8))[0]; print('view',hex(view),'slot',hex((view-0x410000)//32))
last=None; t0=time.time(); n=0; changes=[]
while time.time()-t0<secs:
    v=rd(view,32); n+=1
    if v!=last:
        changes.append((round(time.time()-t0,3),v[4:12].hex())); last=v
    vv=struct.unpack('<Q',rd(link+0x18,8))[0]
    if vv!=view: changes.append((round(time.time()-t0,3),'VIEW MOVED '+hex(vv))); view=vv
print('reads',n); 
for c in changes[:60]: print(*c)
print(len(changes),'changes')
