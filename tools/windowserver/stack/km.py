import struct,mmap,sys
f=open('/tmp/wsmem.bin','rb'); M=mmap.mmap(f.fileno(),0,prot=mmap.PROT_READ)
CR3=0x6c981000
def pq(a): 
    if a+8>len(M): raise KeyError(a)
    return struct.unpack_from('<Q',M,a)[0]
def v2p(v):
    t=CR3&~0xfff
    for sh in (39,30,21,12):
        e=pq(t+((v>>sh)&0x1ff)*8)
        if not e&1: raise KeyError(v)
        if sh in (30,21) and e&0x80:
            m=(1<<sh)-1; return (e&0x000ffffffffff000&~m)|(v&m)
        t=e&0x000ffffffffff000
    return t|(v&0xfff)
def rd(v,n):
    out=b''
    while n:
        k=min(n,0x1000-(v&0xfff)); p=v2p(v); out+=M[p:p+k]; v+=k; n-=k
    return out
def q(v): return struct.unpack('<Q',rd(v,8))[0]
def d(v): return struct.unpack('<I',rd(v,4))[0]
def ok(v):
    try: v2p(v); return True
    except Exception: return False
