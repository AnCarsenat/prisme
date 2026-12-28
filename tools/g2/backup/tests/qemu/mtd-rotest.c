// SPDX-License-Identifier: GPL-3.0-or-later
/*
 * mtd-rotest: QEMU test of Pr1sme's read-only NAND layers (tools/g2/backup/tests). TEST
 * IMAGE ONLY: it tries to write, erase, lock and mark bad, and expects every attempt to be
 * refused; tools/g2/check refuses any G2 kit that contains it.
 *
 *   mtd-rotest RO_MTD RW_MTD
 *
 * RO_MTD: a read-only partition (layer a: it cannot even be opened for writing).
 * RW_MTD: a writeable partition: only CONFIG_PR1SME_NAND_READONLY (layer b) refuses.
 * Prints "ROTEST: ok ..." or "ROTEST: FAIL ..." per check, then "ROTEST: done N failed".
 */
#include <errno.h>
#include <fcntl.h>
#include <mtd/mtd-user.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <unistd.h>

static int failed;

static void expect(const char *what, int ret, int want_errno)
{
	if (ret < 0 && errno == want_errno) {
		printf("ROTEST: ok %s refused (%s)\n", what, strerror(errno));
	} else {
		printf("ROTEST: FAIL %s: ret %d, errno %d (%s), want %s\n", what, ret, ret < 0 ? errno : 0,
		       ret < 0 ? strerror(errno) : "no error", strerror(want_errno));
		failed++;
	}
}

int main(int argc, char **argv)
{
	static unsigned char page[2048], oob[64], back[2048];
	int fd;

	if (argc != 3) {
		fprintf(stderr, "usage: mtd-rotest RO_MTD RW_MTD\n");
		return 2;
	}
	memset(page, 0x5a, sizeof(page));
	memset(oob, 0x5a, sizeof(oob));

	/* Layer a: the read-only partition cannot be opened for writing at all. */
	expect("open(read-only partition, O_RDWR)", open(argv[1], O_RDWR), EACCES);
	fd = open(argv[1], O_RDONLY);
	if (fd >= 0) {
		struct erase_info_user e = { 0, 128 * 1024 };
		long long o = 0; /* __kernel_loff_t */

		expect("MEMERASE on a read-only descriptor", ioctl(fd, MEMERASE, &e), EPERM);
		expect("MEMSETBADBLOCK on a read-only descriptor", ioctl(fd, MEMSETBADBLOCK, &o), EPERM);
		close(fd);
	}

	/* Layer b: a writeable partition, opened for writing; the kernel refuses each write. */
	fd = open(argv[2], O_RDWR);
	if (fd < 0) {
		printf("ROTEST: FAIL open(writeable partition, O_RDWR): %s\n", strerror(errno));
		failed++;
	} else {
		struct erase_info_user e = { 0, 128 * 1024 };
		struct erase_info_user64 e64 = { 0, 128 * 1024 };
		struct mtd_oob_buf ob = { 0, sizeof(oob), oob };
		struct mtd_write_req wr = { 0 };
		long long o = 0; /* __kernel_loff_t */

		wr.start = 0;
		wr.len = sizeof(page);
		wr.ooblen = sizeof(oob);
		wr.usr_data = (unsigned long)page;
		wr.usr_oob = (unsigned long)oob;
		wr.mode = MTD_OPS_RAW;
		expect("write()", (int)write(fd, page, sizeof(page)), EROFS);
		expect("MEMERASE", ioctl(fd, MEMERASE, &e), EROFS);
		expect("MEMERASE64", ioctl(fd, MEMERASE64, &e64), EROFS);
		expect("MEMWRITEOOB", ioctl(fd, MEMWRITEOOB, &ob), EROFS);
		expect("MEMWRITE (raw, data and spare)", ioctl(fd, MEMWRITE, &wr), EROFS);
		wr.mode = MTD_OPS_PLACE_OOB;
		expect("MEMWRITE (through ECC)", ioctl(fd, MEMWRITE, &wr), EROFS);
		expect("MEMSETBADBLOCK", ioctl(fd, MEMSETBADBLOCK, &o), EROFS);
		expect("MEMLOCK", ioctl(fd, MEMLOCK, &e), EROFS);
		expect("MEMUNLOCK", ioctl(fd, MEMUNLOCK, &e), EROFS);
		if (ioctl(fd, MEMGETBADBLOCK, &o) == 0)
			printf("ROTEST: ok block 0 still not marked bad\n");
		else {
			printf("ROTEST: FAIL block 0 is marked bad\n");
			failed++;
		}
		if (pread(fd, back, sizeof(back), 0) == (ssize_t)sizeof(back) && back[0] == 0xff &&
		    !memcmp(back, back + 1, sizeof(back) - 1))
			printf("ROTEST: ok page 0 still erased (0xff): nothing was written\n");
		else {
			printf("ROTEST: FAIL page 0 changed or unreadable\n");
			failed++;
		}
		close(fd);
	}
	printf("ROTEST: done %d failed\n", failed);
	return failed ? 1 : 0;
}
