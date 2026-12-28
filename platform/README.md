# platform/ — G2 hardware support

DRAM init, NAND, display, keyboard, touch, and power/suspend for the i.MX6ULL (ADR-0003,
ARCHITECTURE "platform hardware support"). Mostly adapted from existing G2 U-Boot/Linux work and
mainline i.MX6ULL support. **Critical path** — human-reviewed (brick/drain risk).

| | |
|---|---|
| [`g2-loader/`](g2-loader/README.md) | the NAND chain-loader (phase 4a): started by the boot ROM from blocks 0..3, starts HP's bootloader as the ROM would, or the USB loading mode when 2 (or 3) is held |
| [`nand/g2-write-window/`](nand/g2-write-window/README.md) | the kernel's NAND write windows of the restore kit (block 3) and the install kit (blocks 0..3) |
