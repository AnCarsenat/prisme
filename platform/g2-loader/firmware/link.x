/*
 * Pr1sme's NAND chain-loader, first stage, in the i.MX6ULL's on-chip RAM (OCRAM,
 * 0x00900000..0x0091ffff). The boot ROM copies the image (boot data start 0x00907000, the
 * documented start of the free OCRAM area after the ROM's own) and jumps to the IVT's entry.
 * Image layout:
 *   0x000..0x3ff  zero
 *   0x400         IVT, 0x420 boot data, 0x440 the loader's configuration (128 bytes, written by
 *                 tools/g2/install, not by the linker)
 *   0x4c0         _start (the IVT's entry), code, read-only data, data
 * then .bss and the stack (not in the image). The breadcrumb is in SRC_GPR3..8, not in memory.
 *
 * The limits (install-design §9, the 4b incident: 4a's image, 9 pages, worked; 4b's, 13 pages,
 * with its stack up to 0x009117e0, hung before any of its code could be seen to run):
 *  - the image at most 9 NAND pages = 18 KiB: one unit of the ROM's NAND load (the ROM rounds a
 *    NAND image up to 18 KiB units when it checks it against its free OCRAM, NXP community note
 *    "Maximum size that SD/EMMC and NAND can load on certain i.MX chip revisions"; the G2 is an
 *    i.MX6ULL silicon 1.1, one of the revisions it names);
 *  - everything (image, .bss, stack) below 0x0090f760, where 4a's stack ended: under 0x00910000,
 *    where the ROM keeps data of its own (its DCD buffer: the HAB event log of every RAM boot
 *    names 0x00910000) and far from 0x00918000 (the ROM's MMU table, U-Boot
 *    doc/imx/common/imx6.txt).
 * The boot menu, its font and its display code are the second stage (menu.x), loaded into DRAM
 * by this one only when the menu is asked for.
 */
ENTRY(_start)
MEMORY { OCRAM : ORIGIN = 0x00907000, LENGTH = 0x8760 }
/* One loadable segment, without the ELF headers (tools/g2/install builds the image from it). */
PHDRS { image PT_LOAD; }
SECTIONS {
    .text 0x009074c0 : { KEEP(*(.text._start)) *(.text .text.*) } > OCRAM :image
    .rodata : { *(.rodata .rodata.*) } > OCRAM :image
    .data : { *(.data .data.*) } > OCRAM :image
    __image_end = .;
    .bss (NOLOAD) : ALIGN(4) { __bss_start = .; *(.bss .bss.* COMMON) . = ALIGN(4); __bss_end = .; } > OCRAM :image
    . = ALIGN(16);
    __stack_bottom = .;
    . = 0x0090f760;
    __stack_top = .;
    /DISCARD/ : { *(.ARM.exidx*) *(.ARM.extab*) }
}
ASSERT(_start == 0x009074c0, "the IVT's entry must be at image offset 0x4c0, right after the configuration block")
ASSERT(__image_end - 0x00907000 <= 9 * 2048, "the first stage is over its budget of 9 NAND pages (one 18 KiB unit of the ROM's NAND load)")
ASSERT(__stack_top - __stack_bottom >= 14K, "less than 14 KiB of stack below 0x0090f760")
ASSERT(__stack_top <= 0x0090f760, "the first stage's memory must end where 4a's did (0x0090f760)")
ASSERT(p1ld_start_end <= 0x00907700, "_start and p1ld_swap_fix must end before page 0's marker swap position (install-design 9.8)")
