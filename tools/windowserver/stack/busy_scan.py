exec(open('ex5.py').read().split("EV=0xffff")[0])
import re
EV=0xffffff9fbdf07de0
print('root state0=%x state1=%x'%(d(EV+0x48),d(EV+0x4c)))
res=[]
for m in re.finditer(rb'[\x00-\x03]\x80\xff\xff\xff',M):
    p=m.start()-3
    if p%8 or p+0x50>len(M): continue
    vt,rc=struct.unpack_from('<QQ',M,p)
    if not(0<rc<0x10000000 and (rc>>16)<=(rc&0xffff)): continue
    prov,=struct.unpack_from('<Q',M,p+0x30)
    s0,s1=struct.unpack_from('<II',M,p+0x48)
    r18,r20=struct.unpack_from('<QQ',M,p+0x18)
    if (r18>>36)!=0xffffff9 or (r20>>36)!=0xffffff9: continue
    b=s1&0x3ff
    if not(0<b<64): continue
    n=sd(vt)
    if not n or (n.startswith('_') and '__ZTV' not in n) or re.match(r'__ZTV\d+OS',n): continue
    try: pn=sd(q(prov)) if prov else 'none'
    except Exception: continue
    if prov and not pn: continue
    res.append((p,n,s1,s0,pn))
for r in res: print('phys %x cls=%s state1=%x state0=%x provider=%s'%r)
print('n',len(res))
