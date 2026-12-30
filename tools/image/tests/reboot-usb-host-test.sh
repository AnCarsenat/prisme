#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Host test of the kernel driver pr1sme-reboot-usb (`reboot -s`, critical path): the driver's own
# C source, taken from tools/image/external/board/common/linux/patches/0001-*.patch, compiled
# for the computer against stand-ins of the few kernel functions it calls, with the System Reset
# Controller simulated in memory. It checks every register write of every restart:
#   - "usb" (reboot -s): SRC_GPR9 = 0x20, SRC_GPR10 bit 28 set (its other bits kept), SRC_SCR
#     warm_rst_enable set; never bit 28 cleared, nothing else written;
#   - any other restart (Restart to HP OS, `reboot -h`): GPR10 bit 28 cleared, GPR9 untouched,
#     SCR warm_rst_enable set (#101); warm_reset=0: SCR untouched (Linux's cold reset);
#   - halt and power-off: nothing written;
#   - the driver refuses an SRC that is not at 0x020d8000 or too small.
# What it cannot test: the boot ROM (whether it honours the override) and the reset itself.
#
#   tools/image/tests/reboot-usb-host-test.sh     (needs cc)
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
PATCH=$ROOT/tools/image/external/board/common/linux/patches/0001-power-reset-add-pr1sme-reboot-usb.patch
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
CC=${CC:-cc}
command -v "$CC" >/dev/null || { echo "reboot-usb-host-test: no C compiler ($CC)" >&2; exit 1; }

# The driver's source: the added lines of its file in the patch.
awk '$0 == "+++ b/drivers/power/reset/pr1sme-reboot-usb.c" {on=1; getline; next}
     /^diff / {on=0} on && /^\+/ {print substr($0, 2)}' "$PATCH" > "$T/pr1sme-reboot-usb.c"
[ -s "$T/pr1sme-reboot-usb.c" ] || { echo "reboot-usb-host-test: driver source not found in the patch" >&2; exit 1; }

# The kernel headers it includes: empty; the stand-ins in one prelude.
mkdir -p "$T/inc/linux"
for h in bits init io moduleparam notifier of of_address printk reboot string; do : > "$T/inc/linux/$h.h"; done
cat > "$T/prelude.h" <<'EOP'
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <stdbool.h>
typedef uint32_t u32;
typedef uint64_t resource_size_t;
#define __iomem
#define __init
#define BIT(n) (1u << (n))
#define SYS_RESTART 1
#define SYS_HALT 2
#define SYS_POWER_OFF 3
#define NOTIFY_DONE 0
#define ENODEV 19
#define ENOMEM 12
struct notifier_block { int (*notifier_call)(struct notifier_block *, unsigned long, void *); };
struct device_node { int dummy; };
struct resource { resource_size_t start, end; };
static inline resource_size_t resource_size(const struct resource *r) { return r->end - r->start + 1; }
#define module_param(name, type, perm)
#define MODULE_PARM_DESC(name, text)
#define device_initcall(fn) int (*test_initcall)(void) = fn
#define pr_emerg(...) printf(__VA_ARGS__)
#define pr_info(...) printf(__VA_ARGS__)
#define pr_err(...) printf(__VA_ARGS__)
/* The SRC in memory; every write logged. */
extern u32 sim_src[0x48 / 4];
extern int sim_writes;
extern u32 sim_log[64][2];
static inline u32 readl(const volatile void *a) { return *(const volatile u32 *)a; }
static inline void writel(u32 v, volatile void *a)
{
	sim_log[sim_writes][0] = (u32)((volatile char *)a - (volatile char *)sim_src);
	sim_log[sim_writes][1] = v;
	sim_writes++;
	*(volatile u32 *)a = v;
}
extern int of_machine_is_compatible(const char *c);
extern struct device_node *of_find_compatible_node(struct device_node *f, const char *t, const char *c);
extern int of_address_to_resource(struct device_node *n, int i, struct resource *r);
extern void __iomem *of_iomap(struct device_node *n, int i);
static inline void of_node_put(struct device_node *n) { (void)n; }
static inline void iounmap(void __iomem *a) { (void)a; }
extern int register_reboot_notifier(struct notifier_block *nb);
#define NULL ((void *)0)
EOP

cat > "$T/test.c" <<'EOT'
#include "pr1sme-reboot-usb.c"
u32 sim_src[0x48 / 4];
int sim_writes;
u32 sim_log[64][2];
static struct device_node node;
static struct resource sim_res = { 0x020d8000, 0x020d8000 + 0x4000 - 1 };
static struct notifier_block *registered;
int of_machine_is_compatible(const char *c) { return !strcmp(c, "fsl,imx6ull"); }
struct device_node *of_find_compatible_node(struct device_node *f, const char *t, const char *c)
{ (void)f; (void)t; return strcmp(c, "fsl,imx6ul-src") ? NULL : &node; }
int of_address_to_resource(struct device_node *n, int i, struct resource *r) { (void)n; (void)i; *r = sim_res; return 0; }
void __iomem *of_iomap(struct device_node *n, int i) { (void)n; (void)i; return sim_src; }
int register_reboot_notifier(struct notifier_block *nb) { registered = nb; return 0; }

static int failures;
#define CHECK(cond, ...) do { if (cond) { printf("  ok    " __VA_ARGS__); printf("\n"); } \
	else { printf("  FAIL  " __VA_ARGS__); printf("\n"); failures++; } } while (0)
#define GPR9 (0x40 / 4)
#define GPR10 (0x44 / 4)
#define SCR 0
/* Linux's SRC_SCR after imx_src_init() (warm_rst_enable cleared), GPR10 with other bits set. */
static void reset_sim(u32 gpr9, u32 gpr10)
{
	memset(sim_src, 0, sizeof(sim_src));
	sim_src[SCR] = 0x00000520;
	sim_src[GPR9] = gpr9;
	sim_src[GPR10] = gpr10;
	sim_writes = 0;
}
static int written(u32 off)
{
	for (int i = 0; i < sim_writes; i++)
		if (sim_log[i][0] == off)
			return 1;
	return 0;
}
static int only_written(const u32 *offs, int n)
{
	for (int i = 0; i < sim_writes; i++) {
		int ok = 0;
		for (int k = 0; k < n; k++)
			ok |= sim_log[i][0] == offs[k];
		if (!ok)
			return 0;
	}
	return 1;
}

int main(void)
{
	static const u32 src_regs[] = { 0x00, 0x40, 0x44 };
	static const u32 gpr10_scr[] = { 0x00, 0x44 };

	CHECK(test_initcall() == 0 && registered, "the driver finds the SRC at 0x020d8000 and registers its reboot notifier");

	/* reboot -s */
	reset_sim(0, 0x00000004);
	registered->notifier_call(registered, SYS_RESTART, "usb");
	CHECK(sim_src[GPR9] == 0x20, "\"usb\" (reboot -s): SRC_GPR9 = 0x20 (got %#x)", sim_src[GPR9]);
	CHECK(sim_src[GPR10] == (0x10000004), "\"usb\": SRC_GPR10 bit 28 set, its other bits kept (got %#010x)", sim_src[GPR10]);
	CHECK(sim_src[SCR] == 0x521, "\"usb\": SRC_SCR warm_rst_enable set, the rest kept (got %#x)", sim_src[SCR]);
	CHECK(only_written(src_regs, 3), "\"usb\": only SRC_SCR, SRC_GPR9 and SRC_GPR10 written (%d writes)", sim_writes);
	/* reboot -s after an earlier USB loading mode (bit 28 already set, as Linux finds it after
	 * the loader's own USB loading mode): still set. */
	reset_sim(0x20, 0x10000000);
	registered->notifier_call(registered, SYS_RESTART, "usb");
	CHECK(sim_src[GPR10] & BIT(28) && sim_src[GPR9] == 0x20 && sim_src[SCR] & 1,
	      "\"usb\" with bit 28 already set (RAM boot from the loader's USB loading mode): kept, never cleared");

	/* Restart to HP OS / reboot -h: no command, or another one. */
	const char *others[] = { NULL, "", "usbx", "hp", "USB" };
	for (unsigned k = 0; k < sizeof(others) / sizeof(others[0]); k++) {
		reset_sim(0x20, 0x10000004);
		registered->notifier_call(registered, SYS_RESTART, (void *)others[k]);
		CHECK(!(sim_src[GPR10] & BIT(28)) && sim_src[GPR10] == 4 && sim_src[GPR9] == 0x20 && !written(0x40) &&
		      sim_src[SCR] == 0x521 && only_written(gpr10_scr, 2),
		      "restart with command %s%s%s: GPR10 bit 28 cleared (others kept), GPR9 untouched, SCR warm (#101)",
		      others[k] ? "\"" : "", others[k] ? others[k] : "NULL", others[k] ? "\"" : "");
	}
	/* Nothing to clear: only SCR. */
	reset_sim(0, 0);
	registered->notifier_call(registered, SYS_RESTART, NULL);
	CHECK(sim_writes == 1 && sim_log[0][0] == 0 && sim_src[SCR] == 0x521, "plain restart, no override set: only SRC_SCR warm_rst_enable");

	/* warm_reset=0: Linux's cold reset kept, the override still set or cleared. */
	warm_reset = false;
	reset_sim(0, 0);
	registered->notifier_call(registered, SYS_RESTART, "usb");
	CHECK(sim_src[SCR] == 0x520 && sim_src[GPR9] == 0x20 && sim_src[GPR10] == BIT(28), "warm_reset=0, \"usb\": the override set, SRC_SCR untouched");
	reset_sim(0x20, BIT(28));
	registered->notifier_call(registered, SYS_RESTART, NULL);
	CHECK(sim_src[SCR] == 0x520 && sim_src[GPR10] == 0, "warm_reset=0, plain restart: bit 28 cleared, SRC_SCR untouched");
	warm_reset = true;

	/* Halt, power-off: nothing. */
	unsigned long acts[] = { SYS_HALT, SYS_POWER_OFF };
	for (int k = 0; k < 2; k++) {
		reset_sim(0x20, BIT(28));
		registered->notifier_call(registered, acts[k], "usb");
		CHECK(sim_writes == 0, "%s: nothing written", k ? "power-off" : "halt");
	}

	/* An SRC elsewhere, or too small: refused. */
	registered = NULL;
	sim_res.start = 0x020d0000; sim_res.end = 0x020d3fff;
	CHECK(test_initcall() == -ENODEV && !registered, "an SRC at another address: refused, no notifier");
	sim_res.start = 0x020d8000; sim_res.end = 0x020d8000 + 0x44 - 1;
	CHECK(test_initcall() == -ENODEV && !registered, "an SRC too small to hold GPR10: refused");

	printf(failures ? "reboot-usb host test: %d FAILED\n" : "reboot-usb host test: all passed%.0d\n", failures);
	return failures != 0;
}
EOT
"$CC" -std=gnu11 -Wall -Wextra -Werror -Wno-unused-parameter -I"$T/inc" -include "$T/prelude.h" -o "$T/test" "$T/test.c"
"$T/test"
