// AnathemaGA: a software IOGraphicsAccelerator2 for an unaccelerated framebuffer (QEMU -vga std), so that
// 27's IOPresentment can create a display pipe. Built with runtime vtables (RuntimeVT.h): only the vendor
// hooks below are ours. Slot numbers and hook names come from the family vtables in KDK 26B131 and Tahoe's
// Intel ICL driver (identical layouts). v1: every hook is a logging stub with the simplest plausible answer.
#include <IOKit/IOService.h>
#include <IOKit/IOUserClient.h>
#include <IOKit/IOBufferMemoryDescriptor.h>
#include <IOKit/IORangeAllocator.h>
#include <IOKit/pci/IOPCIDevice.h>
#include <IOKit/graphics/IOFramebuffer.h>
#include "RuntimeVT.h"
#include <kern/thread_call.h>
extern "C" void proc_selfname(char *buf, int size);
#include <kern/clock.h>

#define FAMILY_VT(sym, mangled) extern "C" const void *const sym[] asm(mangled);
FAMILY_VT(vt_IOGraphicsAccelerator2, "__ZTV22IOGraphicsAccelerator2")
FAMILY_VT(vt_IOAccelEventMachineFast2, "__ZTV24IOAccelEventMachineFast2")
FAMILY_VT(vt_IOAccelDisplayMachine, "__ZTV21IOAccelDisplayMachine")
FAMILY_VT(vt_IOAccelSurface, "__ZTV14IOAccelSurface")
FAMILY_VT(vt_IOAccelResource2, "__ZTV16IOAccelResource2")
FAMILY_VT(vt_IOAccelMemoryMap, "__ZTV16IOAccelMemoryMap")
FAMILY_VT(vt_IOAccelSysMemory, "__ZTV16IOAccelSysMemory")
FAMILY_VT(vt_IOAccelDisplayPipe, "__ZTV18IOAccelDisplayPipe")
FAMILY_VT(vt_IOAccel2DContext2, "__ZTV17IOAccel2DContext2")

// exported family methods called directly
extern "C" bool fam_IOAccelTask_init(void *task, void *accel, unsigned int count, IORangeAllocator **allocators)
    asm("__ZN11IOAccelTask4initEP22IOGraphicsAccelerator2jPP16IORangeAllocator");
extern "C" IOFramebuffer *fam_pipe_getFramebuffer(const void *pipe) asm("__ZNK18IOAccelDisplayPipe14getFramebufferEv");
extern "C" void *fam_tx_getPlaneIOSurface(const void *tx, unsigned plane, unsigned index)
    asm("__ZNK30IOAccelDisplayPipeTransaction217getPlaneIOSurfaceEjj");
// IOSurface (IOSurface.kext) accessors
extern "C" IOMemoryDescriptor *sfc_getMemoryDescriptor(const void *s) asm("__ZNK9IOSurface19getMemoryDescriptorEv");
extern "C" uint32_t sfc_getWidth(const void *s) asm("__ZNK9IOSurface8getWidthEv");
extern "C" uint32_t sfc_getHeight(const void *s) asm("__ZNK9IOSurface9getHeightEv");
extern "C" uint32_t sfc_getBytesPerRow(const void *s) asm("__ZNK9IOSurface14getBytesPerRowEv");
extern "C" uint32_t sfc_getPixelFormat(const void *s) asm("__ZNK9IOSurface14getPixelFormatEv");
extern "C" uint32_t sfc_getBaseOffset(const void *s) asm("__ZNK9IOSurface13getBaseOffsetEv");
extern "C" uint32_t sfc_getSurfaceID(const void *s) asm("__ZNK9IOSurface12getSurfaceIDEv");

ANA_FAMILY_CLASS(IOGraphicsAccelerator2, IOService, 0xdd8)
ANA_FAMILY_CLASS(IOAccelEventMachineFast2, OSObject, 0xd30)
ANA_FAMILY_CLASS(IOAccelDisplayMachine, OSObject, 0x178)
ANA_FAMILY_CLASS(IOAccelSurface, OSObject, 0x1338)
ANA_FAMILY_CLASS(IOAccelResource2, OSObject, 0x180)
ANA_FAMILY_CLASS(IOAccelMemoryMap, OSObject, 0x118)
ANA_FAMILY_CLASS(IOAccelSysMemory, OSObject, 0x198)
ANA_FAMILY_CLASS(IOAccelDisplayPipe, IOService, 0x318)
ANA_FAMILY_CLASS(IOAccel2DContext2, IOUserClient, 0x1100)

#define ANA_SUBCLASS(name, family)                                                                 \
	class name : public family {                                                               \
		OSDeclareDefaultStructors(name)                                                    \
	public:                                                                                    \
		void installVT();                                                                  \
	};
ANA_SUBCLASS(AnathemaGA, IOGraphicsAccelerator2)
ANA_SUBCLASS(AnaEventMachine, IOAccelEventMachineFast2)
ANA_SUBCLASS(AnaDisplayMachine, IOAccelDisplayMachine)
ANA_SUBCLASS(AnaSurface, IOAccelSurface)
ANA_SUBCLASS(AnaResource, IOAccelResource2)
ANA_SUBCLASS(AnaMemoryMap, IOAccelMemoryMap)
ANA_SUBCLASS(AnaSysMemory, IOAccelSysMemory)
ANA_SUBCLASS(AnaDisplayPipe, IOAccelDisplayPipe)
ANA_SUBCLASS(Ana2DContext, IOAccel2DContext2)

static void fb_hook_tick(thread_call_param_t, thread_call_param_t);
static thread_call_t gFbHook;
// ---- the accelerator -----------------------------------------------------------------------------
static AnaVT gaVT = {vt_IOGraphicsAccelerator2, 351};
typedef bool (*start_fn)(void *, IOService *);

static uintptr_t ga_start(void *self, uintptr_t provider, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	IOLog("anathema-ga: start on %s\n", ((IOService *)provider)->getName());
	bool ok = ((start_fn)gaVT.family[2 + 184])(self, (IOService *)provider);
	IOLog("anathema-ga: IOGraphicsAccelerator2::start -> %d, IOAccelIndex %s\n", ok,
	      ((IOService *)self)->getProperty("IOAccelIndex") ? "set" : "missing");
	if (ok) {
		// GPUWrangler pairs a GPU with its accelerator through IOAccelIndex on a registered IOAccelerator
		if (!((IOService *)self)->getProperty("IOAccelIndex"))
			((IOService *)self)->setProperty("IOAccelIndex", (unsigned long long)0, 32);
		((IOService *)self)->registerService();
		if (!gFbHook) {
			gFbHook = thread_call_allocate(fb_hook_tick, nullptr);
			thread_call_enter(gFbHook);
		}
	}
	return ok;
}

static uintptr_t ga_getStampMemory(void *self, uintptr_t outIndex, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	static IOBufferMemoryDescriptor *stamps;
	if (!stamps) {
		stamps = IOBufferMemoryDescriptor::withOptions(kIODirectionInOut | kIOMemoryKernelUserShared, 4 * 4096, 4096);
		if (stamps)
			bzero(stamps->getBytesNoCopy(), 4 * 4096);
	}
	if (outIndex)
		*(unsigned int *)outIndex = 0;
	IOLog("anathema-ga: getStampMemory -> %p\n", stamps);
	return (uintptr_t)stamps;
}

static uintptr_t ga_newTask(void *self, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	// one GPU virtual address space, like AppleParavirtGPU's task: a range allocator over 1 TiB, page 0
	// reserved. IOAccelTask::allocate takes a memory map's GPU address from it (no allocator: NULL deref).
	OSObject *t = OSMetaClass::allocClassWithName("IOAccelTask");
	IORangeAllocator *va = IORangeAllocator::withRange((1ULL << 40) - 1, 0x1000, 0x400, 0);
	if (va)
		va->allocateRange(0, 0x1000);
	bool ok = t && va && fam_IOAccelTask_init(t, self, 1, &va);
	if (va)
		va->release();
	IOLog("anathema-ga: new GPU task %p init %d\n", t, ok);
	if (!ok && t) {
		t->release();
		t = nullptr;
	}
	return (uintptr_t)t;
}

template <class T> static uintptr_t ga_new(void *, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	T *o = new T;
	IOLog("anathema-ga: new %s %p\n", o ? o->getMetaClass()->getClassName() : "?", o);
	return (uintptr_t)o;
}

typedef void *(*ga_cdp_fn)(void *, void *, unsigned int);
typedef void *(*ga_ndp_fn)(void *);
static uintptr_t ga_createDisplayPipe(void *self, uintptr_t fb, uintptr_t index, uintptr_t, uintptr_t, uintptr_t)
{
	void *pipe = ((ga_cdp_fn)gaVT.family[2 + 289])(self, (void *)fb, (unsigned int)index);
	IOLog("anathema-ga: createDisplayPipe(%s, %lu) -> %p\n", fb ? ((IOService *)fb)->getName() : "null", index, pipe);
	return (uintptr_t)pipe;
}
static uintptr_t ga_newDisplayPipe(void *self, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	void *pipe = new AnaDisplayPipe;
	IOLog("anathema-ga: newDisplayPipe -> %p\n", pipe);
	return (uintptr_t)pipe;
}
typedef IOReturn (*ga_nuc_fn)(void *, task_t, void *, UInt32, IOUserClient **);
extern "C" void fam_dp_set_user_client(void *pipe, void *uc) asm("__ZN18IOAccelDisplayPipe15set_user_clientEP29IOAccelDisplayPipeUserClient2");
static void *volatile gVBLPipe;
// diagnostics: log every selector WindowServer sends the display pipe user client and what it returns
typedef uintptr_t (*uc_ext_fn)(void *, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t);
static void *gUcVT[2 + 300];
static uc_ext_fn gUcExt;
static uintptr_t uc_externalMethod(void *self, uintptr_t sel, uintptr_t args, uintptr_t disp, uintptr_t target, uintptr_t ref)
{
	char who[32];
	proc_selfname(who, sizeof who);
	uintptr_t r;
	// set_pipe_index makes the caller the pipe's one owner if it has the display pipe entitlement. The
	// entitlement shim says yes to every process, so a notification-only client took the pipe and
	// WindowServer's presenting client got kIOReturnExclusiveAccess. Only WindowServer may own it.
	if (sel == 0 && strncmp(who, "WindowServer", 12) != 0)
		r = kIOReturnExclusiveAccess;
	else {
		r = gUcExt(self, sel, args, disp, target, ref);
		// WindowServer opens three pipe clients; the second (notifications) owns the pipe and the third, the
		// presenting one, got kIOReturnExclusiveAccess and never began a transaction. Hand ownership to the
		// newest WindowServer client.
		if (sel == 0 && (uint32_t)r == kIOReturnExclusiveAccess && gVBLPipe) {
			fam_dp_set_user_client(gVBLPipe, nullptr);
			r = gUcExt(self, sel, args, disp, target, ref);
			IOLog("anathema-uc: handed the pipe to the newest WindowServer client -> 0x%x\n", (unsigned)r);
		}
	}
	static int total, counts[32];
	uint64_t in0 = 0;
	if (args && *(uint32_t *)((char *)args + 0x28) && *(uint64_t **)((char *)args + 0x20))
		in0 = **(uint64_t **)((char *)args + 0x20);
	if (((sel < 32 && counts[sel]++ < 4) || (uint32_t)r) && total++ < 120)
		IOLog("anathema-uc: %s sel %lu in0 0x%llx -> 0x%x\n", who, sel, (unsigned long long)in0, (unsigned)r);
	return r;
}
static void uc_wrap(IOUserClient *uc)
{
	void **vt = *(void ***)uc;
	if (!gUcExt) {
		for (int i = 0; i < 2 + 300; i++)
			gUcVT[i] = vt[i - 2];
		gUcExt = (uc_ext_fn)vt[266];
		gUcVT[2 + 266] = (void *)uc_externalMethod;
	}
	*(void ***)uc = &gUcVT[2];
	IOLog("anathema-uc: wrapped %s\n", uc->getMetaClass()->getClassName());
}
static uintptr_t ga_newUserClient(void *self, uintptr_t task, uintptr_t sec, uintptr_t type, uintptr_t handler, uintptr_t)
{
	IOReturn r = ((ga_nuc_fn)gaVT.family[2 + 239])(self, (task_t)task, (void *)sec, (UInt32)type, (IOUserClient **)handler);
	if (!r && type == 4 && handler && *(IOUserClient **)handler)
		uc_wrap(*(IOUserClient **)handler);
	static int calls;
	if (calls++ < 40 || r)
		IOLog("anathema-ga: newUserClient(type %lu) -> 0x%x %s\n", type, r,
		      (!r && handler && *(IOUserClient **)handler) ? (*(IOUserClient **)handler)->getMetaClass()->getClassName() : "");
	return r;
}
// IOAccelConfig lives in the accelerator at +0xc88 (defaults from initializeConfigStructure). Byte 0x47 gates
// display pipe user clients (newUserClient type 4); the values are the ones Intel's driver sets.
static uintptr_t ga_populateAccelConfig(void *self, uintptr_t config, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	uint8_t *c = (uint8_t *)config;
	IOLog("anathema-ga: populateAccelConfig(config at self+0x%lx)\n", (unsigned long)(c - (uint8_t *)self));
	*(uint32_t *)(c + 0x38) = 0x200000;
	c[0x45] = 0;
	c[0x47] = 1;
	*(uint64_t *)(c + 0x48) = 0xf;
	return 0;
}
ANA_STUB(ga_configureDevice, "configureDevice", 1)
ANA_STUB(ga_teardownDevice, "teardownDevice", 0)
ANA_STUB(ga_newGLContext, "newGLContext", 0)
ANA_STUB(ga_newCLContext, "newCLContext", 0)
static uintptr_t ga_new2DContext(void *self, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	OSObject *c = OSMetaClass::allocClassWithName("IOAccel2DContext2");
	static int calls;
	if (calls++ < 6)
		IOLog("anathema-ga: new2DContext -> %p\n", c);
	return (uintptr_t)c;
}
ANA_STUB(ga_newVideoContext, "newVideoContext", 0)
// AppleParavirtGPU makes no IOAccelSurfaces either: without them WindowServer presents through the display pipe
ANA_STUB(ga_noSurface, "newSurface", 0)
ANA_STUB(ga_newVidMemory, "newVidMemory", 0)

void AnathemaGA::installVT()
{
	static const int slots[] = {239, 289, 329, 184, 271, 273, 307, 310, 312, 313, 314, 320, 324, 325, 326, 327, 328, 332, 333, 334, 337};
	static void *const fns[] = {(void *)ga_newUserClient, (void *)ga_createDisplayPipe, (void *)ga_newDisplayPipe, (void *)ga_start, (void *)ga_getStampMemory, (void *)ga_new<AnaEventMachine>,
		(void *)ga_newTask, (void *)ga_populateAccelConfig, (void *)ga_configureDevice, (void *)ga_teardownDevice,
		(void *)ga_newTask, (void *)ga_new<AnaDisplayMachine>, (void *)ga_newGLContext, (void *)ga_newCLContext,
		(void *)ga_new<AnaSurface>, (void *)ga_new<Ana2DContext>, (void *)ga_newVideoContext, (void *)ga_new<AnaSysMemory>,
		(void *)ga_newVidMemory, (void *)ga_new<AnaResource>, (void *)ga_new<AnaMemoryMap>};
	anaInstallVT(this, gaVT, slots, fns, sizeof(slots) / sizeof(slots[0]));
}
ANA_DEFINE_CLASS(AnathemaGA, IOGraphicsAccelerator2)

// ---- event machine: no GPU, so every command completes the moment its stamp is written ----------------
// IOAccelEventMachine2 keeps one 32-bit stamp per channel (channel count at +0x30, pointers to each stamp at
// +0x28, filled by setStampBaseAddress from getStampOffset). A GPU would write a stamp when work finishes;
// here writeStamp stores it at once, so checkGPUProgress sees everything done.
static AnaVT emVT = {vt_IOAccelEventMachineFast2, 96};
typedef bool (*em_init_fn)(void *, void *, unsigned int, int);
typedef void (*em_setbase_fn)(void *, volatile unsigned int *);

static uintptr_t em_init(void *self, uintptr_t accel, uintptr_t channels, uintptr_t arg, uintptr_t, uintptr_t)
{
	bool ok = ((em_init_fn)emVT.family[2 + 35])(self, (void *)accel, (unsigned int)channels, (int)arg);
	static IOBufferMemoryDescriptor *stampPage;
	if (ok && !stampPage) {
		stampPage = IOBufferMemoryDescriptor::withOptions(kIODirectionInOut, 16 * 4096, 4096);
		if (stampPage)
			bzero(stampPage->getBytesNoCopy(), 16 * 4096);
	}
	if (ok && stampPage) {
		void **vt = *(void ***)self;
		((em_setbase_fn)vt[38])(self, (volatile unsigned int *)stampPage->getBytesNoCopy());
	}
	IOLog("anathema-ga: em.init(channels %lu, %ld) -> %d, %d stamp channels\n", channels, (long)arg, ok,
	      *(int *)((char *)self + 0x30));
	return ok;
}

static uintptr_t em_writeStamp(void *self, uintptr_t channel, uintptr_t cmd, uintptr_t value, uintptr_t, uintptr_t)
{
	volatile unsigned int **stamps = *(volatile unsigned int ***)((char *)self + 0x28);
	int count = *(int *)((char *)self + 0x30);
	static int calls;
	if (calls++ < 4)
		IOLog("anathema-ga: em.writeStamp(%d, %lx, %lu)\n", (int)channel, cmd, value);
	if (stamps && (int)channel >= 0 && (int)channel < count && stamps[channel])
		*stamps[channel] = (unsigned int)value;
	return 0;
}
ANA_STUB(em_prepareBarrier, "em.prepareBarrier", 0)
ANA_STUB(em_completeBarrier, "em.completeBarrier", 0)
ANA_STUB(em_writeBarrierElement, "em.writeBarrierElement", 0)
void AnaEventMachine::installVT()
{
	static const int slots[] = {35, 84, 85, 86, 87};
	static void *const fns[] = {(void *)em_init, (void *)em_writeStamp, (void *)em_prepareBarrier,
		(void *)em_completeBarrier, (void *)em_writeBarrierElement};
	anaInstallVT(this, emVT, slots, fns, 5);
}
ANA_DEFINE_CLASS(AnaEventMachine, IOAccelEventMachineFast2)

// ---- display machine ------------------------------------------------------------------------------
static AnaVT dmVT = {vt_IOAccelDisplayMachine, 285};
typedef bool (*dm_found_fn)(void *, void *);
static uintptr_t dm_foundFramebuffer(void *self, uintptr_t fb, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	IOLog("anathema-ga: dm.found_framebuffer(%s) pipes %d\n", fb ? ((IOService *)fb)->getName() : "null",
	      *(int *)((char *)self + 0x108));
	bool ok = ((dm_found_fn)dmVT.family[2 + 283])(self, (void *)fb);
	IOLog("anathema-ga: dm.found_framebuffer -> %d\n", ok);
	return ok;
}
ANA_STUB(dm_modeWillChange, "dm.displayModeWillChange", 1)
ANA_STUB(dm_modeDidChange, "dm.displayModeDidChange", 1)  // bool: false panics the family
void AnaDisplayMachine::installVT()
{
	static const int slots[] = {269, 270, 283};
	static void *const fns[] = {(void *)dm_modeWillChange, (void *)dm_modeDidChange, (void *)dm_foundFramebuffer};
	anaInstallVT(this, dmVT, slots, fns, 3);
}
ANA_DEFINE_CLASS(AnaDisplayMachine, IOAccelDisplayMachine)

// ---- surface (legacy GL surfaces; WindowServer's software compositor should not need these) ----------
static AnaVT sfVT = {vt_IOAccelSurface, 328};
ANA_STUB(sf_copyFromBuffer, "sf.copyFromBuffer", kIOReturnUnsupported)
ANA_STUB(sf_copyToBuffer, "sf.copyToBuffer", kIOReturnUnsupported)
ANA_STUB(sf_submitSwapCopy, "sf.submitSwapCopy", kIOReturnSuccess)
ANA_STUB(sf_shapeSurface, "sf.shapeSurface", kIOReturnSuccess)
ANA_STUB(sf_dirtyBits, "sf.getDirtyBufferBitsFromPrivateModeBits", 0)
void AnaSurface::installVT()
{
	static const int slots[] = {300, 301, 302, 306, 307};
	static void *const fns[] = {(void *)sf_copyFromBuffer, (void *)sf_copyToBuffer, (void *)sf_submitSwapCopy,
		(void *)sf_shapeSurface, (void *)sf_dirtyBits};
	anaInstallVT(this, sfVT, slots, fns, 5);
}
ANA_DEFINE_CLASS(AnaSurface, IOAccelSurface)

// ---- resource: system memory only, no aperture, no device cache --------------------------------------
static AnaVT rsVT = {vt_IOAccelResource2, 80};
static OSObject *gRes[16];
static OSObject *gBigRes;
static unsigned gResN;
static uintptr_t rs_rebuildPagingBuffer(void *self, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t, uintptr_t)
{
	static int calls;
	if (calls++ < 8)
		IOLog("anathema-ga: rs.rebuildPagingBuffer(%lx, %lx, %lx) res %llx\n", a, b, c, (unsigned long long)self);
	OSObject *r = (OSObject *)self;
	if (c >= 0x1000 && !gBigRes) {
		r->retain();
		gBigRes = r;
	}
	for (unsigned i = 0; i < 16; i++)
		if (gRes[i] == r)
			return 0;
	r->retain();
	OSObject *old = gRes[gResN % 16];
	gRes[gResN % 16] = r;
	gResN++;
	if (old)
		old->release();
	return 0;
}
static uintptr_t rs_levelOffset(void *, uintptr_t level, uintptr_t face, uintptr_t out, uintptr_t, uintptr_t)
{
	if (out)
		*(int *)out = 0;
	return 0;
}
static uintptr_t rs_cacheBytes(void *, uintptr_t a, uintptr_t b, uintptr_t, uintptr_t, uintptr_t)
{
	if (a)
		*(uint64_t *)a = 0;
	if (b)
		*(uint64_t *)b = 0;
	return 0;
}
ANA_STUB(rs_addToAperture, "rs.addToAperture", 0)
ANA_STUB(rs_removeFromAperture, "rs.removeFromAperture", 0)
ANA_STUB(rs_apertureMD, "rs.getApertureMemoryDescriptor", 0)
void AnaResource::installVT()
{
	static const int slots[] = {58, 60, 61, 62, 63, 64, 65};
	static void *const fns[] = {(void *)rs_rebuildPagingBuffer, (void *)rs_levelOffset, (void *)rs_levelOffset,
		(void *)rs_cacheBytes, (void *)rs_addToAperture, (void *)rs_removeFromAperture, (void *)rs_apertureMD};
	anaInstallVT(this, rsVT, slots, fns, 7);
}
ANA_DEFINE_CLASS(AnaResource, IOAccelResource2)

// ---- memory map: no GPU page tables ----------------------------------------------------------------
static AnaVT mmVT = {vt_IOAccelMemoryMap, 58};
ANA_STUB(mm_commit, "mm.commitIntoGPUPageTable", 0)
ANA_STUB(mm_release, "mm.releaseFromGPUPageTable", 0)
ANA_STUB(mm_update, "mm.updateGPUPageTable", 0)
void AnaMemoryMap::installVT()
{
	static const int slots[] = {46, 47, 48};
	static void *const fns[] = {(void *)mm_commit, (void *)mm_release, (void *)mm_update};
	anaInstallVT(this, mmVT, slots, fns, 3);
}
ANA_DEFINE_CLASS(AnaMemoryMap, IOAccelMemoryMap)

// ---- system memory: the family class is abstract only in its metaclass ------------------------------
static AnaVT smVT = {vt_IOAccelSysMemory, 67};
void AnaSysMemory::installVT() { anaInstallVT(this, smVT, nullptr, nullptr, 0); }
ANA_DEFINE_CLASS(AnaSysMemory, IOAccelSysMemory)

// ---- display pipe: software scanout ------------------------------------------------------------------
// The family runs a transaction like this (IOAccelDisplayPipe::event_interrupt_gated): once the GPU events a
// transaction waits on have passed, it makes it the live transaction (+0x248), calls performTransaction to
// program the hardware, then asks isTransactionComplete and completes it. The base class answers
// unsupported / never. Here there is no hardware: performTransaction copies the transaction's plane-0
// IOSurface into the framebuffer's VRAM, and the transaction is complete as soon as that returns.
static AnaVT dpVT = {vt_IOAccelDisplayPipe, 306};

struct AnaScanout {
	IOMemoryMap *vram;
	uint8_t *base;
	uint32_t width, height, rowBytes, depthBytes;
};
static AnaScanout gScanout;

static bool dp_mapVRAM(IOFramebuffer *fb)
{
	IODisplayModeID mode = 0;
	IOIndex depth = 0;
	IOPixelInformation info;
	bzero(&info, sizeof info);
	if (fb->getCurrentDisplayMode(&mode, &depth) != kIOReturnSuccess ||
	    fb->getPixelInformation(mode, depth, kIOFBSystemAperture, &info) != kIOReturnSuccess)
		return false;
	if (info.activeWidth != gScanout.width || info.activeHeight != gScanout.height || info.bytesPerRow != gScanout.rowBytes) {
		if (gScanout.vram) {
			gScanout.vram->release();
			gScanout.vram = nullptr;
		}
	}
	if (!gScanout.vram) {
		IODeviceMemory *aperture = fb->getApertureRange(kIOFBSystemAperture);
		if (!aperture)
			return false;
		gScanout.vram = aperture->map(kIOMapWriteCombineCache);
		aperture->release();
		if (!gScanout.vram)
			return false;
		gScanout.base = (uint8_t *)gScanout.vram->getVirtualAddress();
		gScanout.width = info.activeWidth;
		gScanout.height = info.activeHeight;
		gScanout.rowBytes = info.bytesPerRow;
		gScanout.depthBytes = info.bitsPerPixel / 8;
		IOLog("anathema-dp: scanout %ux%u, %u bytes/row, %u bpp, vram %p (%llu bytes)\n", gScanout.width,
		      gScanout.height, gScanout.rowBytes, (unsigned)info.bitsPerPixel, gScanout.base,
		      (unsigned long long)gScanout.vram->getLength());
	}
	return gScanout.base != nullptr;
}

static int gTxSeen;
static uintptr_t dp_performTransaction(void *self, uintptr_t tx, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	static int calls;
	bool log = calls++ < 6;
	gTxSeen = 1;
	IOFramebuffer *fb = fam_pipe_getFramebuffer(self);
	void *sfc = fam_tx_getPlaneIOSurface((void *)tx, 0, 0);
	if (!fb || !sfc) {
		if (log)
			IOLog("anathema-dp: transaction %d: fb %p surface %p, nothing to show\n", calls, fb, sfc);
		return kIOReturnSuccess;
	}
	if (!dp_mapVRAM(fb)) {
		if (log)
			IOLog("anathema-dp: transaction %d: no VRAM mapping\n", calls);
		return kIOReturnSuccess;
	}
	IOMemoryDescriptor *md = sfc_getMemoryDescriptor(sfc);
	uint32_t w = sfc_getWidth(sfc), h = sfc_getHeight(sfc), bpr = sfc_getBytesPerRow(sfc), off = sfc_getBaseOffset(sfc);
	if (log)
		IOLog("anathema-dp: transaction %d: surface %u %ux%u bpr %u fmt %08x off %u md %p\n", calls,
		      sfc_getSurfaceID(sfc), w, h, bpr, sfc_getPixelFormat(sfc), off, md);
	if (!md)
		return kIOReturnSuccess;
	IOMemoryMap *map = md->map();
	if (!map)
		return kIOReturnSuccess;
	const uint8_t *src = (const uint8_t *)map->getVirtualAddress() + off;
	uint64_t srcLen = map->getLength();
	uint32_t rows = h < gScanout.height ? h : gScanout.height;
	uint32_t cols = (w < gScanout.width ? w : gScanout.width) * gScanout.depthBytes;
	if (cols > bpr)
		cols = bpr;
	for (uint32_t y = 0; y < rows; y++) {
		if (off + (uint64_t)y * bpr + cols > srcLen)
			break;
		memcpy(gScanout.base + (size_t)y * gScanout.rowBytes, src + (size_t)y * bpr, cols);
	}
	map->release();
	return kIOReturnSuccess;
}
static uintptr_t dp_isTransactionComplete(void *, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t) { return 1; }
typedef uintptr_t (*dp_tx_fn)(void *, uintptr_t);
static uintptr_t dp_validateTransaction(void *self, uintptr_t tx, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	uintptr_t r = ((dp_tx_fn)dpVT.family[2 + 276])(self, tx);
	static int calls;
	if (calls++ < 6)
		IOLog("anathema-dp: validateTransaction(%p) surface %p -> 0x%lx\n", (void *)tx,
		      tx ? fam_tx_getPlaneIOSurface((void *)tx, 0, 0) : nullptr, r);
	return r;
}
static uintptr_t dp_submitTransaction(void *self, uintptr_t tx, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	uintptr_t r = ((dp_tx_fn)dpVT.family[2 + 279])(self, tx);
	static int calls;
	if (calls++ < 6)
		IOLog("anathema-dp: submitTransaction(%p) -> 0x%lx\n", (void *)tx, r);
	return r;
}
static uintptr_t dp_beginTransaction(void *self, uintptr_t ev, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	static int calls;
	if (calls++ < 6)
		IOLog("anathema-dp: beginTransaction(%p)\n", (void *)ev);
	return ((dp_tx_fn)dpVT.family[2 + 283])(self, ev);
}
// A GPU's VBL interrupt handler calls IOAccelDisplayPipe::signalVBLInterrupt every refresh: it runs queued
// transactions (when the transaction interrupt is enabled) and wakes VBL waiters through the pipe's interrupt
// event source. There is no interrupt here, so a 60 Hz thread call stands in for it, starting a few seconds
// after the pipe is created so init has finished.
extern "C" void fam_dp_signalVBL(void *pipe, void *arg) asm("__ZN18IOAccelDisplayPipe18signalVBLInterruptEPv");
extern "C" bool sfc_tryRetain(const void *s) asm("__ZNK9IOSurface9tryRetainEv");
static IOService *gSurfRoot;
static uint32_t gBlitID;
static int gListLeft, gListRounds;
__attribute__((unused)) static void dp_scanBlit()
{
	if (gTxSeen || !gVBLPipe)
		return;
	if (!gSurfRoot) {
		OSDictionary *m = IOService::serviceMatching("IOSurfaceRoot");
		if (!m)
			return;
		gSurfRoot = IOService::copyMatchingService(m);
		m->release();
		if (!gSurfRoot)
			return;
		IOLog("anathema-blit: IOSurfaceRoot %p\n", gSurfRoot);
	}
	if (!gScanout.base)
		return;
	uint8_t *root = (uint8_t *)gSurfRoot;
	IOLock *lk = *(IOLock **)(root + 0x138);
	void *best = nullptr;
	uint32_t bestID = 0, count = 0, cand = 0, bestArea = 0;
	static uint32_t lastCount;
	IOLockLock(lk);
	if (*(uint32_t *)(root + 0xd8) != lastCount) {
		lastCount = *(uint32_t *)(root + 0xd8);
		if (gListRounds < 6) {
			gListRounds++;
			gListLeft = 40;
		}
	}
	void **tab = *(void ***)(root + 0xd0);
	count = *(uint32_t *)(root + 0xd8);
	for (uint32_t i = 1; tab && i < count; i++) {
		void *sf = tab[i];
		if (!sf || *(uint32_t *)((uint8_t *)sf + 0x10) != i)
			continue;
		uint32_t sw = sfc_getWidth(sf), sh = sfc_getHeight(sf);
		if (gListLeft > 0 && sw * sh >= 256 * 256) {
			gListLeft--;
			IOLog("anathema-blit: surface %u %ux%u bpr %u fmt %08x\n", i, sw, sh, sfc_getBytesPerRow(sf),
			      sfc_getPixelFormat(sf));
		}
		if (sw < 640 || sh < 400 || sw > gScanout.width * 2 || sh > gScanout.height * 2)
			continue;
		if (sfc_getBytesPerRow(sf) < sw * 4)
			continue;
		cand++;
		if (sw * sh > bestArea || (sw * sh == bestArea && i > bestID)) {
			bestArea = sw * sh;
			bestID = i;
			best = sf;
		}
	}
	if (best && !sfc_tryRetain(best))
		best = nullptr;
	IOLockUnlock(lk);
	if (!best)
		return;
	if (bestID != gBlitID) {
		gBlitID = bestID;
		IOLog("anathema-blit: showing surface %u (%u candidates of %u slots) fmt %08x bpr %u\n", bestID, cand,
		      count, sfc_getPixelFormat(best), sfc_getBytesPerRow(best));
	}
	IOMemoryDescriptor *md = sfc_getMemoryDescriptor(best);
	IOMemoryMap *map = md ? md->map() : nullptr;
	if (map) {
		uint32_t bpr = sfc_getBytesPerRow(best), off = sfc_getBaseOffset(best);
		const uint8_t *src = (const uint8_t *)map->getVirtualAddress() + off;
		uint64_t len = map->getLength();
		uint32_t bw = sfc_getWidth(best), bh = sfc_getHeight(best);
		uint32_t cols = (bw < gScanout.width ? bw : gScanout.width) * 4;
		uint32_t rows = bh < gScanout.height ? bh : gScanout.height;
		for (uint32_t y = 0; y < rows; y++) {
			if (off + (uint64_t)y * bpr + cols > len)
				break;
			memcpy(gScanout.base + (size_t)y * gScanout.rowBytes, src + (size_t)y * bpr, cols);
		}
		map->release();
	}
	((OSObject *)best)->release();
}
static void dp_resBlit()
{
	if (gTxSeen || !gScanout.base)
		return;
	static IOMemoryDescriptor *curMD;
	static IOMemoryMap *curMap;
	static int logs;
	uint64_t need = (uint64_t)gScanout.width * gScanout.height * 4;
	IOMemoryDescriptor *best = nullptr;
	unsigned bestIdx = 0;
	static int dumped;
	for (unsigned k = 0; !best && k < 17; k++) {
		uint8_t *r = (uint8_t *)(k == 0 ? gBigRes : (k - 1 < gResN ? gRes[(gResN - k) % 16] : nullptr));
		if (!r)
			continue;
		OSObject *sm = *(OSObject **)(r + 0x88);
		if (!sm)
			sm = *(OSObject **)(r + 0x80);
		if ((uintptr_t)sm < 0xffffff8000000000ULL)
			continue;
		OSObject *mo = *(OSObject **)((uint8_t *)sm + 0xd0);
		if ((uintptr_t)mo < 0xffffff8000000000ULL)
			continue;
		IOMemoryDescriptor *md = OSDynamicCast(IOMemoryDescriptor, mo);
		if (k == 0 && dumped++ < 3)
			IOLog("anathema-blit: big res type %u sysmem len %llu md %s len %llu\n", r[0x14],
			      *(unsigned long long *)((uint8_t *)sm + 0x40), mo->getMetaClass()->getClassName(),
			      md ? (unsigned long long)md->getLength() : 0ULL);
		if (md && md->getLength() >= need) {
			best = md;
			bestIdx = k;
		}
	}
	if (!best)
		return;
	if (best != curMD) {
		if (curMap)
			curMap->release();
		curMap = best->map();
		curMD = best;
		if (logs++ < 6)
			IOLog("anathema-blit: resource slot %u md %llx len %llu map %llx\n", bestIdx, (unsigned long long)best,
			      (unsigned long long)best->getLength(), (unsigned long long)curMap);
	}
	if (!curMap)
		return;
	const uint8_t *src = (const uint8_t *)curMap->getVirtualAddress();
	uint32_t cols = gScanout.width * 4;
	for (uint32_t y = 0; y < gScanout.height; y++)
		memcpy(gScanout.base + (size_t)y * gScanout.rowBytes, src + (size_t)y * cols, cols);
	static unsigned shown;
	if (shown++ % 600 == 0) {
		uint32_t sum = 0;
		for (uint32_t i = 0; i < need; i += 4096)
			sum += *(const uint32_t *)(src + i);
		IOLog("anathema-blit: frame %u checksum %08x\n", shown, sum);
	}
}
typedef IOReturn (*fb_timing_fn)(void *, IODisplayModeID, IOTimingInformation *);
static fb_timing_fn gFbTimingOrig;
static IOReturn fb_timing_hook(void *self, IODisplayModeID mode, IOTimingInformation *info)
{
	IOReturn r = gFbTimingOrig(self, mode, info);
	static int logged;
	if (info && (r == kIOReturnSuccess || mode == 100)) {
		IODetailedTimingInformationV2 *t = &info->detailedInfo.v2;
		bzero(t, sizeof(*t));
		t->pixelClock = 71000000ULL;
		t->minPixelClock = 71000000ULL;
		t->maxPixelClock = 71000000ULL;
		t->horizontalActive = 1280;
		t->horizontalBlanking = 160;
		t->horizontalSyncOffset = 48;
		t->horizontalSyncPulseWidth = 32;
		t->verticalActive = 800;
		t->verticalBlanking = 23;
		t->verticalSyncOffset = 3;
		t->verticalSyncPulseWidth = 6;
		info->flags |= kIODetailedTimingValid;
		r = kIOReturnSuccess;
		if (logged++ < 5)
			IOLog("anathema-fb: timing mode %d -> 1280x800 60Hz detailed, flags %x id %x\n", (int)mode, info->flags, info->appleTimingID);
	}
	return r;
}
static void fb_hook_tick(thread_call_param_t, thread_call_param_t)
{
	static unsigned tries;
	OSDictionary *m = IOService::serviceMatching("IONDRVFramebuffer");
	IOService *fb = m ? IOService::waitForMatchingService(m, 0) : nullptr;
	if (fb) {
		void **vt = *(void ***)fb;
		const unsigned n = 395;
		void **copy = (void **)IOMalloc((n + 2) * sizeof(void *));
		memcpy(copy, vt - 2, (n + 2) * sizeof(void *));
		gFbTimingOrig = (fb_timing_fn)vt[327];
		copy[2 + 327] = (void *)fb_timing_hook;
		*(void ***)fb = copy + 2;
		IOLog("anathema-fb: hooked timing on %s after %u tries, orig %p\n", fb->getName(), tries, (void *)gFbTimingOrig);
		fb->release();
		return;
	}
	if (tries++ < 1200) {
		uint64_t dl;
		clock_interval_to_deadline(50, 1000000, &dl);
		thread_call_enter_delayed(gFbHook, dl);
	}
}
static thread_call_t gVBL;
static void dp_vbl_tick(thread_call_param_t, thread_call_param_t)
{
	static unsigned n;
	if (gVBLPipe) {
		fam_dp_signalVBL(gVBLPipe, nullptr);
		if (!gScanout.base && n > 300 && n % 60 == 0) {
			IOFramebuffer *fb = fam_pipe_getFramebuffer(gVBLPipe);
			bool ok = fb && dp_mapVRAM(fb);
			static int fails;
			if (!ok && fails++ < 5)
				IOLog("anathema-blit: map attempt at tick %u: fb %p failed\n", n, fb);
		}
		if (0 && n % 3 == 0)
			dp_resBlit();
		if (n++ < 3)
			IOLog("anathema-dp: vbl tick %u\n", n);
	}
	uint64_t dl;
	clock_interval_to_deadline(16667, 1000, &dl);
	thread_call_enter_delayed(gVBL, dl);
}
void AnaDisplayPipe::installVT()
{
	static const int slots[] = {277, 278, 276, 279, 283};
	static void *const fns[] = {(void *)dp_performTransaction, (void *)dp_isTransactionComplete,
		(void *)dp_validateTransaction, (void *)dp_submitTransaction, (void *)dp_beginTransaction};
	anaInstallVT(this, dpVT, slots, fns, 5);
	IOLog("anathema-dp: AnaDisplayPipe %p\n", this);
	gVBLPipe = this;
	if (!gVBL) {
		gVBL = thread_call_allocate(dp_vbl_tick, nullptr);
		uint64_t dl;
		clock_interval_to_deadline(8, 1000000000, &dl);
		thread_call_enter_delayed(gVBL, dl);
	}
}
ANA_DEFINE_CLASS(AnaDisplayPipe, IOAccelDisplayPipe)

// ---- 2D context: what AppleParavirtGPU does. blitCopy (360) and blitFill (361) are the class's only pure
// virtuals; with no 2D engine they do nothing, everything else is IOAccel2DContext2's own code.
static AnaVT c2VT = {vt_IOAccel2DContext2, 368};
static uintptr_t c2_blit(void *, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t)
{
	static int calls;
	if (calls++ < 4)
		IOLog("anathema-ga: 2d blit\n");
	return 0;
}
void Ana2DContext::installVT()
{
	static const int slots[] = {360, 361};
	static void *const fns[] = {(void *)c2_blit, (void *)c2_blit};
	anaInstallVT(this, c2VT, slots, fns, 2);
}
ANA_DEFINE_CLASS(Ana2DContext, IOAccel2DContext2)
