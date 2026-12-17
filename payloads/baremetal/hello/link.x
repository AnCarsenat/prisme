/* i.MX6UL: DDR starts at 0x80000000 (QEMU mcimx6ul-evk loads the ELF there). */
ENTRY(_start)
MEMORY { RAM : ORIGIN = 0x80000000, LENGTH = 1M }
SECTIONS {
    .text : { KEEP(*(.text._start)) *(.text .text.*) } > RAM
    .rodata : { *(.rodata .rodata.*) } > RAM
    .data : { *(.data .data.*) } > RAM
    .bss (NOLOAD) : { *(.bss .bss.* COMMON) } > RAM
    . = ALIGN(16);
    . = . + 16K;
    __stack_top = .;
    /DISCARD/ : { *(.ARM.exidx*) *(.ARM.extab*) }
}
