from km import *
import pickle,subprocess,bisect,os,re
OFF,th,tasks=pickle.load(open('lists.pkl','rb'))
H=os.path.expanduser('~/anathema-work')
syms=[]
for l in subprocess.run(['llvm-nm','-n',H+'/xkernel'],capture_output=True,text=True).stdout.splitlines():
    p=l.split()
    if len(p)==3 and p[1] in 'tT': syms.append((int(p[0],16),p[2]))
syms.sort(); addrs=[a for a,_ in syms]
kx=[(int(p[1],16),int(p[2],16),p[0]) for p in (l.split() for l in open(H+'/xkc_full.map')) if len(p)>=3]
def s(a):
    for b,z,n in kx:
        if b<=a<b+z: return '%s+0x%x'%(n,a-b)
    i=bisect.bisect_right(addrs,a)-1
    if i>=0 and 0xffffff8000200000<=a<0xffffff8001200000: return '%s+0x%x'%(syms[i][1],a-addrs[i])
    return hex(a)
def name(t):
    try:
        b=rd(t-0x800,0x800)
    except Exception: return '?'
    m=re.findall(rb'[A-Za-z][A-Za-z0-9_.\-]{2,31}(?=\x00)',b[0x800-0x1f3:0x800-0x1f3+33])
    return m[0].decode() if m else '?'
tn={t:name(t) for t in tasks}
import collections
print(collections.Counter(tn.values()).most_common(60))
def dump(t):
    ks=q(t+0x88); st=d(t+0x418); cont=q(t+0x78); ev=q(t+0x18)
    print(' thread %x state=%x ev=%s cont=%s ks=%x'%(t,st,s(ev) if ev else '0',s(cont) if cont else '-',ks))
    if ks and ok(ks+0x4000-0x40):
        iks=ks+0x4000-0x40
        print('     rip',s(q(iks+56)))
        f=q(iks+16);i=0
        while i<28 and f and ok(f):
            print('     ',s(q(f+8))); f=q(f); i+=1
for t in th:
    tk=q(t+0x630)
    if tn.get(tk)=='WindowServer':
        print('task %x'%tk); dump(t)
