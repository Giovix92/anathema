/* dsmos IN OUT: decrypt the protected segments of a thin x86_64 Mach-O (port of tools/m27/dsmos.c without mach-o headers) */
#define OPENSSL_SUPPRESS_DEPRECATED
#include <openssl/blowfish.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
static const char KEY[] = "ourhardworkbythesewordsguardedpleasedontsteal(c)AppleComputerInc";
int main(int argc, char **argv) {
	if (argc != 3) return 2;
	FILE *f = fopen(argv[1], "rb"); if (!f) return 1;
	fseek(f, 0, SEEK_END); long n = ftell(f); fseek(f, 0, SEEK_SET);
	unsigned char *d = malloc(n); if (fread(d, 1, n, f) != (size_t)n) return 1; fclose(f);
	if (*(uint32_t *)d != 0xfeedfacf) { fprintf(stderr, "not thin 64-bit\n"); return 1; }
	BF_KEY bk; BF_set_key(&bk, 64, (const unsigned char *)KEY);
	uint32_t ncmds = *(uint32_t *)(d + 16); unsigned char *lc = d + 32; int segs = 0, pages = 0;
	for (uint32_t i = 0; i < ncmds; i++) {
		uint32_t cmd = *(uint32_t *)lc, sz = *(uint32_t *)(lc + 4);
		if (cmd == 0x19) {
			uint64_t fo = *(uint64_t *)(lc + 40), fs = *(uint64_t *)(lc + 48); uint32_t *fl = (uint32_t *)(lc + 68);
			if (*fl & 8) {
				for (uint64_t off = 0x3000; off + 4096 <= fs; off += 4096) {
					unsigned char iv[8] = {0}, out[4096];
					BF_cbc_encrypt(d + fo + off, out, 4096, &bk, iv, BF_DECRYPT);
					memcpy(d + fo + off, out, 4096); pages++;
				}
				*fl &= ~8u; segs++;
			}
		}
		lc += sz;
	}
	f = fopen(argv[2], "wb"); fwrite(d, 1, n, f); fclose(f);
	printf("dsmos: %d segment(s), %d pages\n", segs, pages); return 0;
}
