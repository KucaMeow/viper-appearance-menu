import ctypes as C, ctypes.wintypes as W, struct, subprocess, re, sys
k=C.WinDLL('kernel32',use_last_error=True); ps=C.WinDLL('psapi')
k.OpenProcess.restype=W.HANDLE
def pid():
    o=subprocess.run(['tasklist','/fo','csv','/nh'],capture_output=True).stdout.decode('cp866','replace')
    cand=[]  # (memkb, pid)
    for l in o.splitlines():
        m=re.match(r'"((?:\.victory\.viper|viper-darner|vodka)[^"]*)","(\d+)","[^"]*","\d+","([^"]*)"',l)
        if m:
            kb=int(''.join(ch for ch in m.group(3) if ch.isdigit()) or 0)
            cand.append((kb,int(m.group(2))))
    if cand:
        cand.sort(reverse=True)  # largest memory first = the game, not a helper
        return cand[0][1]
P=pid()
h=k.OpenProcess(0x0410,False,P) if P else None   # QUERY | VM_READ
def rd(a,n):
    b=C.create_string_buffer(n); got=C.c_size_t()
    ok=k.ReadProcessMemory(W.HANDLE(h),C.c_void_p(a),b,C.c_size_t(n),C.byref(got))
    return b.raw[:got.value] if ok else None
def u32(a): b=rd(a,4); return struct.unpack('<I',b)[0] if b else None
def u64(a): b=rd(a,8); return struct.unpack('<Q',b)[0] if b else None
def find_base():
    arr=(C.c_void_p*2048)(); need=W.DWORD()
    ps.EnumProcessModulesEx(W.HANDLE(h),arr,C.sizeof(arr),C.byref(need),3)
    cand=[x for x in arr[:need.value//8] if x]
    class MBI(C.Structure): _fields_=[('b',C.c_void_p),('ab',C.c_void_p),('ap',W.DWORD),('p1',W.DWORD),('s',C.c_size_t),('st',W.DWORD),('pr',W.DWORD),('t',W.DWORD),('p2',W.DWORD)]
    a=0x10000; m=MBI()
    while k.VirtualQueryEx(W.HANDLE(h),C.c_void_p(a),C.byref(m),C.sizeof(m)) and a<0x7fffffff0000:
        if m.st==0x1000 and m.b==m.ab: cand.append(m.b)
        a=(m.b or 0)+m.s
    for x in cand:
        if rd(x,2)==b'MZ' and rd(x+0x41a8ca2,7)==bytes.fromhex('488b0d67608505'): return x
