# tools/g2/facts — read-only hardware facts for phase 4b

`facts.sh --label NAME` RAM-boots the normal kit, stops U-Boot at its prompt and sends only U-Boot's
memory display commands (`md.l`, `md.w`, listed in `facts.py`): reset status, boot-mode registers,
SNVS, watchdog reset reason, KPP, clock gates, on-chip RAM, the loader's breadcrumb (in
`SRC_GPR3..GPR8`; before the 4b fix it was at `0x00918000`). Nothing is written. The procedure (H1..H7 of `docs/pr1sme/install-design.md` §8.2)
and the labels: [`docs/GUIDE.md`](../../../docs/GUIDE.md#phase-4b-facts-read-only).

Which readings turn on the boot menu's `--menu-on-reset` (a plain RESET opens the menu): the
`on`, `reset` and `watchdog` logs, taken with the pad short; a bit of `SRC_SRSR`, `SNVS_HPSR` or
`SNVS_LPSR` set after every RESET and clear after On and after the watchdog reset gives the
installer's rule ([`docs/GUIDE.md`](../../../docs/GUIDE.md#phase-4b-the-boot-menu),
[`install-design.md`](../../../docs/pr1sme/install-design.md) §4.2).
