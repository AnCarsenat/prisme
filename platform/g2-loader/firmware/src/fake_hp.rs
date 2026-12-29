//! TEST ONLY: the stand-in for HP's boot image in the loader's QEMU test. Linked at HP's entry
//! (0x80002000). It reports on UART1 the CPU state it was entered in (CPSR, SCTLR, r0..r3) and
//! a checksum of the image the loader copied (boot data at 0x80000420: start, length), then ends
//! QEMU through semihosting.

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
    // SAFETY: the image in DRAM (its boot data), as copied by the loader.
    let (start, len) = unsafe { (read_volatile(0x8000_0420 as *const u32), read_volatile(0x8000_0424 as *const u32)) };
    let mut sum: u32 = 0;
    for i in 0..len {
        // SAFETY: inside the copied image.
        let b = unsafe { read_volatile((start + i) as usize as *const u8) };
        sum = sum.wrapping_mul(31).wrapping_add(u32::from(b));
    }
    puts("FAKE-HP: entered cpsr=");
    hex(cpsr);
    puts(" sctlr=");
    hex(sctlr);
    puts(" r0-r3=");
    hex(regs);
    puts(" len=");
    hex(len);
    puts(" sum=");
    hex(sum);
    // SRC_GPR3..8 as HP finds them (the loader's breadcrumb cleared but its record in GPR8).
    puts(" gpr3-8=");
    for k in 0..6 {
        // SAFETY: QEMU's SRC general purpose registers, read only.
        hex(unsafe { read_volatile((0x020D_8028 + 4 * k) as *const u32) });
        put(if k == 5 { b'\n' } else { b',' });
    }
    // SAFETY: semihosting SYS_EXIT, ADP_Stopped_ApplicationExit: QEMU quits with status 0.
    unsafe {
        core::arch::asm!("svc 0x123456", in("r0") 0x18, in("r1") 0x20026, options(nostack));
    }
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
