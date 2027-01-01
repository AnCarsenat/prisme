//! The trail: where the first stage was when it stopped (install-design §9.9). The breadcrumb
//! (`SRC_GPR3..8`, [`crate::evidence`]) says why a start *ended*; it cannot say where a start that
//! never ended (a bus stall: a black screen, nothing on USB) stopped, and the RESET that recovers
//! from one is a power-on reset on the owner's G2, which clears the `SRC_GPR`s. The trail is kept
//! in the on-chip RAM instead, which a reset does not clear while the power stays on:
//!
//! - **Where**: [`BASE`] `0x0090F800`, [`WORDS`] words, then the previous start's copy at [`PREV`]
//!   (`0x0090F900`); both above the first stage's stack (it ends at `0x0090F760`, link.x) and below
//!   the ROM's own data at `0x00910000` (its DCD copy; its MMU table at `0x00918000`), above the
//!   image the ROM's NAND boot loads (`0x00907000..0x0090B800`). Nothing of Pr1sme's or of the ROM's
//!   documented use is there; whether the ROM's NAND boot or its serial downloader writes there
//!   after a power-on is not documented, so each copy carries [`MAGIC`] and the next start keeps a
//!   copy of it in the breadcrumb's registers too ([`summary`]).
//! - **What**: word 0 [`MAGIC`], word 1 the events recorded since the start (`n`), word 2 the
//!   bytes of the page being read that have come from the controller so far ([`PROGRESS`]), word
//!   3 the last value a wait gave up on ([`SEEN`]), words 4.. a ring of the last [`RING`] events: event `k` at
//!   `4 + k % RING`. An event is the step (the breadcrumb's word 0: `"P1"` in bits 31..16), the
//!   address of the register or memory the loader is **about to** access (a GPMI register before
//!   each write, each wait and the data reads; each DCD write and poll; each page copied into DRAM;
//!   the GPMI facts' reads), or a page read's start ([`PAGE_TAG`] | page). The same event twice in
//!   a row is recorded once (a poll).
//! - **When it is read**: in the USB loading mode, `read-crumbs.sh --trail` reads both copies over
//!   USB (the serial downloader's `READ_REGISTER`, reads only). After a stall the owner presses
//!   2 + RESET: that start copies the stalled start's trail to [`PREV`] before it records its own,
//!   and, if it holds [`MAGIC`], puts [`summary`] in the breadcrumb's words 3..5 before the USB
//!   loading mode (and marks the copy [`SHOWN`]), so the last events are readable even if the
//!   serial downloader used that RAM.
//!
//! The first stage writes this memory only through one bounded writer (`hw::trail_w`, only
//! inside [`BASE`]`..`[`END`]; `tools/g2/check`).

/// The trail's first word (the on-chip RAM; see the module's notes).
pub const BASE: u32 = 0x0090_F800;
/// The previous start's trail (a copy of [`BASE`]'s, made at entry when it holds [`MAGIC`]).
pub const PREV: u32 = 0x0090_F900;
/// The end of the trail's memory (exclusive).
pub const END: u32 = PREV + 4 * WORDS as u32;
/// Events kept.
pub const RING: usize = 32;
/// Words of one trail: the header (4) and the ring.
pub const WORDS: usize = 4 + RING;
/// `"P1TR"`: the trail is the loader's.
pub const MAGIC: u32 = u32::from_le_bytes(*b"P1TR");
/// `"P1TS"`: the previous trail, already put in the breadcrumb once (by a 2 + RESET start).
pub const SHOWN: u32 = u32::from_le_bytes(*b"P1TS");
/// Word 1: the events recorded.
pub const COUNT: u32 = BASE + 4;
/// Word 2: the bytes of the page being read that came from the controller so far.
pub const PROGRESS: u32 = BASE + 8;
/// Word 3: the last value a wait of the NAND reader read before it gave up (the register is the
/// event before; `crate::gpmi`), or CURCMDAR when a DMA chain stopped.
pub const SEEN: u32 = BASE + 12;
/// Word 4: the ring's first slot.
pub const RING_BASE: u32 = BASE + 16;
/// A page read's start: `PAGE_TAG | page` (no register or memory address of the loader's has
/// these top bits: DRAM is 0x80000000..0x9FFFFFFF, the registers 0x01800000..0x021FFFFF, OCRAM
/// 0x009xxxxx, the steps 0x5031xxxx).
pub const PAGE_TAG: u32 = 0xA000_0000;
/// The first event of every start (`_start`, right after the swap fix): [`ENTRY_TAG`] | `SRC_SRSR`
/// bits 15..0 (the reset's causes: 0 ipp/power-on, 4 watchdog, ...) | `SRC_GPR10` bit 28 in bit
/// 16 and bit 30 in bit 17 (a boot-mode override, the persistent secondary boot) | bit 18 the DRAM
/// controller already set up (`MMDC_MDCTL` SDE_0: a warm reset after Linux, HP or a DCD).
pub const ENTRY_TAG: u32 = 0xB000_0000;

/// The boot menu's timing of a Pr1sme start (the white screen and the slow start of 2026-12-31):
/// [`TIME_TAG`] | the kind in bits 27..24 ([`time`]) | the value in bits 23..0. Recorded just
/// before the jump to U-Boot (or the USB loading mode after a failed load), read with
/// `read-crumbs.sh --trail` (`crumbs.py` names them).
pub const TIME_TAG: u32 = 0xC000_0000;

/// The kinds of [`TIME_TAG`] events.
pub mod time {
    /// The ARM core's clock in MHz, as the CCM says (the ticks' rate is a 64th of it).
    pub const ARM_MHZ: u32 = 0;
    /// Pr1sme's load (every page read, decoded, copied, hashed), in milliseconds.
    pub const LOAD_MS: u32 = 1;
    /// Of which SHA-256, in milliseconds.
    pub const HASH_MS: u32 = 2;
    /// The menu's start to the jump, in milliseconds.
    pub const MENU_MS: u32 = 3;
}

/// One timing event ([`TIME_TAG`]; the value saturates at 2^24 - 1).
pub fn time_event(kind: u32, value: u32) -> u32 {
    TIME_TAG | ((kind & 0xf) << 24) | value.min(0x00FF_FFFF)
}

/// Milliseconds of `ticks` of the cycle counter counting every 64th cycle of an `mhz` clock.
pub fn ms_of(ticks: u32, mhz: u32) -> u32 {
    let per_ms = (mhz.max(1) * 1000) / 64;
    ticks / per_ms.max(1)
}

/// The entry event ([`ENTRY_TAG`]).
pub fn entry_event(srsr: u32, gpr10: u32, mmdc_live: bool) -> u32 {
    ENTRY_TAG
        | (srsr & 0xffff)
        | (((gpr10 >> 28) & 1) << 16)
        | (((gpr10 >> 30) & 1) << 17)
        | (u32::from(mmdc_live) << 18)
}

/// The breadcrumb's word 5 when words 3..5 hold the previous trail's [`summary`]: `"TR"` in
/// bits 31..16.
pub const SUMMARY_TAG: u32 = 0x5452 << 16;

/// The slot of event `k`.
pub fn slot(k: u32) -> u32 {
    RING_BASE + 4 * (k % RING as u32)
}

// The memory is where the module's notes say: above the first stage's stack, below the ROM's
// data, word aligned.
const _: () = assert!(BASE >= 0x0090_F760 && BASE & 3 == 0);
const _: () = assert!(END <= 0x0091_0000 && PREV >= BASE + 4 * WORDS as u32);
const _: () = assert!(RING.is_power_of_two());

/// Where the event `back` events before the last of a trail with `n` events is, as an offset in
/// words from the trail's start (`back` = 0: the last; meaningful only when `n > back`).
pub fn back_word(n: u32, back: u32) -> u32 {
    4 + (n.wrapping_sub(1 + back) % RING as u32)
}

/// The breadcrumb's word 5 with the previous trail's summary: [`SUMMARY_TAG`] | the events
/// recorded (at most 15, bits 15..12) | the page's progress (bytes, at most 4095, bits 11..0).
pub fn summary_word(n: u32, progress: u32) -> u32 {
    SUMMARY_TAG | (n.min(15) << 12) | progress.min(0xfff)
}

/// What a 2 + RESET start puts in the breadcrumb's words 3, 4, 5 from the previous trail (`t(k)`:
/// its word `k` as found at [`PREV`]; the firmware's `hw::trail_report` computes the same): the
/// last event, the one before it (each meaningful only if the count says it was recorded), and
/// [`summary_word`]. `None` when it does not hold [`MAGIC`].
pub fn summary(t: impl Fn(u32) -> u32) -> Option<[u32; 3]> {
    if t(0) != MAGIC {
        return None;
    }
    let n = t(1);
    Some([t(back_word(n, 0)), t(back_word(n, 1)), summary_word(n, t(2))])
}

/// The events of a trail, oldest first (the decoder's view; `crumbs.py` mirrors it).
pub fn events(t: &[u32; WORDS]) -> impl Iterator<Item = u32> + '_ {
    let n = t[1];
    let first = n.saturating_sub(RING as u32);
    (first..n).map(move |k| t[4 + (k as usize % RING)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A trail as the firmware's `hw::mark` writes it (the same ring and dedup rule).
    fn record(evs: &[u32]) -> [u32; WORDS] {
        let mut t = [0u32; WORDS];
        t[0] = MAGIC;
        for &v in evs {
            let n = t[1];
            if n != 0 && t[4 + ((n - 1) as usize % RING)] == v {
                continue;
            }
            t[4 + (n as usize % RING)] = v;
            t[1] = n + 1;
        }
        t
    }

    #[test]
    fn the_trail_lies_between_the_stack_and_the_roms_data() {
        assert_eq!((BASE, PREV, END), (0x0090_F800, 0x0090_F900, 0x0090_F990));
        assert_eq!(slot(0), 0x0090_F810);
        assert_eq!(slot(33), 0x0090_F814);
    }

    /// The examples `tools/g2/install/crumbs.py`'s self-test decodes.
    #[test]
    fn the_summary_and_the_events_as_crumbs_py_reads_them() {
        let mut t =
            record(&[0x5031_0001, 0x5031_0002, 0xA000_0301, 0x0180_6000, 0x0180_60b0, 0x0180_60b0, 0x0180_60a0]);
        t[2] = 528;
        assert_eq!(t[1], 6, "the repeated poll recorded once");
        assert_eq!(summary(|k| t[k as usize]), Some([0x0180_60a0, 0x0180_60b0, 0x5452_6210]));
        assert_eq!(events(&t).collect::<Vec<_>>()[..3], [0x5031_0001, 0x5031_0002, 0xA000_0301]);
        // Past the ring: the last 32 events, the count at most 15 in the summary.
        let many: Vec<u32> = (0..40).map(|k| 0x8000_0000 + 0x800 * k).collect();
        let t = record(&many);
        assert_eq!(events(&t).count(), RING);
        assert_eq!(events(&t).next(), Some(0x8000_0000 + 0x800 * 8));
        assert_eq!(summary(|k| t[k as usize]), Some([0x8001_3800, 0x8001_3000, 0x5452_f000]));
        assert_eq!(entry_event(0x11, 0x5000_0000, true), 0xB007_0011);
        assert_eq!(entry_event(0x1, 0, false), 0xB000_0001);
        let mut shown = t;
        shown[0] = SHOWN;
        assert_eq!(summary(|k| shown[k as usize]), None);
        assert_eq!(summary(|_| 0), None);
    }

    #[test]
    fn the_timing_events() {
        assert_eq!(time_event(time::LOAD_MS, 2500), 0xC100_09C4);
        assert_eq!(time_event(time::ARM_MHZ, 396), 0xC000_018C);
        assert_eq!(time_event(time::HASH_MS, u32::MAX), 0xC2FF_FFFF);
        // 396 MHz: 6187 ticks a millisecond.
        assert_eq!(ms_of(6187 * 1500, 396), 1500);
        assert_eq!(ms_of(1000, 1), 66);
        // Not a page, an entry, a step, a register or DRAM.
        const { assert!(TIME_TAG >> 28 == 0xC && TIME_TAG != PAGE_TAG && TIME_TAG != ENTRY_TAG) };
    }
}
