import sys,os,struct,time; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
B=find_base(); base=struct.unpack('<Q',rd(B+0x9C3E108,8))[0]
ids=[int(x,16) for x in sys.argv[2:]]; secs=float(sys.argv[1])
last={}; ch=[]; t0=time.time()
while time.time()-t0<secs:
    for i in ids:
        e=rd(base+16*i,16); t=struct.unpack('<Q',e[:8])[0]
        vw=struct.unpack('<Q',rd(t+0x68,8) or b'\0'*8)[0] if t else 0
        rec=rd(vw,12)[4:12].hex() if vw and rd(vw,12) else None
        cur=(e.hex(),hex(vw),rec)
        if last.get(i)!=cur: ch.append((round(time.time()-t0,3),hex(i))+cur); last[i]=cur
for c in ch[:80]: print(*c)
