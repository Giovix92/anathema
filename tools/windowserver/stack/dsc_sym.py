import mmap,struct,re,sys,bisect
C='/Users/aiyan/aiyansclaude-work/p3mnt/System/Library/dyld/dyld_shared_cache_x86_64'
f=open(C,'rb'); m=mmap.mmap(f.fileno(),0,prot=mmap.PROT_READ)
mo,mc=struct.unpack_from('<II',m,0x10)
maps=[struct.unpack_from('<QQQ',m,mo+i*32) for i in range(mc)]
def v2o(v):
    for a,s,o in maps:
        if a<=v<a+s: return v-a+o
    return None
# images from .map text
imgs=[];cur=None
for l in open(C+'.map'):
    l=l.rstrip('\n')
    if l.startswith('/'): cur=l
    mm=re.match(r'\s+__TEXT 0x([0-9A-F]+) -> 0x([0-9A-F]+)',l)
    if mm and cur: imgs.append((int(mm[1],16),int(mm[2],16),cur))
imgs.sort()
cache={}
def syms(base):
    if base in cache: return cache[base]
    o=v2o(base); out=[]
    ncmds=struct.unpack_from('<I',m,o+16)[0]; p=o+32
    for _ in range(ncmds):
        c,sz=struct.unpack_from('<II',m,p)
        if c==2:
            symoff,nsyms,stroff,strsize=struct.unpack_from('<IIII',m,p+8)
            for i in range(nsyms):
                strx,typ,sect,desc,val=struct.unpack_from('<IBBHQ',m,symoff+i*16)
                if typ&0xe==0xe and val:
                    e=m.find(b'\0',stroff+strx); out.append((val,m[stroff+strx:e].decode('latin1')))
        p+=sz
    out.sort(); cache[base]=out; return out
def sym(v):
    for a,b,n in imgs:
        if a<=v<b:
            s=syms(a); i=bisect.bisect_right([x for x,_ in s],v)-1
            return '%s  %s+0x%x'%(n.split('/')[-1],s[i][1] if i>=0 else '?',v-s[i][0] if i>=0 else 0)
    return None
SL=0x7ff804a7fd6e-0x7ff800740d6e
if __name__=='__main__':
    for a in sys.argv[1:]:
        v=int(a,16); print(a, sym(v-SL))
