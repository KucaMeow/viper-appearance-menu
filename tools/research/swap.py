import sys,os,struct; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from mem import *
hw=k.OpenProcess(0x0438,False,P)
def wr(a,b):
    n=C.c_size_t(); return k.WriteProcessMemory(W.HANDLE(hw),C.c_void_p(a),b,len(b),C.byref(n)) and n.value==len(b)
lo,hi,old,new=int(sys.argv[1],16),int(sys.argv[2],16),int(sys.argv[3],16),int(sys.argv[4],16)
d=rd(lo,hi-lo); done=[]
for i in range(0,len(d),4):
    if struct.unpack_from('<I',d,i)[0]==old:
        if wr(lo+i,struct.pack('<I',new)): done.append(hex(lo+i))
print('written',done)
