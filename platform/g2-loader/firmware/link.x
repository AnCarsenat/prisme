/*
 * Pr1sme's NAND chain-loader in the i.MX6ULL's on-chip RAM (OCRAM, 0x00900000..0x0091ffff).
 * The boot ROM copies the image (boot data start 0x00907000, the documented start of the free
 * OCRAM area after the ROM's own) and jumps to the IVT's entry. Image layout:
 *   0x000..0x3ff  zero
 *   0x400         IVT, 0x420 boot data, 0x440 the loader's configuration (written by
 *                 tools/g2/install, not by the linker)
 *   0x800         _start (the IVT's entry), code, read-only data, data
 * then .bss and the stack (not in the image), and at 0x00918000 the loader's breadcrumb (below
 * the top of OCRAM, where U-Boot keeps its early stack: tools/g2/facts reads it there).
 * Budget: the image at most 32 NAND pages (64 KiB, ASSERT below and in tools/g2/install).
 */
ENTRY(_start)
MEMORY { OCRAM : ORIGIN = 0x00907000, LENGTH = 0x11000 }
/* One loadable segment, without the ELF headers (tools/g2/install builds the image from it). */
PHDRS { image PT_LOAD; }
SECTIONS {
    .text 0x00907800 : { KEEP(*(.text._start)) *(.text .text.*) } > OCRAM :image
    .rodata : { *(.rodata .rodata.*) } > OCRAM :image
    .data : { *(.data .data.*) } > OCRAM :image
    __image_end = .;
    .bss (NOLOAD) : ALIGN(4) { __bss_start = .; *(.bss .bss.* COMMON) . = ALIGN(4); __bss_end = .; } > OCRAM :image
    . = ALIGN(16);
    . = . + 16K;
    __stack_top = .;
    /DISCARD/ : { *(.ARM.exidx*) *(.ARM.extab*) }
}
ASSERT(_start == 0x00907800, "the IVT's entry must be at image offset 0x800")
ASSERT(__image_end - 0x00907000 <= 32 * 2048, "the loader image is over its budget of 32 NAND pages")
ASSERT(__stack_top <= 0x00918000, "bss and stack run into the breadcrumb")
