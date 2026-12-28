// SPDX-License-Identifier: GPL-3.0-or-later
/*
 * mtd-windowtest: QEMU test of Pr1sme's NAND write window (tools/g2/restore/tests). TEST IMAGE
 * ONLY: it tries to erase, write and mark inside and outside block 3 and expects only the raw
 * erase and program of block 3 to succeed; tools/g2/check refuses any G2 kit that contains it.
 *
 *   mtd-windowtest RO_MTD WINDOW_MTD RW_MTD
 *
 * RO_MTD: the whole chip, read-only (every read-back goes through it).
 * WINDOW_MTD: block 3 alone (the restore kit's writeable partition).
 * RW_MTD: blocks 0..7, writeable: only CONFIG_PR1SME_NAND_WRITE_WINDOW refuses.
 * Leaves block 3 holding the test pattern (pages 0, 1 and 63 written, the rest erased) that
 * qemu-restore-test.sh's synthetic backup holds too.
 * Prints "WINTEST: ok ..." or "WINTEST: FAIL ..." per check, then "WINTEST: done N failed".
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
		printf("WINTEST: ok %s refused (%s)\n", what, strerror(errno));
	} else {
		printf("WINTEST: FAIL %s: ret %d, errno %d (%s), want %s\n", what, ret, ret < 0 ? errno : 0,
		       ret < 0 ? strerror(errno) : "no error", strerror(want_errno));
		failed++;
	}
}

static void expect_ok(const char *what, int ret)
{
	if (ret >= 0) {
		printf("WINTEST: ok %s allowed\n", what);
	} else {
		printf("WINTEST: FAIL %s: %s\n", what, strerror(errno));
		failed++;
	}
}

/* The test pattern of page p of block 3 (the synthetic backup's block 3, too). */
static int pattern(int p, unsigned char *data, unsigned char *oob)
{
	int i;

	if (p != 0 && p != 1 && p != PPB - 1) {
		memset(data, 0xff, PAGE);
		memset(oob, 0xff, OOB);
		return 0;
	}
	for (i = 0; i < PAGE; i++)
		data[i] = (unsigned char)(i * 7 + p * 13 + 0x5a);
	for (i = 0; i < OOB; i++)
		oob[i] = (unsigned char)(i * 3 + p);
	oob[0] = 0x00; /* like HP's FCB pages: 0x00 at the marker byte */
	return 1;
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

/* Every page of `block` reads all 0xFF, data and spare, through the read-only device. */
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

static void check(const char *what, int cond)
{
	if (cond) {
		printf("WINTEST: ok %s\n", what);
	} else {
		printf("WINTEST: FAIL %s\n", what);
		failed++;
	}
}

int main(int argc, char **argv)
{
	static unsigned char data[2 * PAGE], oob[2 * OOB], back[PAGE], backoob[OOB];
	int ro, win, rw, p, same;

	if (argc != 4) {
		fprintf(stderr, "usage: mtd-windowtest RO_MTD WINDOW_MTD RW_MTD\n");
		return 2;
	}
	memset(data, 0x5a, sizeof(data));
	memset(oob, 0x5a, sizeof(oob));

	/* The whole chip cannot be opened for writing at all. */
	expect_err("open(whole chip, read-only partition, O_RDWR)", open(argv[1], O_RDWR), EACCES);
	ro = open(argv[1], O_RDONLY);
	win = open(argv[2], O_RDWR);
	rw = open(argv[3], O_RDWR);
	if (ro < 0 || win < 0 || rw < 0) {
		printf("WINTEST: FAIL open: %s\n", strerror(errno));
		printf("WINTEST: done %d failed\n", failed + 1);
		return 1;
	}

	/* Outside the window, through a writeable partition: the kernel refuses. */
	{
		struct erase_info_user e2 = { 2 * BLOCK, BLOCK }, e4 = { 4 * BLOCK, BLOCK };
		struct erase_info_user e34 = { 3 * BLOCK, 2 * BLOCK }, e0 = { 0, BLOCK };
		struct mtd_oob_buf ob = { 3 * BLOCK, OOB, oob };
		long long b2 = 2 * BLOCK, b3 = 3 * BLOCK, b4 = 4 * BLOCK;

		expect_err("MEMERASE block 2", ioctl(rw, MEMERASE, &e2), EROFS);
		expect_err("MEMERASE block 4", ioctl(rw, MEMERASE, &e4), EROFS);
		expect_err("MEMERASE blocks 3..4", ioctl(rw, MEMERASE, &e34), EROFS);
		expect_err("MEMERASE block 0", ioctl(rw, MEMERASE, &e0), EROFS);
		expect_err("MEMWRITE raw, block 2", write_raw(rw, 2LL * BLOCK, data, oob, PAGE, MTD_OPS_RAW), EROFS);
		expect_err("MEMWRITE raw, block 4", write_raw(rw, 4LL * BLOCK, data, oob, PAGE, MTD_OPS_RAW), EROFS);
		expect_err("MEMWRITE raw spanning blocks 3..4",
			   write_raw(rw, 4LL * BLOCK - PAGE, data, oob, 2 * PAGE, MTD_OPS_RAW), EROFS);
		expect_err("MEMWRITE through ECC, block 3",
			   write_raw(rw, 3LL * BLOCK, data, oob, PAGE, MTD_OPS_PLACE_OOB), EROFS);
		expect_err("MEMWRITEOOB (spare area only), block 3", ioctl(rw, MEMWRITEOOB, &ob), EROFS);
		expect_err("write() (through ECC), block 3",
			   (int)pwrite(rw, data, PAGE, 3LL * BLOCK), EROFS);
		expect_err("MEMSETBADBLOCK block 2", ioctl(rw, MEMSETBADBLOCK, &b2), EROFS);
		expect_err("MEMSETBADBLOCK block 3", ioctl(rw, MEMSETBADBLOCK, &b3), EROFS);
		expect_err("MEMSETBADBLOCK block 4", ioctl(rw, MEMSETBADBLOCK, &b4), EROFS);
		expect_err("MEMLOCK block 3", ioctl(rw, MEMLOCK, &e34), EROFS);
		expect_err("MEMUNLOCK block 3", ioctl(rw, MEMUNLOCK, &e34), EROFS);
		expect_err("MEMSETBADBLOCK through the window partition", ioctl(win, MEMSETBADBLOCK, &(long long){ 0 }),
			   EROFS);
		check("the last page of block 3 still erased (the spanning write wrote nothing)",
		      read_raw(ro, 4LL * PPB - 1, back, backoob) == 0 && back[0] == 0xff && backoob[0] == 0xff);
	}

	/* Inside the window: a raw erase and program through the blocks 0..7 partition. */
	{
		struct erase_info_user e3 = { 3 * BLOCK, BLOCK };

		expect_ok("MEMERASE block 3 (through the blocks 0..7 partition)", ioctl(rw, MEMERASE, &e3));
		expect_ok("MEMWRITE raw, block 3 page 1 (through the blocks 0..7 partition)",
			  write_raw(rw, 3LL * BLOCK + PAGE, data, oob, PAGE, MTD_OPS_RAW));
		check("block 3 page 1 reads back raw as written (data and spare)",
		      read_raw(ro, 3LL * PPB + 1, back, backoob) == 0 && !memcmp(back, data, PAGE) &&
			      !memcmp(backoob, oob, OOB));
	}

	/* The restore kit's way: the window partition, erase, then the pattern, raw. */
	{
		struct erase_info_user e = { 0, BLOCK };
		static unsigned char d[PAGE], o[OOB];

		expect_ok("MEMERASE of the window partition (block 3)", ioctl(win, MEMERASE, &e));
		check("block 3 reads erased", erased(ro, 3));
		for (p = 0; p < PPB; p++) {
			if (pattern(p, d, o) && write_raw(win, (long long)p * PAGE, d, o, PAGE, MTD_OPS_RAW) < 0) {
				printf("WINTEST: FAIL MEMWRITE raw, window page %d: %s\n", p, strerror(errno));
				failed++;
			}
		}
		same = 1;
		for (p = 0; p < PPB; p++) {
			pattern(p, d, o);
			if (read_raw(ro, 3LL * PPB + p, back, backoob) < 0 || memcmp(back, d, PAGE) ||
			    memcmp(backoob, o, OOB))
				same = 0;
		}
		check("block 3 holds the test pattern, read back raw through the read-only device", same);
	}

	/* Nothing else changed: blocks 0, 1, 2, 4..7 erased; none marked bad. */
	{
		int b, all = 1, bad = 0;

		for (b = 0; b < 8; b++) {
			long long o = (long long)b * BLOCK;

			if (b != 3 && !erased(ro, b))
				all = 0;
			if (ioctl(ro, MEMGETBADBLOCK, &o) != 0)
				bad = 1;
		}
		check("blocks 0, 1, 2 and 4..7 still erased", all);
		check("no block marked bad", !bad);
	}
	close(ro);
	close(win);
	close(rw);
	printf("WINTEST: done %d failed\n", failed);
	return failed ? 1 : 0;
}
