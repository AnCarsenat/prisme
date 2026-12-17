//! Bare-metal boot probe for the i.MX6UL (the HP Prime G2's SoC family).
//!
//! Sets up a stack, enables UART1, prints one line, then asks the emulator to exit through ARM
//! semihosting. `tools/emu/boot-smoke.sh` boots it on QEMU's `mcimx6ul-evk` and checks the line.
//! Emulator-only: the UART and semihosting are not how the real G2 will report (ADR-0007).

#![no_std]
#![no_main]

use core::arch::global_asm;
use core::ptr::write_volatile;

global_asm!(
    ".section .text._start",
    ".global _start",
    "_start:",
    "    ldr sp, =__stack_top",
    "    bl  main",
    "1:  wfi",
    "    b   1b",
);

/// i.MX6UL UART1 registers.
const UART1: usize = 0x0202_0000;
const UTXD: usize = UART1 + 0x40;
const UCR1: usize = UART1 + 0x80;
const UCR2: usize = UART1 + 0x84;

/// The line `boot-smoke.sh` waits for.
const BANNER: &[u8] = b"PR1SME-BOOT-OK cortex-a7\n";

fn write_reg(addr: usize, v: u32) {
    // SAFETY: fixed, documented MMIO addresses of the i.MX6UL; nothing else runs.
    unsafe { write_volatile(addr as *mut u32, v) }
}

/// ARM semihosting SYS_EXIT (0x18) with ADP_Stopped_ApplicationExit: QEMU quits with status 0.
fn exit_emulator() {
    // SAFETY: semihosting call; with QEMU's -semihosting it ends the emulation.
    unsafe {
        core::arch::asm!(
            "svc 0x123456",
            in("r0") 0x18,
            in("r1") 0x20026,
            options(nostack)
        );
    }
}

#[no_mangle]
extern "C" fn main() -> ! {
    write_reg(UCR1, 1); // UARTEN
    write_reg(UCR2, (1 << 14) | (1 << 2) | (1 << 1)); // IRTS, TXEN, RXEN
    for &b in BANNER {
        write_reg(UTXD, b as u32);
    }
    exit_emulator();
    loop {}
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
