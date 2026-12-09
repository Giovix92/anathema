typedef unsigned long u64;

#define LOAD_KEXT 0xffffff80009850f0ul
#define KPRINTF 0xffffff8000299590ul
#define MAC_POLICY_REGISTER 0xffffff8000ab9a00ul
#define SBXBASE 0xaabbccddeeff1122ul
#define SYSCTL_REGISTER_OID 0xffffff800080fb10ul
#define SYSCTL_HANDLE_STRING 0xffffff8000810370ul
#define SYSCTL_SECURITY_MAC_CHILDREN 0xffffff8001184f78ul
#define DSMOS_PAGE_TRANSFORM_HOOK 0xffffff8000297fe0ul
#define COPYIN 0xffffff80003f32c0ul
#define COPYOUT 0xffffff80003f3470ul
#define CSBLOB_GET_CODE_DIRECTORY 0xffffff80007b8670ul
#define CSBLOB_SET_VALIDATION_CATEGORY 0xffffff80007b8570ul
#define PROC_UNIQUEID 0xffffff80007f0f20ul
#define PROC_FIND 0xffffff80007f1330ul
#define PROC_RELE 0xffffff80007f15f0ul
#define PROC_PID 0xffffff80007f1d00ul
/* the loader writes the va of the Blowfish key schedule here (18 P words, then 4 x 256 S words), or 0 */
#define DSMOSTAB 0x6a09e667f3bcc908ul

typedef int (*load_t)(const char *, int, int, unsigned short, unsigned short, void *);
typedef int (*reg_t)(void *, void *, void *);
typedef unsigned int u32;

static const char k1[] __attribute__((section(".text"))) = "com.apple.filesystems.tmpfs";
static const char k2[] __attribute__((section(".text"))) = "com.apple.AppleFSCompression.AppleFSCompressionTypeZlib";
static const char k3[] __attribute__((section(".text"))) = "com.apple.AppleFSCompression.AppleFSCompressionTypeDataless";
/* fskitd refuses to start without the LiveFS kext, and diskarbitrationd then blocks waiting for it */
static const char k4[] __attribute__((section(".text"))) = "com.apple.filesystems.lifs";
static const char fmt[] __attribute__((section(".text"))) = "anx loadkext %s: %d\n";
static const char fmt2[] __attribute__((section(".text"))) = "anx sandbox stand-in registered: %d\n";
static const char nm[] __attribute__((section(".text"))) = "Sandbox";
static const char fn[] __attribute__((section(".text"))) = "Sandbox stand-in";
/* the policy names libquarantine and the entitlement checks look for */
static const char qn[] __attribute__((section(".text"))) = "Quarantine";
static const char qfn[] __attribute__((section(".text"))) = "Quarantine stand-in";
/* security.mac.sandbox.sentinel: libsandbox reads it to build extension tokens (cfprefsd exits 254 without it) */
static const char sn[] __attribute__((section(".text"))) = "sandbox";
static const char sen[] __attribute__((section(".text"))) = "sentinel";
static const char fmt_n[] __attribute__((section(".text"))) = "N";
static const char fmt_a[] __attribute__((section(".text"))) = "A";
static const char sentinel[] __attribute__((section(".text"))) = "anathema-sandbox-sentinel-0001";

/* call 5 issues a sandbox extension: the kernel writes the token into the caller's buffer (args + 0x20). secinitd
   hands such a token to every app-sandboxed agent, and libsecinit aborts on an empty one. nothing is enforced here,
   so any token will do; consuming it (call 6) already succeeds. */
static const char tok[] __attribute__((section(".text"))) = "0;00;anathema";

/* sandbox_check(pid, NULL) (call 2 with no operation and no filter) asks whether a process is sandboxed. libxpc aborts
   an XPC service that asked for a sandbox when the answer is no: every ExtensionKit extension (widgets, wallpapers,
   Control Center modules). calls 0, 1 and 30 apply a profile, so the stand-in records the caller's unique id (never
   reused, unlike a pid) in a ring of 223 and answers from it. a forked child is not in the ring. */
#define SBX_RING 223

static int sbx_syscall(void *p, int call, u64 arg)
{
	unsigned char *volatile base = (unsigned char *)SBXBASE;
	u64 *ring = (u64 *)(base + 0x1900);
	u64 (*uid)(void *) = (u64(*)(void *))PROC_UNIQUEID;
	if (call == 0 || call == 1 || call == 30) {
		u64 n = ring[0];
		ring[1 + n % SBX_RING] = uid(p);
		ring[0] = n + 1;
		return 0;
	}
	if (call == 2) {
		u64 a[4];
		if (((int (*)(u64, void *, unsigned long))COPYIN)(arg, a, sizeof(a)))
			return 14;
		if (a[2] || a[3])
			return 0;
		void *t = p;
		if ((int)a[1] != ((int (*)(void *))PROC_PID)(p)) {
			t = ((void *(*)(int))PROC_FIND)((int)a[1]);
			if (!t)
				return 3;
		}
		u64 id = uid(t), one = 1;
		if (t != p)
			((void (*)(void *))PROC_RELE)(t);
		for (int i = 1; i <= SBX_RING; i++)
			if (ring[i] == id)
				return ((int (*)(const void *, u64, unsigned long))COPYOUT)(&one, a[0], 8);
		return 0;
	}
	if (call == 5) {
		u64 a[7];
		if (((int (*)(u64, void *, unsigned long))COPYIN)(arg, a, sizeof(a)))
			return 14;
		return ((int (*)(const void *, u64, unsigned long))COPYOUT)(tok, a[4], sizeof(tok));
	}
	return call == 4 ? 22 : 0;
}

/* libxpc asks AMFI (call 0x66) whether a peer's audit token satisfies a lightweight code requirement, and aborts
   when the call fails without filling in a result code (Dock does this at startup). there is no AMFI here, so the
   stand-in answers every such query with "matches". the other AMFI calls keep failing with ENOPOLICY as before. */
static const char an[] __attribute__((section(".text"))) = "AMFI";
static const char afn[] __attribute__((section(".text"))) = "AMFI stand-in";

static int amfi_syscall(void *p, int call, u64 arg)
{
	(void)p;
	if (call != 0x66)
		return 103;
	u64 a[8];
	if (((int (*)(u64, void *, unsigned long))COPYIN)(arg, a, sizeof(a)))
		return 14;
	if ((u32)a[7] < 8)
		return 22;
	u64 res = 0;
	return ((int (*)(const void *, u64, unsigned long))COPYOUT)(&res, a[6], 8);
}

/* vnode_check_signature (ops+0x980): AMFI marks binaries from the trust cache as platform binaries with
   validation category "platform". many Apple programs check that about themselves or their peers (SecurityAgent,
   AppSandbox's binary identity in WallpaperAgent and other agents, which trap without it). there is no trust
   cache, so the stand-in trusts the platform field of the CodeDirectory, which Apple sets on its own binaries.
   every signed binary also gets CS_SIGNED, which AMFI sets once it has checked the signature: csops refuses the
   validation category (secinitd, so every app-sandboxed agent) and the entitlements without it. nothing verifies
   the signature, nor that Apple made it. */
static int amfi_check_signature(void *vp, void *label, int cpu, void *blob, u32 *cs_flags, u32 *signer)
{
	(void)vp;
	(void)label;
	(void)cpu;
	(void)signer;
	const unsigned char *cd = ((const unsigned char *(*)(void *))CSBLOB_GET_CODE_DIRECTORY)(blob);
	*cs_flags |= 0x20000000;
	if (cd && cd[38]) {
		*cs_flags |= 0x4000000;
		((int (*)(void *, u32))CSBLOB_SET_VALIDATION_CATEGORY)(blob, 1);
	}
	return 0;
}

static void register_sandbox(void)
{
	/* volatile: keeps the compiler from folding SBXBASE + offset into new constants the loader cannot relocate */
	unsigned char *volatile base = (unsigned char *)SBXBASE;
	unsigned char *conf = base;
	unsigned char *ops = conf + 0x60;
	*(const char **)(conf + 0x0) = nm;
	*(const char **)(conf + 0x8) = fn;
	*(void **)(conf + 0x20) = ops;
	*(void **)(ops + 0x3a8) = (void *)sbx_syscall;
	int r = ((reg_t)MAC_POLICY_REGISTER)(conf, conf + 0x50, 0);
	((int (*)(const char *, ...))KPRINTF)(fmt2, r);
	/* the Quarantine stand-in shares the sandbox ops table */
	unsigned char *q = conf + 0x1800;
	*(const char **)(q + 0x0) = qn;
	*(const char **)(q + 0x8) = qfn;
	*(void **)(q + 0x20) = ops;
	((reg_t)MAC_POLICY_REGISTER)(q, q + 0x50, 0);
	unsigned char *am = conf + 0xc00, *amops = am + 0x60;
	*(const char **)(am + 0x0) = an;
	*(const char **)(am + 0x8) = afn;
	*(void **)(am + 0x20) = amops;
	*(void **)(amops + 0x3a8) = (void *)amfi_syscall;
	*(void **)(amops + 0x980) = (void *)amfi_check_signature;
	((reg_t)MAC_POLICY_REGISTER)(am, am + 0x50, 0);
	/* sysctl node security.mac.sandbox and the string leaf sentinel (struct sysctl_oid, 0x50 bytes each) */
	unsigned char *node = conf + 0xb00, *leaf = conf + 0xb60, *kids = conf + 0xbc0;
	char *val = (char *)(conf + 0xbd0);
	for (int i = 0; i < 30; i++)
		val[i] = sentinel[i];
	val[30] = 0;
	*(void **)(kids) = 0;
	*(void **)(node + 0x00) = (void *)SYSCTL_SECURITY_MAC_CHILDREN;
	*(u64 *)(node + 0x10) = 0x80c00001ffffffffull;
	*(void **)(node + 0x18) = kids;
	*(const char **)(node + 0x28) = sn;
	*(const char **)(node + 0x38) = fmt_n;
	*(const char **)(node + 0x40) = sn;
	*(u64 *)(node + 0x48) = 1;
	*(void **)(leaf + 0x00) = kids;
	*(u64 *)(leaf + 0x10) = 0x80c00003ffffffffull;
	*(void **)(leaf + 0x18) = val;
	*(int *)(leaf + 0x20) = 0x1f;
	*(const char **)(leaf + 0x28) = sen;
	*(void **)(leaf + 0x30) = (void *)SYSCTL_HANDLE_STRING;
	*(const char **)(leaf + 0x38) = fmt_a;
	*(const char **)(leaf + 0x40) = sen;
	*(u64 *)(leaf + 0x48) = 1;
	((void (*)(void *))SYSCTL_REGISTER_OID)(node);
	((void (*)(void *))SYSCTL_REGISTER_OID)(leaf);
}

/* "Don't Steal Mac OS X" pages (SG_PROTECTED_VERSION_1: loginwindow, SystemUIServer, mds). On a Mac the DSMOS kext
   registers this hook with a key from the SMC; without it the page fault fails and the exec is killed. The pages
   past the first three of the segment are Blowfish-CBC, zero IV per 4 KiB page. The files and their signatures stay
   untouched: the kernel checks the page hashes on the encrypted bytes, as on a Mac. */
static const char fmt3[] __attribute__((section(".text"))) = "anx dsmos page hook registered\n";

static u32 be32(const unsigned char *b)
{
	return (u32)b[0] << 24 | (u32)b[1] << 16 | (u32)b[2] << 8 | b[3];
}

static void put32(unsigned char *b, u32 v)
{
	b[0] = v >> 24;
	b[1] = v >> 16;
	b[2] = v >> 8;
	b[3] = v;
}

static int dsmos_page(const void *from, void *to, unsigned long long off, void *ops)
{
	(void)off;
	(void)ops;
	const u32 *volatile tab = (const u32 *)DSMOSTAB;
	const u32 *p = tab, *s = tab + 18;
	const unsigned char *in = from;
	unsigned char *out = to;
	u32 pl = 0, pr = 0;
	for (int o = 0; o < 4096; o += 8) {
		u32 cl = be32(in + o), cr = be32(in + o + 4), l = cl, r = cr;
		for (int i = 17; i > 1; i--) {
			l ^= p[i];
			r ^= ((s[l >> 24] + s[256 + (l >> 16 & 255)]) ^ s[512 + (l >> 8 & 255)]) + s[768 + (l & 255)];
			u32 t = l;
			l = r;
			r = t;
		}
		put32(out + o, (r ^ p[0]) ^ pl);
		put32(out + o + 4, (l ^ p[1]) ^ pr);
		pl = cl;
		pr = cr;
	}
	return 0;
}

static void register_dsmos(void)
{
	const u32 *volatile tab = (const u32 *)DSMOSTAB;
	if (!tab)
		return;
	((void (*)(void *))DSMOS_PAGE_TRANSFORM_HOOK)((void *)dsmos_page);
	((int (*)(const char *, ...))KPRINTF)(fmt3);
}

static void one(const char *id)
{
	int r = ((load_t)LOAD_KEXT)(id, 0, 0, 0, 2, 0);
	((int (*)(const char *, ...))KPRINTF)(fmt, id, r);
}

void anx_loadkexts(void)
{
	register_sandbox();
	register_dsmos();
	one(k1);
	one(k2);
	one(k3);
	one(k4);
}

__asm__(
	".section .anxcave,\"ax\"\n"
	".globl anx_cave3\n"
	"anx_cave3:\n"
	"push %rdi\n push %rsi\n push %rdx\n push %rcx\n push %r8\n push %r9\n"
	"sub $8,%rsp\n"
	"call anx_loadkexts\n"
	"add $8,%rsp\n"
	"pop %r9\n pop %r8\n pop %rcx\n pop %rdx\n pop %rsi\n pop %rdi\n"
	"push %rbp\n mov %rsp,%rbp\n push %r15\n"
	"jmp *1f(%rip)\n"
	"1: .quad 0xffffff80007e0bc6\n"
	".text\n");
