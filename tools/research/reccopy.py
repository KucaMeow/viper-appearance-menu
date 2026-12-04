import sys,os,struct,json; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
hw=k.OpenProcess(0x0438,False,P); H=0x410000
def wr(at,b):
    old=W.DWORD(); n=C.c_size_t(); o2=W.DWORD()
    k.VirtualProtectEx(W.HANDLE(hw),C.c_void_p(at),len(b),0x04,C.byref(old))
    ok=k.WriteProcessMemory(W.HANDLE(hw),C.c_void_p(at),b,len(b),C.byref(n))
    k.VirtualProtectEx(W.HANDLE(hw),C.c_void_p(at),len(b),old.value,C.byref(o2)); return ok
f='recsave.json'
if sys.argv[1]=='copy':
    src=rd(H+32*int(sys.argv[2],16),32); assert src[:4]==b'vVIE'
    save={}
    for s in sys.argv[3:]:
        at=H+32*int(s,16); o=rd(at,32); assert o[:4]==b'vVIE'; save[hex(at)]=o.hex()
        print(s,o.hex(),'->',wr(at,src), rd(at,32).hex())
    json.dump(save,open(f,'w'))
else:
    for at,o in json.load(open(f)).items():
        print(at, wr(int(at,16),bytes.fromhex(o)), rd(int(at,16),32).hex()==o)
