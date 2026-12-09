from km import *
import collections,re
H=0xffffff8000ec8cd0
X=q(H)
offs=[o for o in range(0,0xc00,8) if ok(X+o+8) and q(X+o+8)==H]
print('link offs',[hex(o) for o in offs])
OFF=offs[0]
th=[];e=X
while e!=H and len(th)<2000:
    th.append(e); e=q(e+OFF)
print('threads walked',len(th))
# tasks
TH=0xffffff8000ed6918; Y=q(TH)
toffs=[o for o in range(0,0x1000,8) if ok(Y+o+8) and q(Y+o+8)==TH]
print('task link offs',[hex(o) for o in toffs], 'first task',hex(Y))
tasks=[];e=Y
if toffs:
    while e!=TH and len(tasks)<2000:
        tasks.append(e); e=q(e+toffs[0])
print('tasks',len(tasks))
ts=set(tasks)
# field stats over threads
N=0xa00
cnt_task=collections.Counter();cnt_stack=collections.Counter();cnt_text=collections.Counter()
for t in th:
    b=rd(t,N)
    for o in range(0,N,8):
        v=struct.unpack_from('<Q',b,o)[0]
        if v in ts: cnt_task[o]+=1
        if v>>40==0xffffff and v&0x3fff==0 and v>0xffffff8100000000: cnt_stack[o]+=1
        if 0xffffff8000200000<=v<0xffffff8000c00000: cnt_text[o]+=1
print('task field cands',[(hex(o),c) for o,c in cnt_task.most_common(4)])
print('stack cands',[(hex(o),c) for o,c in cnt_stack.most_common(6)])
print('text cands',[(hex(o),c) for o,c in cnt_text.most_common(8)])
# names near tasks
for t in tasks[:400]:
    try: b=rd(t-0x800,0x800)
    except Exception: continue
    m=re.findall(rb'[A-Za-z][A-Za-z0-9_.\-]{3,31}\x00',b)
    if b'WindowServer\x00' in b: print('WS task',hex(t),'name at -',hex(0x800-b.rfind(b'WindowServer\x00')))
import pickle; pickle.dump((OFF,th,tasks),open('lists.pkl','wb'))
