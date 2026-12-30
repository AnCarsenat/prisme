/* TEST ONLY: the stand-in for U-Boot in the NAND boot's QEMU test, linked at U-Boot's entry
 * (0x87800000: its image loads at 0x877ff000, the entry 0x1000 into it; tools/recovery/g2-osinstall
 * make-test-kit puts these bytes there). */
ENTRY(_start)
MEMORY { DRAM : ORIGIN = 0x87800000, LENGTH = 64K }
PHDRS { image PT_LOAD; }
SECTIONS {
    .text : { KEEP(*(.text._start)) *(.text .text.*) } > DRAM :image
    .rodata : { *(.rodata .rodata.*) } > DRAM :image
    .data : { *(.data .data.*) } > DRAM :image
    .bss (NOLOAD) : { *(.bss .bss.* COMMON) } > DRAM :image
    __stack_top = 0x87A00000;
    /DISCARD/ : { *(.ARM.exidx*) *(.ARM.extab*) }
}
