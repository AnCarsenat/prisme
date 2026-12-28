// SPDX-License-Identifier: GPL-3.0-or-later
/*
 * mtd-installtest: QEMU test of Pr1sme's NAND write window in the install kit (blocks 0..3,
 * tools/g2/install/tests). TEST IMAGE ONLY: it tries to erase, write and mark inside and outside
 * blocks 0..3 and expects only the raw erase and program of blocks 0..3 to succeed;
 * tools/g2/check refuses any G2 kit that contains it.
 *
 *   mtd-installtest RO_MTD WINDOW_MTD RW_MTD
 *
 * RO_MTD: the whole chip, read-only (every read-back goes through it).
 * WINDOW_MTD: blocks 0..3 (the install kit's writeable partition).
 * RW_MTD: blocks 0..7, writeable: only CONFIG_PR1SME_NAND_WRITE_WINDOW refuses.
 * Leaves blocks 0..7 erased (the install test then writes blocks 0..3 from a synthetic backup).
 * Prints "INSTWIN: ok ..." or "INSTWIN: FAIL ..." per check, then "INSTWIN: done N failed".
 */
#include <errno.h>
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
		printf("INSTWIN: ok %s refused (%s)\n", what, strerror(errno));
	} else {
		printf("INSTWIN: FAIL %s: ret %d, errno %d (%s), want %s\n", what, ret, ret < 0 ? errno : 0,
		       ret < 0 ? strerror(errno) : "no error", strerror(want_errno));
		failed++;
	}
}

static void expect_ok(const char *what, int ret)
{
	if (ret >= 0) {
		printf("INSTWIN: ok %s allowed\n", what);
	} else {
		printf("INSTWIN: FAIL %s: %s\n", what, strerror(errno));
		failed++;
	}
}

static void check(const char *what, int cond)
{
	if (cond) {
		printf("INSTWIN: ok %s\n", what);
	} else {
		printf("INSTWIN: FAIL %s\n", what);
		failed++;
	}
}

static int write_raw(int fd, long long start, unsigned char *data, unsigned char *oob, int len, int mode)
{
	struct mtd_write_req wr;

	memset(&wr, 0, sizeof(wr));
	wr.start = start;
	wr.len = len;
	wr.ooblen = oob ? (len / PAGE) * OOB : 0;
	wr.usr_data = (unsigned long)data;
	wr.usr_oob = (unsigned long)oob;
	wr.mode = mode;
	return ioctl(fd, MEMWRITE, &wr);
}

static int read_raw(int fd, long long page, unsigned char *data, unsigned char *oob)
{
	struct mtd_read_req rd;

	memset(&rd, 0, sizeof(rd));
	rd.start = page * PAGE;
	rd.len = PAGE;
	rd.ooblen = OOB;
	rd.usr_data = (unsigned long)data;
	rd.usr_oob = (unsigned long)oob;
	rd.mode = MTD_OPS_RAW;
	return ioctl(fd, MEMREAD, &rd);
}

static int erased(int ro, int block)
{
	static unsigned char d[PAGE], o[OOB];
	int p, i;

	for (p = 0; p < PPB; p++) {
		if (read_raw(ro, (long long)block * PPB + p, d, o) < 0)
			return 0;
		for (i = 0; i < PAGE; i++)
			if (d[i] != 0xff)
				return 0;
		for (i = 0; i < OOB; i++)
			if (o[i] != 0xff)
				return 0;
	}
	return 1;
}

int main(int argc, char **argv)
{
	static unsigned char data[2 * PAGE], oob[2 * OOB], back[PAGE], backoob[OOB];
	char what[128];
	int ro, win, rw, b;

	if (argc != 4) {
		fprintf(stderr, "usage: mtd-installtest RO_MTD WINDOW_MTD RW_MTD\n");
		return 2;
	}
	memset(data, 0x5a, sizeof(data));
	memset(oob, 0x5a, sizeof(oob));

	expect_err("open(whole chip, read-only partition, O_RDWR)", open(argv[1], O_RDWR), EACCES);
	ro = open(argv[1], O_RDONLY);
	win = open(argv[2], O_RDWR);
	rw = open(argv[3], O_RDWR);
	if (ro < 0 || win < 0 || rw < 0) {
		printf("INSTWIN: FAIL open: %s\n", strerror(errno));
		printf("INSTWIN: done %d failed\n", failed + 1);
		return 1;
	}

	/* Outside the window (or not raw), through a writeable partition: the kernel refuses. */
	{
		struct erase_info_user e4 = { 4 * BLOCK, BLOCK }, e5 = { 5 * BLOCK, BLOCK };
		struct erase_info_user e34 = { 3 * BLOCK, 2 * BLOCK }, e07 = { 0, 8 * BLOCK }, e0 = { 0, BLOCK };
		struct mtd_oob_buf ob = { 0, OOB, oob };
		long long b0 = 0, b3 = 3 * BLOCK, b4 = 4 * BLOCK;

		expect_err("MEMERASE block 4", ioctl(rw, MEMERASE, &e4), EROFS);
		expect_err("MEMERASE block 5", ioctl(rw, MEMERASE, &e5), EROFS);
		expect_err("MEMERASE blocks 3..4", ioctl(rw, MEMERASE, &e34), EROFS);
		expect_err("MEMERASE blocks 0..7", ioctl(rw, MEMERASE, &e07), EROFS);
		expect_err("MEMWRITE raw, block 4", write_raw(rw, 4LL * BLOCK, data, oob, PAGE, MTD_OPS_RAW), EROFS);
		expect_err("MEMWRITE raw, block 7", write_raw(rw, 7LL * BLOCK, data, oob, PAGE, MTD_OPS_RAW), EROFS);
		expect_err("MEMWRITE raw spanning blocks 3..4",
			   write_raw(rw, 4LL * BLOCK - PAGE, data, oob, 2 * PAGE, MTD_OPS_RAW), EROFS);
		expect_err("MEMWRITE through ECC, block 0",
			   write_raw(rw, 0, data, oob, PAGE, MTD_OPS_PLACE_OOB), EROFS);
		expect_err("MEMWRITEOOB (spare area only), block 0", ioctl(rw, MEMWRITEOOB, &ob), EROFS);
		expect_err("write() (through ECC), block 0", (int)pwrite(rw, data, PAGE, 0), EROFS);
		expect_err("MEMSETBADBLOCK block 0", ioctl(rw, MEMSETBADBLOCK, &b0), EROFS);
		expect_err("MEMSETBADBLOCK block 3", ioctl(rw, MEMSETBADBLOCK, &b3), EROFS);
		expect_err("MEMSETBADBLOCK block 4", ioctl(rw, MEMSETBADBLOCK, &b4), EROFS);
		expect_err("MEMLOCK block 0", ioctl(rw, MEMLOCK, &e0), EROFS);
		expect_err("MEMUNLOCK block 0", ioctl(rw, MEMUNLOCK, &e0), EROFS);
		expect_err("MEMSETBADBLOCK through the window partition", ioctl(win, MEMSETBADBLOCK, &(long long){ 0 }),
			   EROFS);
		check("the last page of block 3 and block 4 still erased (the spanning write wrote nothing)",
		      read_raw(ro, 4LL * PPB - 1, back, backoob) == 0 && back[0] == 0xff && backoob[0] == 0xff &&
			      erased(ro, 4));
	}

	/* Inside the window: raw erase and program of each of blocks 0..3, both partitions. */
	for (b = 0; b < 4; b++) {
		struct erase_info_user e = { b * BLOCK, BLOCK };

		snprintf(what, sizeof(what), "MEMERASE block %d (window partition)", b);
		expect_ok(what, ioctl(win, MEMERASE, &e));
		snprintf(what, sizeof(what), "MEMWRITE raw, block %d page 1 (blocks 0..7 partition)", b);
		expect_ok(what, write_raw(rw, (long long)b * BLOCK + PAGE, data, oob, PAGE, MTD_OPS_RAW));
		snprintf(what, sizeof(what), "block %d page 1 reads back raw as written (data and spare)", b);
		check(what, read_raw(ro, (long long)b * PPB + 1, back, backoob) == 0 && !memcmp(back, data, PAGE) &&
				    !memcmp(backoob, oob, OOB));
		snprintf(what, sizeof(what), "MEMERASE block %d again (blocks 0..7 partition)", b);
		expect_ok(what, ioctl(rw, MEMERASE, &e));
	}

	/* Nothing else changed, nothing marked bad; blocks 0..3 erased again for the pipeline. */
	{
		int all = 1, bad = 0;

		for (b = 0; b < 8; b++) {
			long long o = (long long)b * BLOCK;

			if (!erased(ro, b))
				all = 0;
			if (ioctl(ro, MEMGETBADBLOCK, &o) != 0)
				bad = 1;
		}
		check("blocks 0..7 erased (4..7 never written)", all);
		check("no block marked bad", !bad);
	}
	close(ro);
	close(win);
	close(rw);
	printf("INSTWIN: done %d failed\n", failed);
	return failed ? 1 : 0;
}
