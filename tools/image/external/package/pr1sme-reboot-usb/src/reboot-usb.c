// SPDX-License-Identifier: GPL-3.0-or-later
/*
 * reboot-usb (what `reboot` and `reboot -s` run): restart the calculator into the i.MX boot
 * ROM's USB loading mode (Serial Download, USB 15a2:0080), for the next RAM boot without a
 * BOOT_MODE1 short.
 *
 * It syncs the files, then asks the kernel for a restart with the command "usb"
 * (reboot(2) LINUX_REBOOT_CMD_RESTART2). The kernel's pr1sme-reboot-usb driver
 * (tools/image/external/board/common/linux/patches) sets the boot-mode override on that
 * command; this program writes nothing itself. Like `reboot -f`, it does not stop the
 * services first: Pr1sme runs from RAM. Root only (CAP_SYS_BOOT).
 */
#include <linux/reboot.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <unistd.h>

int main(int argc, char **argv)
{
	(void)argv;
	if (argc != 1) {
		fputs("usage: reboot-usb (or: reboot -s)\n"
		      "Restart into the boot RO's USB loading mode, for a new RAM boot.\n", stderr);
		return 2;
	}
	sync();
	syscall(SYS_reboot, LINUX_REBOOT_MAGIC1, LINUX_REBOOT_MAGIC2, LINUX_REBOOT_CMD_RESTART2, "usb");
	perror("reboot-usb: reboot(RESTART2, \"usb\")");
	return 1;
}
