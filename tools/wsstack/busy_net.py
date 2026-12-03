exec(open('ex5.py').read().split("EV=0xffff")[0].replace("from km import *","import struct"))
import collections
net=collections.Counter();info={};calls=collections.defaultdict(list)
rows=[]
for l in open('busy.out'):
    if not l.startswith('W '): continue
    h,fr=l.split(' : ') if ' : ' in l else (l.split(' :')[0],'')
    kv=dict(x.split('=') for x in h.split()[1:])
    t=kv['this']; dl=int(kv['d']); net[t]+=dl
    info[t]=(sd(int(kv['vt'],16)),kv['depth'],kv['topvt'])
    calls[t].append((dl,kv['own'],kv['tops'],[s(int(x,16)) for x in fr.split()[:9]]))
    rows.append((t,dl,kv['tops']))
print('calls',len(rows),'objects',len(net))
print('root state seq (changes):')
last=None
for i,(t,dl,ts) in enumerate(rows):
    if ts!=last: print('  #%d before-call tops=%s  (call: %s %+d %s)'%(i,ts,t[-6:],dl,info[t][0])); last=ts
print('\nobjects with nonzero net:')
for t,n in net.items():
    if n:
        print(' %s net=%+d cls=%s depth=%s ncalls=%d'%(t,n,info[t][0],info[t][1],len(calls[t])))
        for dl,own,ts,fr in calls[t][-3:]:
            print('    %+d own=%s tops=%s'%(dl,own,ts)); 
            for f in fr: print('        ',f)
