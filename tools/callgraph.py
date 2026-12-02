# Lists kernel functions reachable from the early boot roots (direct calls, depth-limited), whose first
# instructions report.rs can move, minus generic helpers. Output: Rust string literals for CHECKPOINTS.
import re, struct, subprocess, sys
K = sys.argv[1]
ROOTS = sys.argv[2].split(',')
DEPTH = int(sys.argv[3])
LIMIT = int(sys.argv[4])
SKIP = re.compile(r'^(___|_Assert|_dtrace|_mp_safe_spin|_(kprintf|printf|panic|os_log|_os_log|kernel_debug|lck_|lck_mtx|lck_spin|mutex|bzero|bcopy$|memcpy|memset|memmove|strl?cpy|strl?cat|strn?cmp|strlen|snprintf|__stack_chk|PE_parse_boot_arg|ml_set_interrupts|ml_get_interrupts|_rtc_nanotime|zalloc|zfree|kalloc|kfree|kheap|IOLog|IOMalloc|IOFree|OSObject|os_ref|hw_lock|simple_lock|thread_call|assert|current_thread|get_cpu|cpu_number|mp_enable_preemption|mp_disable_preemption|_disable_preemption|_enable_preemption|ml_static|vm_map_lookup|pmap_enter|pmap_find|PE_state|serial_|uart|console_|cnputc|vcputc|doprnt|_doprnt|telemetry|kasan|counter_|percpu|os_atomic|ipc_kobject|clock_get|absolutetime|nanotime|mach_absolute|rtc_|tmrCvt|workq|zone_|hw_atomic|ovbcopy|copyout|copyin|strlen|strnlen|snprintf|scnprintf|vsnprintf|kalloc_ext|kfree_ext|lck_ticket|lck_mtx|cpuid_features|cpuid_info|cpu_datap|pmap_enter_options|console_write|vm_page|vm_object|thread_|task_|ipc_|mach_|kmem_|zone|OSString|OSSymbol|OSDictionary|OSArray|OSNumber|OSData|OSBoolean|IORegistry|IOLock|IORecursiveLock|IOSimpleLock|_ZN8OSObject|_ZN12OSDictionary|_ZN8OSString|_ZN8OSSymbol|_ZNK|ml_|hw_|lck_|os_|sched_|wait_|clear_wait|timer_call|timer_queue|thread_wakeup|assert_wait))')
nm = subprocess.run(['llvm-nm', '-n', K], capture_output=True, text=True).stdout.split('\n')
syms = [(int(a, 16), n) for a, t, n in (l.split() for l in nm if len(l.split()) == 3) if t in 'Tt']
addr = {n: a for a, n in syms}
ends = {}
for i, (a, n) in enumerate(syms):
    j = i + 1
    while j < len(syms) and syms[j][0] == a: j += 1
    ends[n] = syms[j][0] if j < len(syms) else a + 0x1000
k = open(K, 'rb').read()
n = struct.unpack_from('<I', k, 16)[0]; off = 32; segs = []
for _ in range(n):
    cmd, sz = struct.unpack_from('<II', k, off)
    if cmd == 0x19:
        segs.append(struct.unpack_from('<QQQQ', k, off + 24))
    off += sz
def rd(va, ln):
    for s in segs:
        if s[0] <= va < s[0] + s[3]: return k[s[2] + va - s[0]: s[2] + va - s[0] + ln]
def movable(b):
    i = 0
    while i < 5:
        if i >= len(b): return False
        c = b[i]; n1 = b[i+1] if i+1 < len(b) else -1; n2 = b[i+2] if i+2 < len(b) else -1
        if 0x50 <= c <= 0x57: i += 1
        elif c == 0x41 and 0x50 <= n1 <= 0x57: i += 2
        elif c == 0x48 and n1 == 0x89 and n2 == 0xe5: i += 3
        elif c == 0x48 and n1 == 0x83 and n2 == 0xec: i += 4
        elif c == 0x48 and n1 == 0x81 and n2 == 0xec: i += 7
        elif c == 0x89 and n1 >= 0xc0: i += 2
        elif c in (0x48, 0x49, 0x4c, 0x4d) and n1 == 0x89 and n2 >= 0xc0: i += 3
        elif c == 0xe8: i += 5
        else: return False
    return True
def callees(name):
    a = addr[name]
    out = subprocess.run(['llvm-objdump', '-d', '--no-show-raw-insn', f'--start-address={a:#x}', f'--stop-address={ends[name]:#x}', K], capture_output=True, text=True).stdout
    return re.findall(r'call[q]?\s+0x[0-9a-f]+ <(_[A-Za-z0-9_]+)>', out)
order, seen, frontier = [], set(), [r for r in ROOTS if r in addr]
for d in range(DEPTH + 1):
    nxt = []
    for f in frontier:
        if f in seen: continue
        seen.add(f)
        if not SKIP.match(f) and movable(rd(addr[f], 16) or b''):
            order.append(f)
        if d < DEPTH:
            nxt += [c for c in callees(f) if c in addr and c not in seen]
    frontier = nxt
for f in order[:LIMIT]:
    print(f'    "{f}",')
print(f'// {len(order)} found, {min(len(order), LIMIT)} listed', file=sys.stderr)
