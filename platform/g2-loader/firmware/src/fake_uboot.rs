//! TEST ONLY: the stand-in for U-Boot in the QEMU test of Pr1sme's boot from the NAND
//! (`tools/g2/osinstall/tests/qemu-osboot-test.sh`). Linked at U-Boot's entry (0x87800000). It
//! reports on UART1 the CPU state it was entered in (CPSR, SCTLR, r0..r3) and the hand-over words
//! in SRC_GPR7/GPR8, then waits (the test then reads what the menu loaded into DRAM).

#![no_std]
#![no_main]

use core::arch::global_asm;
use core::ptr::{read_volatile, write_volatile};

global_asm!(
    ".section .text._start",
    ".global _start",
    "_start:",
    "    ldr   sp, =__stack_top",
    "    mrs   r4, cpsr",
    "    mrc   p15, 0, r5, c1, c0, 0",
    "    orr   r6, r0, r1",
    "    orr   r6, r6, r2",
    "    orr   r6, r6, r3",
    "    mov   r0, r4",
    "    mov   r1, r5",
    "    mov   r2, r6",
    "    bl    fake_main",
    "1:  b     1b",
);

const UART1: usize = 0x0202_0000;

fn put(b: u8) {
    // SAFETY: QEMU's UART1.
    unsafe { write_volatile((UART1 + 0x40) as *mut u32, u32::from(b)) }
}
fn puts(s: &str) {
    for b in s.bytes() {
        put(b);
    }
}
fn hex(v: u32) {
    for k in (0..8).rev() {
        let d = ((v >> (4 * k)) & 0xf) as u8;
        put(if d < 10 { b'0' + d } else { b'a' + d - 10 });
    }
}

#[no_mangle]
extern "C" fn fake_main(cpsr: u32, sctlr: u32, regs: u32) -> ! {
    puts("FAKE-UBOOT: entered cpsr=");
    hex(cpsr);
    puts(" sctlr=");
    hex(sctlr);
    puts(" r0-r3=");
    hex(regs);
    // SAFETY: QEMU's SRC general purpose registers 7 and 8, read only.
    let (g7, g8) = unsafe { (read_volatile(0x020D_8038 as *const u32), read_volatile(0x020D_803C as *const u32)) };
    puts(" gpr7=");
    hex(g7);
    puts(" gpr8=");
    hex(g8);
    puts("\n");
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
