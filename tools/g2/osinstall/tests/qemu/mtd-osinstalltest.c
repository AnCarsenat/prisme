// SPDX-License-Identifier: GPL-3.0-or-later
/*
 * mtd-osinstalltest: QEMU test of Pr1sme's NAND write window in the Pr1sme install kit (blocks
 * 77..4095, tools/g2/osinstall/tests). TEST IMAGE ONLY: it tries to erase, write and mark inside
 * and outside blocks 77.. and expects only the raw erase and program of good blocks 77.. to succeed;
 * tools/g2/check refuses any G2 kit that contains it.
 *
 *   mtd-osinstalltest RO_MTD WINDOW_MTD RW_MTD
 *
 * RO_MTD: the whole chip, read-only. WINDOW_MTD: blocks 77.. (the kit's writeable partition).
 * RW_MTD: blocks 72..79, writeable: only CONFIG_PR1SME_NAND_WRITE_WINDOW refuses (76 is HP's
 * firmware 2's last block, 77 the window's first). Leaves blocks 77..79 erased. Prints
 * "OSWIN: ok ..." or "OSWIN: FAIL ...", then "OSWIN: done N failed".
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

#define RW_BASE 72 /* RW_MTD's first block */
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
	for (int b = 72; b < 77; b++) {
		snprintf(what, sizeof(what), "erase of block %d (HP's boot area)", b);
		expect_err(what, erase(rw, AT(b), BLOCK), EROFS);
		snprintf(what, sizeof(what), "raw write in block %d", b);
		expect_err(what, write_page(rw, (b - RW_BASE) * PPB + 1, MTD_OPS_RAW), EROFS);
	}
	expect_err("erase of blocks 72..79 at once", erase(rw, 0, 8 * BLOCK), EROFS);
	expect_err("erase of blocks 76..77 at once", erase(rw, AT(76), 2 * BLOCK), EROFS);
	expect_ok("erase of block 78 (in the window)", erase(rw, AT(78), BLOCK));
	expect_ok("raw write in block 78", write_page(rw, (78 - RW_BASE) * PPB + 2, MTD_OPS_RAW));
	expect_err("ECC write in block 78", write_page(rw, (78 - RW_BASE) * PPB + 3, MTD_OPS_AUTO_OOB), EROFS);
	expect_err("write() in block 78", (int)pwrite(rw, (char[PAGE]){0}, PAGE, ((78 - RW_BASE) * PPB + 4) * PAGE), EROFS);
	long long ofs = AT(78);
	expect_err("bad-block mark of block 78", ioctl(rw, MEMSETBADBLOCK, &ofs), EROFS);
	ofs = AT(74);
	expect_err("bad-block mark of block 74", ioctl(rw, MEMSETBADBLOCK, &ofs), EROFS);
	struct erase_info_user lk = { .start = AT(77), .length = BLOCK };
	expect_err("lock of block 77", ioctl(rw, MEMLOCK, &lk), EROFS);
	expect_ok("erase of blocks 77..79 again", erase(rw, AT(77), 3 * BLOCK));
	printf("OSWIN: done %d failed\n", failed);
	return failed != 0;
}
