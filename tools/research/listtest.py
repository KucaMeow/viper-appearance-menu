import sys,os,struct,json; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
hw=k.OpenProcess(0x0438,False,P)
def wr(at,b):
    n=C.c_size_t(); return k.WriteProcessMemory(W.HANDLE(hw),C.c_void_p(at),b,len(b),C.byref(n))
LISTS=[0xd387b4bf8,0xd3933e748,0xd39b2e048]
OTHER=0x8000000D0F0BFC38  # the bikini's colour handle
F='listtest.json'
if sys.argv[1]=='set':
    i=int(sys.argv[2]); a=LISTS[i]
    s=json.load(open(F)) if os.path.exists(F) else {}
    s[str(a)]=rd(a,8).hex(); json.dump(s,open(F,'w'))
    print(hex(a),'was',rd(a,8).hex(),wr(a,struct.pack('<Q',OTHER)))
else:
    for a,v in json.load(open(F)).items(): print(hex(int(a)),wr(int(a),bytes.fromhex(v)))
    os.remove(F)
