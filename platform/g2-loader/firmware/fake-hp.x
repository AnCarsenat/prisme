/* TEST ONLY: the stand-in for HP's image in the QEMU test, linked where HP's entry is
 * (0x80002000; its IVT at 0x80000400, built by tools/g2/install make-test-chip). */
ENTRY(_start)
MEMORY { DRAM : ORIGIN = 0x80002000, LENGTH = 1M }
PHDRS { image PT_LOAD; }
SECTIONS {
    .text : { KEEP(*(.text._start)) *(.text .text.*) } > DRAM :image
    .rodata : { *(.rodata .rodata.*) } > DRAM :image
    .data : { *(.data .data.*) } > DRAM :image
    .bss (NOLOAD) : { *(.bss .bss.* COMMON) } > DRAM :image
    /* The stack far above the copied image (its checksum must see the bytes as copied). */
    __stack_top = 0x87000000;
    /DISCARD/ : { *(.ARM.exidx*) *(.ARM.extab*) }
}
