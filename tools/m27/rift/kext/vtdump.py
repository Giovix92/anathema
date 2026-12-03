import sys
sys.argv = [sys.argv[0], sys.argv[1], sys.argv[2], sys.argv[1], sys.argv[2]]
exec(open('/home/stela/m27kc/kext/vtcheck.py').read().split('\nmine = ')[0])
s = slots(sys.argv[1], sys.argv[2])
for i, n in enumerate(s):
    if i >= 229:
        print(i, n)
print('total', len(s))
