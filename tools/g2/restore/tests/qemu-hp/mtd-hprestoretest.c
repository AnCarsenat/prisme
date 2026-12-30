// SPDX-License-Identifier: GPL-3.0-or-later
/*
 * mtd-hprestoretest: QEMU test of Pr1sme's NAND write window in the HP restore kit (blocks
 * 4..4095, tools/g2/restore/tests). TEST IMAGE ONLY: it tries to erase, write and mark inside and
 * outside blocks 4.. and expects only the raw erase and program of good blocks 4.. to succeed;
 * tools/g2/check refuses any G2 kit that contains it.
 *
 *   mtd-hprestoretest RO_MTD WINDOW_MTD RW_MTD BAD_BLOCK
 *
 * RO_MTD: the whole chip, read-only. WINDOW_MTD: blocks 4.. (the kit's writeable partition).
 * RW_MTD: blocks 0..7, writeable: only CONFIG_PR1SME_NAND_WRITE_WINDOW refuses.
 * BAD_BLOCK: a block Linux's table calls bad (inside the window): its erase must be refused; -1:
 * none (nandsim marks its bad blocks through the MTD layer, which the window refuses, so the test
 * image has none: the honoured table is checked in the patch text and the built kernel instead).
 * Leaves blocks 4..7 erased. Prints "HPWIN: ok ..." or "HPWIN: FAIL ...", then "HPWIN: done N failed".
 */
#include <errno.h>
#include <stdlib.h>
#include <fcntl.h>
#include <mtd/mtd-user.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <unistd.h>

/* MEMREAD (Linux 6.1) is newer than the toolchain's headers (5.10): its ABI, from mtd-abi.h. */
#ifndef MEMREAD
struct mtd_read_req_ecc_stats {
	__u32 uncorrectable_errors;
	__u32 corrected_bitflips;
	__u32 max_bitflips;
};
struct mtd_read_req {
	__u64 start;
	__u64 len;
	__u64 ooblen;
	__u64 usr_data;
	__u64 usr_oob;
	__u8 mode;
	__u8 padding[7];
	struct mtd_read_req_ecc_stats ecc_stats;
};
#define MEMREAD _IOWR('M', 26, struct mtd_read_req)
#endif

#define BLOCK (128 * 1024)
#define PAGE 2048
#define OOB 64
#define PPB (BLOCK / PAGE)

static int failed;

static void expect_err(const char *what, int ret, int want_errno)
{
	if (ret < 0 && errno == want_errno) {
		printf("HPWIN: ok %s refused (%s)\n", what, strerror(errno));
	} else {
		printf("HPWIN: FAIL %s: ret %d, errno %d (%s), want %s\n", what, ret, ret < 0 ? errno : 0,
		       ret < 0 ? strerror(errno) : "no error", strerror(want_errno));
		failed++;
	}
}

static void expect_ok(const char *what, int ret)
{
	if (ret >= 0) {
		printf("HPWIN: ok %s allowed\n", what);
	} else {
		printf("HPWIN: FAIL %s: %s\n", what, strerror(errno));
		failed++;
	}
}

static void check(const char *what, int cond)
{
	if (cond) {
		printf("HPWIN: ok %s\n", what);
	} else {
		printf("HPWIN: FAIL %s\n", what);
		failed++;
	}
}

static int erase(int fd, unsigned start, unsigned len)
{
	struct erase_info_user e = { .start = start, .length = len };
	return ioctl(fd, MEMERASE, &e);
}

static int write_page(int fd, unsigned page, unsigned char mode)
{
	static unsigned char data[PAGE], oob[OOB];
	struct mtd_write_req w;
	memset(data, 0x5a, sizeof(data));
	memset(oob, 0xff, sizeof(oob));
	memset(&w, 0, sizeof(w));
	w.start = (unsigned long long)page * PAGE;
	w.len = PAGE;
	w.ooblen = OOB;
	w.usr_data = (unsigned long)data;
	w.usr_oob = (unsigned long)oob;
	w.mode = mode;
	return ioctl(fd, MEMWRITE, &w);
}

int main(int argc, char **argv)
{
	if (argc != 5) {
		fprintf(stderr, "usage: mtd-hprestoretest RO_MTD WINDOW_MTD RW_MTD BAD_BLOCK\n");
		return 2;
	}
	int bad = atoi(argv[4]);
	check("the whole chip cannot be opened for writing", open(argv[1], O_RDWR) < 0);
	int rw = open(argv[3], O_RDWR);
	int win = open(argv[2], O_RDWR);
	if (rw < 0 || win < 0) {
		printf("HPWIN: FAIL cannot open %s or %s\n", argv[3], argv[2]);
		return 1;
	}
	char what[96];
	for (int b = 0; b < 4; b++) {
		snprintf(what, sizeof(what), "erase of block %d (an FCB block)", b);
		expect_err(what, erase(rw, b * BLOCK, BLOCK), EROFS);
		snprintf(what, sizeof(what), "raw write in block %d", b);
		expect_err(what, write_page(rw, b * PPB + 1, MTD_OPS_RAW), EROFS);
	}
	expect_err("erase of blocks 0..7 at once", erase(rw, 0, 8 * BLOCK), EROFS);
	expect_err("erase of blocks 3..4 at once", erase(rw, 3 * BLOCK, 2 * BLOCK), EROFS);
	expect_ok("erase of block 5 (in the window)", erase(rw, 5 * BLOCK, BLOCK));
	expect_ok("raw write in block 5", write_page(rw, 5 * PPB + 2, MTD_OPS_RAW));
	expect_err("ECC write in block 5", write_page(rw, 5 * PPB + 3, MTD_OPS_AUTO_OOB), EROFS);
	expect_err("write() in block 5", (int)pwrite(rw, (char[PAGE]){0}, PAGE, (5 * PPB + 4) * PAGE), EROFS);
	long long ofs = 5LL * BLOCK;
	expect_err("bad-block mark of block 5", ioctl(rw, MEMSETBADBLOCK, &ofs), EROFS);
	ofs = 1LL * BLOCK;
	expect_err("bad-block mark of block 1", ioctl(rw, MEMSETBADBLOCK, &ofs), EROFS);
	struct erase_info_user lk = { .start = 4 * BLOCK, .length = BLOCK };
	expect_err("lock of block 4", ioctl(rw, MEMLOCK, &lk), EROFS);
	expect_ok("erase of blocks 4..7 again", erase(rw, 4 * BLOCK, 4 * BLOCK));
	/* The bad block: Linux's table says bad, the kernel never erases it. */
	if (bad >= 4) {
		int r = erase(win, (bad - 4) * BLOCK, BLOCK);
		snprintf(what, sizeof(what), "erase of the bad block %d refused (ret %d)", bad, r);
		check(what, r < 0);
	} else {
		printf("HPWIN: note no bad block in this chip\n");
	}
	printf("HPWIN: done %d failed\n", failed);
	return failed != 0;
}
