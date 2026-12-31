// SPDX-License-Identifier: GPL-3.0-or-later
/*
 * mtd-storagetest: QEMU test of Pr1sme's NAND write window in the G2 kit's storage (blocks
 * 512..4095, tools/g2/storage/tests). TEST IMAGE ONLY: tools/g2/check refuses any G2 kit that
 * contains it.
 *
 *   mtd-storagetest window RW_MTD
 *   mtd-storagetest replay MTD FILE
 *
 * window: RW_MTD is a writeable partition over blocks 504..519 (only CONFIG_PR1SME_NAND_WRITE_WINDOW
 * refuses: 511 the last block before the storage, 512 its first). It tries erases, ECC writes, raw
 * writes, OOB writes, bad-block marks and a lock inside and outside the window, and expects only
 * the erase, the ECC (data only) write and the bad-block mark of blocks 512.. to succeed. Leaves
 * block 518 marked bad. Prints "STWIN: ok ..." or "STWIN: FAIL ...", then "STWIN: done N failed".
 *
 * replay: writes FILE (an image of MTD's data, page after page, as `dd if=/dev/mtdN` read it) back
 * into MTD, an erased chip: every page that is not all 0xFF, with ECC (pwrite), skipping the blocks
 * MTD calls bad. UBI keeps nothing in the spare area, so this is the storage as it was: the
 * test's "reboot" (nandsim forgets everything when QEMU exits). Prints "STREPLAY: N pages".
 */
#include <errno.h>
#include <fcntl.h>
#include <mtd/mtd-user.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <unistd.h>

#define BLOCK (128 * 1024)
#define PAGE 2048
#define OOB 64
#define PPB (BLOCK / PAGE)
/* RW_MTD's first block in the chip. */
#define RW_FIRST 504

static int failed;

static void expect_err(const char *what, int ret, int want_errno)
{
	if (ret < 0 && errno == want_errno) {
		printf("STWIN: ok %s refused (%s)\n", what, strerror(errno));
	} else {
		printf("STWIN: FAIL %s: ret %d, errno %d (%s), want %s\n", what, ret, ret < 0 ? errno : 0,
		       ret < 0 ? strerror(errno) : "no error", strerror(want_errno));
		failed++;
	}
}

static void expect_ok(const char *what, int ret)
{
	if (ret >= 0) {
		printf("STWIN: ok %s allowed\n", what);
	} else {
		printf("STWIN: FAIL %s: %s\n", what, strerror(errno));
		failed++;
	}
}

/* Offset in RW_MTD of chip block b. */
static long long at(int b)
{
	return (long long)(b - RW_FIRST) * BLOCK;
}

static int erase(int fd, int b, int n)
{
	struct erase_info_user e = { .start = (unsigned)at(b), .length = (unsigned)n * BLOCK };

	return ioctl(fd, MEMERASE, &e);
}

static int write_mode(int fd, int b, int mode, int with_oob)
{
	static unsigned char page[PAGE], oob[OOB];
	struct mtd_write_req w = {
		.start = (unsigned long long)at(b),
		.len = PAGE,
		.ooblen = with_oob ? OOB : 0,
		.usr_data = (unsigned long)page,
		.usr_oob = with_oob ? (unsigned long)oob : 0,
		.mode = (unsigned char)mode,
	};

	memset(page, 0x5a, sizeof page);
	memset(oob, 0xa5, sizeof oob);
	return ioctl(fd, MEMWRITE, &w);
}

static int ecc_write(int fd, int b)
{
	static unsigned char page[PAGE];

	memset(page, 0x3c, sizeof page);
	return (int)pwrite(fd, page, PAGE, at(b)) == PAGE ? 0 : -1;
}

static int window(const char *dev)
{
	int fd = open(dev, O_RDWR);
	long long ofs;
	struct mtd_oob_buf oob;
	unsigned char ob[OOB];
	struct erase_info_user lock;

	if (fd < 0) {
		printf("STWIN: FAIL open %s: %s\n", dev, strerror(errno));
		return 1;
	}
	/* Outside the window: block 505, and an erase spanning 511..512. */
	expect_err("erase of block 505", erase(fd, 505, 1), EROFS);
	expect_err("erase of blocks 511..512", erase(fd, 511, 2), EROFS);
	expect_err("ECC write of block 505", ecc_write(fd, 505), EROFS);
	expect_err("raw write of block 505", write_mode(fd, 505, MTD_OPS_RAW, 1), EROFS);
	ofs = at(505);
	expect_err("bad-block mark of block 505", ioctl(fd, MEMSETBADBLOCK, &ofs), EROFS);
	/* Inside it: what UBI does works, the rest is refused. */
	expect_ok("erase of block 513", erase(fd, 513, 1));
	expect_ok("ECC write (data only) of block 513", ecc_write(fd, 513));
	expect_ok("erase of block 514", erase(fd, 514, 1));
	expect_err("raw write of block 514", write_mode(fd, 514, MTD_OPS_RAW, 1), EROFS);
	expect_err("raw write without spare of block 514", write_mode(fd, 514, MTD_OPS_RAW, 0), EROFS);
	expect_err("ECC write with spare bytes of block 514", write_mode(fd, 514, MTD_OPS_PLACE_OOB, 1), EROFS);
	expect_err("auto-OOB write of block 514", write_mode(fd, 514, MTD_OPS_AUTO_OOB, 1), EROFS);
	memset(ob, 0, sizeof ob);
	oob.start = (unsigned)at(514);
	oob.length = 8;
	oob.ptr = ob;
	expect_err("OOB-only write of block 514", ioctl(fd, MEMWRITEOOB, &oob), EROFS);
	lock.start = (unsigned)at(514);
	lock.length = BLOCK;
	expect_err("lock of block 514", ioctl(fd, MEMLOCK, &lock), EROFS);
	ofs = at(518);
	expect_ok("bad-block mark of block 518", ioctl(fd, MEMSETBADBLOCK, &ofs));
	ofs = at(518);
	if (ioctl(fd, MEMGETBADBLOCK, &ofs) == 1) {
		printf("STWIN: ok block 518 now reads bad\n");
	} else {
		printf("STWIN: FAIL block 518 does not read bad\n");
		failed++;
	}
	ofs = at(518);
	expect_err("erase of the bad block 518", erase(fd, 518, 1), EIO);
	/* Leave 513 and 514 erased, as UBI would find them. */
	erase(fd, 513, 2);
	close(fd);
	printf("STWIN: done %d failed\n", failed);
	return failed != 0;
}

static int replay(const char *dev, const char *file)
{
	int fd = open(dev, O_RDWR);
	FILE *in = fopen(file, "rb");
	static unsigned char page[PAGE];
	long long p = 0;
	int written = 0;

	if (fd < 0 || !in) {
		printf("STREPLAY: FAIL open %s or %s\n", dev, file);
		return 1;
	}
	while (fread(page, 1, PAGE, in) == PAGE) {
		long long blk = (p / PPB) * BLOCK;
		int i, ff = 1;

		for (i = 0; i < PAGE; i++) {
			if (page[i] != 0xff) {
				ff = 0;
				break;
			}
		}
		if (!ff && ioctl(fd, MEMGETBADBLOCK, &blk) == 0) {
			if (pwrite(fd, page, PAGE, p * PAGE) != PAGE) {
				printf("STREPLAY: FAIL page %lld: %s\n", p, strerror(errno));
				return 1;
			}
			written++;
		}
		p++;
	}
	printf("STREPLAY: %d pages of %lld written\n", written, p);
	close(fd);
	fclose(in);
	return 0;
}

int main(int argc, char **argv)
{
	if (argc == 3 && !strcmp(argv[1], "window"))
		return window(argv[2]);
	if (argc == 4 && !strcmp(argv[1], "replay"))
		return replay(argv[2], argv[3]);
	fprintf(stderr, "usage: mtd-storagetest window RW_MTD | replay MTD FILE\n");
	return 2;
}
