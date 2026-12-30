// SPDX-License-Identifier: GPL-3.0-or-later
/*
 * mtd-osinstalltest: QEMU test of Pr1sme's NAND write window in the Pr1sme install kit (blocks
 * 12..4095, tools/g2/osinstall/tests). TEST IMAGE ONLY: it tries to erase, write and mark inside
 * and outside blocks 12.. and expects only the raw erase and program of good blocks 12.. to succeed;
 * tools/g2/check refuses any G2 kit that contains it.
 *
 *   mtd-osinstalltest RO_MTD WINDOW_MTD RW_MTD
 *
 * RO_MTD: the whole chip, read-only. WINDOW_MTD: blocks 12.. (the kit's writeable partition).
 * RW_MTD: blocks 8..15, writeable: only CONFIG_PR1SME_NAND_WRITE_WINDOW refuses (11 the last block
 * of the loader's and the DBBT's 0..11, 12 the window's first: HP's firmware 1). Leaves page 2 of
 * block 13 programmed (a stand-in for HP's firmware, which the install must erase), 12, 14, 15
 * erased. Prints "OSWIN: ok ..." or "OSWIN: FAIL ...", then "OSWIN: done N failed".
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
		printf("OSWIN: ok %s refused (%s)\n", what, strerror(errno));
	} else {
		printf("OSWIN: FAIL %s: ret %d, errno %d (%s), want %s\n", what, ret, ret < 0 ? errno : 0,
		       ret < 0 ? strerror(errno) : "no error", strerror(want_errno));
		failed++;
	}
}

static void expect_ok(const char *what, int ret)
{
	if (ret >= 0) {
		printf("OSWIN: ok %s allowed\n", what);
	} else {
		printf("OSWIN: FAIL %s: %s\n", what, strerror(errno));
		failed++;
	}
}

static void check(const char *what, int cond)
{
	if (cond) {
		printf("OSWIN: ok %s\n", what);
	} else {
		printf("OSWIN: FAIL %s\n", what);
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

#define RW_BASE 8 /* RW_MTD's first block */
#define AT(b) ((unsigned)((b) - RW_BASE) * BLOCK)

int main(int argc, char **argv)
{
	if (argc != 4) {
		fprintf(stderr, "usage: mtd-osinstalltest RO_MTD WINDOW_MTD RW_MTD\n");
		return 2;
	}
	check("the whole chip cannot be opened for writing", open(argv[1], O_RDWR) < 0);
	int rw = open(argv[3], O_RDWR);
	if (rw < 0) {
		printf("OSWIN: FAIL cannot open %s\n", argv[3]);
		return 1;
	}
	char what[96];
	for (int b = 8; b < 12; b++) {
		snprintf(what, sizeof(what), "erase of block %d (below the window)", b);
		expect_err(what, erase(rw, AT(b), BLOCK), EROFS);
		snprintf(what, sizeof(what), "raw write in block %d", b);
		expect_err(what, write_page(rw, (b - RW_BASE) * PPB + 1, MTD_OPS_RAW), EROFS);
	}
	expect_err("erase of blocks 8..15 at once", erase(rw, 0, 8 * BLOCK), EROFS);
	expect_err("erase of blocks 11..12 at once", erase(rw, AT(11), 2 * BLOCK), EROFS);
	expect_ok("erase of blocks 12..15 (in the window)", erase(rw, AT(12), 4 * BLOCK));
	expect_ok("raw write in block 13", write_page(rw, (13 - RW_BASE) * PPB + 2, MTD_OPS_RAW));
	expect_err("ECC write in block 13", write_page(rw, (13 - RW_BASE) * PPB + 3, MTD_OPS_AUTO_OOB), EROFS);
	expect_err("write() in block 13", (int)pwrite(rw, (char[PAGE]){0}, PAGE, ((13 - RW_BASE) * PPB + 4) * PAGE), EROFS);
	long long ofs = AT(13);
	expect_err("bad-block mark of block 13", ioctl(rw, MEMSETBADBLOCK, &ofs), EROFS);
	ofs = AT(10);
	expect_err("bad-block mark of block 10", ioctl(rw, MEMSETBADBLOCK, &ofs), EROFS);
	struct erase_info_user lk = { .start = AT(12), .length = BLOCK };
	expect_err("lock of block 12", ioctl(rw, MEMLOCK, &lk), EROFS);
	printf("OSWIN: done %d failed\n", failed);
	return failed != 0;
}
