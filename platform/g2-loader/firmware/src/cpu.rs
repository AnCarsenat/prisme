//! The CPU's system registers the loader changes (SCTLR, VBAR), shared by both stages: the first
//! (`main.rs`) saves the ROM's values and passes them to the boot menu (`menu_main.rs`), which puts
//! them back before its resets, as the first stage does before its own.

pub fn sctlr() -> u32 {
    let v: u32;
    // SAFETY: reads the system control register.
    unsafe { core::arch::asm!("mrc p15, 0, {}, c1, c0, 0", out(reg) v, options(nomem, nostack)) };
    v
}

pub fn set_sctlr(v: u32) {
    // SAFETY: writes SCTLR: only V (bit 13, vectors at VBAR) and I (bit 12, instruction cache)
    // ever differ from the ROM's value, which is put back before HP's entry and every reset.
    unsafe { core::arch::asm!("mcr p15, 0, {}, c1, c0, 0", "isb", in(reg) v, options(nostack)) };
}

pub fn vbar() -> u32 {
    let v: u32;
    // SAFETY: reads VBAR.
    unsafe { core::arch::asm!("mrc p15, 0, {}, c12, c0, 0", out(reg) v, options(nomem, nostack)) };
    v
}

pub fn set_vbar(v: u32) {
    // SAFETY: points the exception vectors at the loader's (or back at the ROM's).
    unsafe { core::arch::asm!("mcr p15, 0, {}, c12, c0, 0", "isb", in(reg) v, options(nostack)) };
}

/// Puts SCTLR and VBAR back as the ROM left them.
pub fn rom_state(sctlr: u32, vbar: u32) {
    set_vbar(vbar);
    set_sctlr(sctlr);
}

/// Cleans the data cache over `start .. start + len` to memory (DCCMVAC, by 32-byte lines), so
/// that code just copied there is what the instruction side fetches even if the ROM left the data
/// cache on. Without a data cache, nothing to do and harmless.
pub fn clean_dcache(start: u32, len: u32) {
    let mut a = start & !31;
    while a < start.wrapping_add(len) {
        // SAFETY: a cache maintenance operation by address; no change to memory contents.
        unsafe { core::arch::asm!("mcr p15, 0, {}, c7, c10, 1", in(reg) a, options(nostack)) };
        a += 32;
    }
    // SAFETY: a barrier.
    unsafe { core::arch::asm!("dsb", options(nostack)) };
}

/// The data cache's smallest line in bytes (CTR DminLine: 64 on the Cortex-A7).
pub fn dcache_line() -> u32 {
    let ctr: u32;
    // SAFETY: reads the cache type register.
    unsafe { core::arch::asm!("mrc p15, 0, {}, c0, c0, 1", out(reg) ctr, options(nomem, nostack)) };
    4 << ((ctr >> 16) & 0xf)
}

/// Cleans and invalidates the data cache over `start .. start + len` (DCCIMVAC, to the point of
/// coherency): what was written reaches memory and no line of it stays cached.
pub fn clean_invalidate_dcache(start: u32, len: u32) {
    let line = dcache_line();
    let mut a = start & !(line - 1);
    while a < start.wrapping_add(len) {
        // SAFETY: a cache maintenance operation by address; memory keeps the latest data.
        unsafe { core::arch::asm!("mcr p15, 0, {}, c7, c14, 1", in(reg) a, options(nostack)) };
        a += line;
    }
    // SAFETY: a barrier.
    unsafe { core::arch::asm!("dsb", options(nostack)) };
}

/// Invalidates the data cache over `start .. start + len` after a DMA wrote it: the lines wholly
/// inside are dropped (DCIMVAC), a line only partly inside is cleaned and invalidated (DCCIMVAC)
/// so that the bytes around the range are never lost.
pub fn invalidate_dcache(start: u32, len: u32) {
    let line = dcache_line();
    let end = start.wrapping_add(len);
    let mut a = start & !(line - 1);
    while a < end {
        if a >= start && a + line <= end {
            // SAFETY: drops a line wholly inside the DMA's buffer, which only the DMA wrote.
            unsafe { core::arch::asm!("mcr p15, 0, {}, c7, c6, 1", in(reg) a, options(nostack)) };
        } else {
            // SAFETY: as `clean_invalidate_dcache`.
            unsafe { core::arch::asm!("mcr p15, 0, {}, c7, c14, 1", in(reg) a, options(nostack)) };
        }
        a += line;
    }
    // SAFETY: a barrier.
    unsafe { core::arch::asm!("dsb", options(nostack)) };
}
