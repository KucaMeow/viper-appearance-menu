import sys,os,glob; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
src=open(os.path.dirname(os.path.abspath(__file__))+'/live3.py').read().split("def prot")[0].replace("tshirtcrop_fr1_010_regular_cc_un_short_full","masksnovelty_mr1_047_hc_un_full"); exec(src)
for d in glob.glob(os.path.dirname(os.path.abspath(__file__))+"/maskx/models/packs/*/"):
    s=open(d+'sys.bin','rb').read(); o=s.find(NM)
    for x in hits:
        base=x-o
        if base&0xfff: continue
        rec=base+0x860; tb=u64(rec+0x10)
        if not tb: continue
        print(os.path.basename(d[:-1])[-8:],hex(base),'table',hex(tb),[hex(u64(tb+8*i) or 0) for i in range(6)])
