//! The boot menu's MMU and caches (the menu only; the first stage never turns them on).
//!
//! Without the MMU every data access of the Cortex-A7 is non-cacheable: the menu's 28 MB load of
//! Pr1sme (software BCH over every page, SHA-256, the copy, all in DRAM) took 2 min 40 s on the
//! owner's G2 (2026-12-31). With a flat (identity) map and the caches on it is a matter of
//! seconds. The map, in 1 MiB sections:
//!
//! | Addresses | Memory type |
//! |---|---|
//! | DRAM `0x80000000..0x90000000` but the framebuffer's section | Normal, write-back write-allocate (the menu's code, data, stack, Pr1sme's parts) |
//! | the framebuffer's section (`display::FB`, `0x8F000000`) | Normal, non-cacheable (the LCDIF reads it: no cleaning needed) |
//! | the on-chip RAM `0x00900000..0x00A00000` | Normal, non-cacheable, never executed (the trail and the first stage's configuration: they must reach the RAM before a reset) |
//! | everything else | Device, never executed (the registers) |
//!
//! The NAND reader's DMA buffers are kept coherent by `hw::CachedHw` (clean before, invalidate
//! after, `prisme_g2_loader::gpmi::Regs`). Before U-Boot (`menu_jump`, in `menu_main.rs`) the MMU
//! and the data cache are turned off and the whole data cache cleaned and invalidated by set/way
//! with no memory access in between, then the instruction cache, branch predictor and TLB
//! invalidated: U-Boot starts as after a RAM boot (MMU and data cache off).

use prisme_g2_loader::display;
use prisme_g2_loader::image::{DRAM_END, DRAM_START};

/// A first-level translation table: 4096 section entries, 16 KiB aligned.
#[repr(C, align(16384))]
struct Table(core::cell::UnsafeCell<[u32; 4096]>);
// SAFETY: one core, interrupts masked; written once before the MMU is turned on, never after.
unsafe impl Sync for Table {}
static TABLE: Table = Table(core::cell::UnsafeCell::new([0; 4096]));

/// Section descriptor bits (ARMv7-A short descriptors, TEX remap off).
const SECTION: u32 = 0b10;
const B: u32 = 1 << 2;
const C: u32 = 1 << 3;
const XN: u32 = 1 << 4;
/// AP[1:0] = 0b11: read/write at every privilege level (domain 0, client).
const AP_RW: u32 = 0b11 << 10;
const TEX1: u32 = 1 << 12;

/// Normal memory, write-back write-allocate (TEX 001, C, B).
pub const NORMAL_WB: u32 = SECTION | AP_RW | TEX1 | C | B;
/// Normal memory, non-cacheable (TEX 001).
pub const NORMAL_NC: u32 = SECTION | AP_RW | TEX1;
/// Shareable device memory, never executed (TEX 000, B).
pub const DEVICE: u32 = SECTION | AP_RW | B | XN;

/// The descriptor of the section starting at `base` (the module's table).
pub fn section(base: u32) -> u32 {
    let attrs = if base >= DRAM_START && u64::from(base) < DRAM_END {
        if base == display::FB & !0xF_FFFF {
            NORMAL_NC
        } else {
            NORMAL_WB
        }
    } else if base == 0x0090_0000 {
        NORMAL_NC | XN
    } else {
        DEVICE
    };
    base | attrs
}

// The framebuffer holds one section alone with no code or stack (menu.x puts the menu below it).
const _: () = assert!(display::FB & 0xF_FFFF == 0 && display::FB_BYTES <= 0x10_0000);

extern "C" {
    /// Cleans and invalidates the whole data cache by set/way. Clean too, not only invalidate:
    /// should the ROM have left its MMU and data cache on (its serial downloader, a RAM test),
    /// the menu's image, its stack and the table just written may sit in dirty lines.
    fn menu_dcache_flush_all();
}

core::arch::global_asm!(
    ".section .text.menu_dcache_flush_all",
    ".global menu_dcache_flush_all",
    "menu_dcache_flush_all:",
    "    push  {{r4-r11, lr}}",
    "    mov   r12, #1", // DCCISW
    "    bl    menu_dcache_setway",
    "    pop   {{r4-r11, pc}}",
    "",
    // The set/way walk of every data or unified cache level up to the point of coherency (ARMv7-A
    // ARM B2.2.7's example); r12 = 0: invalidate (DCISW), else clean and invalidate (DCCISW).
    // Registers only (r0-r5, r7, r9-r11; r6, r8, r12, lr kept): menu_jump runs it with the data
    // cache already off and no stack.
    ".section .text.menu_dcache_setway",
    ".global menu_dcache_setway",
    "menu_dcache_setway:",
    "    mrc   p15, 1, r0, c0, c0, 1", // CLIDR
    "    ands  r3, r0, #0x07000000",
    "    lsr   r3, r3, #23", // LoC * 2
    "    beq   5f",
    "    mov   r10, #0",
    "1:  add   r2, r10, r10, lsr #1", // level * 3
    "    lsr   r1, r0, r2",
    "    and   r1, r1, #7", // this level's cache type
    "    cmp   r1, #2",
    "    blt   4f",                     // no data cache here
    "    mcr   p15, 2, r10, c0, c0, 0", // CSSELR
    "    isb",
    "    mrc   p15, 1, r1, c0, c0, 0", // CCSIDR
    "    and   r2, r1, #7",
    "    add   r2, r2, #4", // log2(line bytes)
    "    movw  r4, #0x3ff",
    "    ands  r4, r4, r1, lsr #3", // ways - 1
    "    clz   r5, r4",             // the way's shift
    "    movw  r7, #0x7fff",
    "    ands  r7, r7, r1, lsr #13", // sets - 1
    "2:  mov   r9, r7",
    "3:  lsl   r11, r4, r5",
    "    orr   r11, r11, r10",
    "    orr   r11, r11, r9, lsl r2",
    "    cmp   r12, #0",
    "    mcreq p15, 0, r11, c7, c6, 2",  // DCISW
    "    mcrne p15, 0, r11, c7, c14, 2", // DCCISW
    "    subs  r9, r9, #1",
    "    bge   3b",
    "    subs  r4, r4, #1",
    "    bge   2b",
    "4:  add   r10, r10, #2",
    "    cmp   r3, r10",
    "    bgt   1b",
    "5:  mov   r10, #0",
    "    mcr   p15, 2, r10, c0, c0, 0", // CSSELR back to level 1
    "    dsb",
    "    isb",
    "    bx    lr",
);

/// The flat map, then the MMU, the data cache, the instruction cache and the branch predictor on
/// (with the MMU still off at entry, as the first stage leaves it).
pub fn on() {
    // SAFETY: the table is written only here, before the MMU uses it.
    let t = unsafe { &mut *TABLE.0.get() };
    for (i, e) in t.iter_mut().enumerate() {
        *e = section((i as u32) << 20);
    }
    let ttbr = t.as_ptr() as u32;
    // SAFETY: the whole data cache cleaned to memory and invalidated first (the table, written
    // just before, then in DRAM for the table walks, which do not look in the cache), TLBs,
    // instruction cache and branch predictor invalidated; the map is the identity (also if the ROM
    // left an MMU on, whose map is the identity too), so the next fetch is the next instruction.
    unsafe {
        menu_dcache_flush_all();
        core::arch::asm!(
            "mcr p15, 0, {z}, c2, c0, 2", // TTBCR = 0: TTBR0 for everything
            "mcr p15, 0, {ttbr}, c2, c0, 0", // TTBR0: walks non-cacheable
            "mcr p15, 0, {dacr}, c3, c0, 0", // DACR: every domain client
            "mcr p15, 0, {z}, c8, c7, 0", // TLBIALL
            "mcr p15, 0, {z}, c7, c5, 0", // ICIALLU
            "mcr p15, 0, {z}, c7, c5, 6", // BPIALL
            "dsb",
            "isb",
            "mrc p15, 0, {s}, c1, c0, 0",
            "bic {s}, {s}, #(1 << 1)", // A: no alignment faults
            "bic {s}, {s}, #(3 << 28)", // TRE, AFE off: the TEX/C/B encodings above
            "orr {s}, {s}, #(1 << 0)", // M
            "orr {s}, {s}, #(1 << 2)", // C
            "orr {s}, {s}, #(1 << 11)", // Z: branch prediction
            "orr {s}, {s}, #(1 << 12)", // I
            "mcr p15, 0, {s}, c1, c0, 0",
            "isb",
            z = in(reg) 0u32,
            ttbr = in(reg) ttbr,
            dacr = in(reg) 0x5555_5555u32,
            s = out(reg) _,
            options(nostack),
        );
    }
}
