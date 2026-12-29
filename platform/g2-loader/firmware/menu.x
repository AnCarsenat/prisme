/*
 * Pr1sme's boot menu, the loader's second stage (phase 4b), in DRAM. An i.MX boot image like
 * HP's: stored in blocks 0..3 after the first stage, loaded by the first stage (or, for a RAM
 * test, by the ROM over USB) to MENU_BASE (prisme_g2_loader::boot::MENU_BASE), its DCD (Pr1sme's
 * DRAM set-up) run first. Image layout:
 *   0x000..0x3ff  zero
 *   0x400         IVT, 0x420 boot data, 0x42c the DCD (written by tools/g2/install)
 *   0x800         _start (the IVT's entry), code, read-only data, data
 * then .bss and the stack (not in the image), all below the framebuffer (0x8f000000).
 */
ENTRY(_start)
MEMORY { DRAM : ORIGIN = 0x8E000000, LENGTH = 0x40000 }
PHDRS { image PT_LOAD; }
SECTIONS {
    .text 0x8E000800 : { KEEP(*(.text._start)) *(.text .text.*) } > DRAM :image
    .rodata : { *(.rodata .rodata.*) } > DRAM :image
    .data : { *(.data .data.*) } > DRAM :image
    __image_end = .;
    .bss (NOLOAD) : ALIGN(4) { __bss_start = .; *(.bss .bss.* COMMON) . = ALIGN(4); __bss_end = .; } > DRAM :image
    . = ALIGN(16);
    . = . + 32K;
    __stack_top = .;
    /DISCARD/ : { *(.ARM.exidx*) *(.ARM.extab*) }
}
ASSERT(_start == 0x8E000800, "the menu image's entry must be at image offset 0x800")
ASSERT(__image_end - 0x8E000000 <= 48 * 2048, "the menu image is over its budget of 48 NAND pages")
ASSERT(__stack_top <= 0x8F000000, "the menu's stack runs into the framebuffer")
