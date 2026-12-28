# tools/g2/facts — read-only hardware facts for phase 4b

`facts.sh --label NAME` RAM-boots the normal kit, stops U-Boot at its prompt and sends only U-Boot's
memory display commands (`md.l`, `md.w`, listed in `facts.py`): reset status, boot-mode registers,
SNVS, watchdog reset reason, KPP, clock gates, on-chip RAM (the loader's breadcrumb at
`0x00918000`). Nothing is written. The procedure (H1..H7 of `docs/pr1sme/install-design.md` §8.2)
and the labels: [`docs/GUIDE.md`](../../../docs/GUIDE.md#phase-4b-facts-read-only).
