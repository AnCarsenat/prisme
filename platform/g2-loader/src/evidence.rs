//! The breadcrumb's evidence words: what the loader records in `SRC_GPR3..8` beside its step,
//! choice and error, so that a failure on the calculator can be told apart from the computer
//! (`tools/g2/install/read-crumbs.sh`, decoded by `tools/g2/install/crumbs.py`, which mirrors
//! these functions; a test holds the two to the same examples). Only register values the loader
//! reads, counts, and the four bytes where an IVT's header should be (the IVT's header is a
//! documented constant, `D1 00 20 4x`, not HP's data); nothing else of HP's image.
//!
//! | Word | Register | Always | When the NAND reader failed (error `0x2x` or `0x3x`) |
//! |---|---|---|---|
//! | 0 | `SRC_GPR3` | `"P1"` 31..16, [`entry`] flags 15..8, the step 7..0 | the same |
//! | 1 | `SRC_GPR4` | the choice 7..0, keys down 11..8 | the choice 7..0, [`clock_word`] 30..8 |
//! | 2 | `SRC_GPR5` | the error (`0x100 \| block`: none since the self-test) | the code 7..0, the outcome with one byte per read 11..8, [`crate::page::survey`] 23..12, [`raw_counts`] 31..24 |
//! | 3 | `SRC_GPR6` | the keys (columns 4..7 of the matrix) | [`ivt_word`] |
//! | 4 | `SRC_GPR7` | `SRC_GPR10` at entry | [`gpmi_word`] |
//! | 5 | `SRC_GPR8` | the previous start's [`record`] ([`previous`]) | the same |
//!
//! With 2 held, when the on-chip RAM holds the previous start's trail (a start that never ended,
//! install-design §9.9, [`crate::trail`]): word 3 its last event, word 4 the one before, word 5
//! [`crate::trail::summary_word`] (`"TR"` in bits 31..16).
//!
//! In the RAM-test build, after a CPU exception (error 0xE0): word 2 is [`exception_word`] (the
//! mode, the fault status), word 3 the exception's return address (its LR), word 4 the fault
//! address (DFAR; for a prefetch abort the address is the return address - 4).
//!
//! In the RAM-test build, when the first way's read stopped in the controller (outcomes 1..4: a
//! command, ready, no data, busy after), the raw page could not be read again: word 2 bits 23..12
//! hold instead the bytes the reader got before it stopped ([`stall_word`]), word 3 `GPMI_DEBUG2`
//! and word 5 `GPMI_DEBUG3` (the controller's state machines and word counters).
//!
//! Before the jump to HP the loader clears all six words (HP sees them as at power-on, as with
//! #90's loader). A start that ends in the USB loading mode (2 held, 5 held: the dry run, or any
//! failure) leaves them for `read-crumbs.sh`, and the next start keeps that as "the previous
//! start" ([`previous`]) in word 5. The RESET button clears them on the owner's G2 (a power-on
//! reset); the loader's own resets and Pr1sme's `reboot` (USB loading mode) keep them.
//!
//! **4 + RESET** ([`gpmi_facts`]) writes, instead of the breadcrumb, the ROM's GPMI set-up as
//! the loader finds it (before it touches the GPMI or its clocks), then the USB loading mode:
//!
//! | Word | Register | Holds (`crate::regs::GPMI_FACTS`) |
//! |---|---|---|
//! | 0 | `SRC_GPR3` | `GPMI_CTRL0` |
//! | 1 | `SRC_GPR4` | `GPMI_CTRL1` |
//! | 2 | `SRC_GPR5` | `GPMI_TIMING0` |
//! | 3 | `SRC_GPR6` | `GPMI_TIMING1` |
//! | 4 | `SRC_GPR7` | `APBH_CTRL0` (the APBH-DMA: SFTRST 31, CLKGATE 30, the burst bits 29..28, the channels' clock gates 15..0) |
//! | 5 | `SRC_GPR8` | `CCM_CS2CDR` (always read: the CCM is always clocked) |
//!
//! Words 0..4 are [`FACT_GATED`] when the GPMI's or the APBH's clocks were off, or the GPMI in
//! reset (CTRL0, read first, with SFTRST or CLKGATE set): their registers are then not read.

use crate::page::{Layout, RAW};

/// The tag of a [`record`] (bits 31..28).
pub const RECORD_TAG: u32 = 0xA;

/// Bits 15..8 of word 0, fixed at entry: SCTLR's M (8), C (9), I (10) as the ROM left them;
/// `SRC_GPR10` bit 30 (11: the ROM's secondary boot came back) and bit 28 (12: a boot-mode
/// override); and later the GPMI's state ([`GPMI_STARTED`] .. [`GPMI_IN_RESET`]).
pub fn entry(sctlr: u32, gpr10: u32) -> u32 {
    ((sctlr & 1) << 8)
        | (((sctlr >> 2) & 1) << 9)
        | (((sctlr >> 12) & 1) << 10)
        | (((gpr10 >> 30) & 1) << 11)
        | (((gpr10 >> 28) & 1) << 12)
}

/// Word 0 bit 13: the loader ran its GPMI start-up (the ROM had left the controller off).
pub const GPMI_STARTED: u32 = 1 << 13;
/// Word 0 bit 14: at entry the GPMI's clock gates (CCGR4 CG12..15) and the APBH's were on.
pub const GPMI_CLOCKED: u32 = 1 << 14;
/// Word 0 bit 15: at entry the GPMI was in reset (CTRL0 SFTRST or CLKGATE; read only if clocked).
pub const GPMI_IN_RESET: u32 = 1 << 15;

/// The raw page's bytes 0xFF and 0x00, counted, each divided by 256 (bits 3..0: 0xFF, 7..4:
/// 0x00): `8, 0` is a page of all ones (erased, or a bus that reads nothing), `0, 8` all zeros.
pub fn raw_counts(raw: &[u8; RAW]) -> u32 {
    let (mut ff, mut zero) = (0u32, 0u32);
    for b in raw.iter() {
        ff += u32::from(*b == 0xff);
        zero += u32::from(*b == 0);
    }
    (ff >> 8) | ((zero >> 8) << 4)
}

/// The four raw bytes (before correction, little-endian) where payload bytes 0x400..0x403 are
/// stored: an i.MX image's IVT header, `D1 00 20 41` (0x412000D1) on a page read right.
pub fn ivt_word(l: &Layout, raw: &[u8; RAW]) -> u32 {
    let at = l.raw_bit(crate::boot::IVT_OFFSET);
    let mut b = [0u8; 4];
    for (i, x) in b.iter_mut().enumerate() {
        let bit = at + 8 * i;
        *x = if bit + 16 <= RAW * 8 { crate::bch::byte_at(raw, bit) } else { 0 };
    }
    u32::from_le_bytes(b)
}

/// The GPMI's registers: CTRL0 bits 31..24 after the start (SFTRST 31, CLKGATE 30, RUN 29) in
/// 7..0, CTRL1 bits 7..0 (GPMI_MODE 0, ATA_IRQRDY_POLARITY 2, DEV_RESET 3) in 15..8, and STAT
/// at the failure: its bits 31..24 (the chips' ready lines, chip 0 = bit 24) in 23..16, its bits
/// 7..0 (PRESENT 0, FIFO_FULL 1, FIFO_EMPTY 2) in 31..24.
pub fn gpmi_word(ctrl0: u32, ctrl1: u32, stat: u32) -> u32 {
    (ctrl0 >> 24) | ((ctrl1 & 0xff) << 8) | ((stat >> 24) << 16) | ((stat & 0xff) << 24)
}

/// The GPMI's clocks, 23 bits (word 1 bits 30..8): `CCM_CS2CDR` bits 26..15 (the ENFC clock:
/// source 2..0, pre-divider 5..3, divider 11..6) in 11..0, `CCM_CCGR4` bits 31..24 (the GPMI and
/// BCH gates) in 19..12, CCGR4 bits 13..12 (per_bch) in 21..20, PLL2 PFD2 gated
/// (`CCM_ANALOG_PFD_528` bit 23) in 22.
pub fn clock_word(cs2cdr: u32, ccgr4: u32, pfd528: u32) -> u32 {
    ((cs2cdr >> 15) & 0xfff) | ((ccgr4 >> 24) << 12) | (((ccgr4 >> 12) & 3) << 20) | (((pfd528 >> 23) & 1) << 22)
}

/// 4 + RESET, words 0..4 when the GPMI's clocks (CCGR4 CG12..15) or the APBH's (CCGR0 CG2) were
/// off: nothing of the GPMI was read.
pub const FACT_GATED: u32 = 0xDEAD_DEAD;

/// The RAM-test build's word 2 when the first way's read stopped in the controller: the code
/// (bits 11..0) and the bytes the reader got before it stopped (bits 23..12, at most 4095).
pub fn stall_word(code: u32, got: u32) -> u32 {
    (code & 0xfff) | (got.min(0xfff) << 12)
}

/// Word 2 after a CPU exception in the first stage (`main.rs`'s vectors): 0xE0 in bits 7..0, the
/// exception's mode in 12..8 (its CPSR's: 0x17 abort, 0x1B undefined instruction, 0x12 IRQ, 0x11
/// FIQ), the fault status in 28..16 (`fsr` bits 12..0: DFSR for a data abort, IFSR for a prefetch
/// abort: FS 3..0 and 10, WnR 11, ExT 12) and bit 29 a prefetch abort (`fsr` bit 13, set by the
/// vector). Word 3 then holds the exception's return address (its mode's LR: the faulting
/// instruction + 8 for a data abort, + 4 otherwise) and word 4 the fault address (DFAR; a prefetch abort's is the return address - 4;
/// meaningless unless the mode is abort).
pub fn exception_word(cpsr: u32, fsr: u32) -> u32 {
    0xE0 | ((cpsr & 0x1f) << 8) | ((fsr & 0x3fff) << 16)
}

/// One start's record (word 5), from its step, its words 1 (choice and keys) and 2 (error) and
/// HP's firmware the loader jumped to (1 or 2; 0: none): the step 7..0, the choice 11..8, the
/// error's low byte 19..12, the keys down 23..20 (at most 15), the firmware 25..24, bit 27 = the
/// key scan never settled (no three identical scans: "no key" by default), [`RECORD_TAG`]
/// 31..28. The keys are 0 when word 1 holds the clocks instead (error `0x2x`/`0x3x`).
pub fn record(step: u32, w1: u32, w2: u32, fw: u32) -> u32 {
    let error = w2 & 0xff;
    let (keys, unsettled) =
        if (0x20..0x40).contains(&error) { (0, 0) } else { ((w1 >> 8) & 0xf, u32::from((w1 >> 12) & 0xf == 15)) };
    (step & 0xff)
        | ((w1 & 0xf) << 8)
        | (error << 12)
        | (keys << 20)
        | ((fw & 3) << 24)
        | (unsettled << 27)
        | (RECORD_TAG << 28)
}

/// The previous start's record, from the breadcrumb as found at entry (before it is cleared):
/// its words 0, 1, 2 if they hold one (`"P1"`: it ended in a reset, the USB loading mode or the
/// ROM's secondary boot), else its word 5 if that is a [`record`] (it jumped to HP), else 0 (a
/// power-on reset, or no loader since).
pub fn previous(w0: u32, w1: u32, w2: u32, w5: u32) -> u32 {
    if w0 >> 16 == 0x5031 {
        record(w0, w1, w2, 0)
    } else if w5 >> 28 == RECORD_TAG {
        w5
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::DATA;

    /// The examples `tools/g2/install/crumbs.py`'s self-test decodes (its `EXAMPLES`).
    #[test]
    fn the_words_pack_as_crumbs_py_reads_them() {
        assert_eq!(entry(0x00c5_0878, 0x1000_0000), 0x1000);
        assert_eq!(entry(0x00c5_1879, 0), 0x0500);
        assert_eq!(entry(0x00c5_0878, 0x4000_0000), 0x0800);
        assert_eq!(gpmi_word(0x0080_0000, 0x0004_000c, 0x0100_0005), 0x0501_0c00);
        assert_eq!(clock_word(0x00a3_b6c1, 0xffff_3000, 0x1018_101b), 0x3f_f147);
        assert_eq!(record(3, 0x1103, 0, 0), 0xa010_0303);
        assert_eq!(record(9, 0x0001, 0x100, 1), 0xa100_0109);
        assert_eq!(record(9, 0x2_f201, 0x100, 1), 0xa920_0109, "two keys, the scan never settled");
        // The previous start: a breadcrumb, a jump record, nothing.
        assert_eq!(previous(0x5031_0003, 0x1103, 0, 0xa010_0303), 0xa010_0303);
        assert_eq!(previous(0x5031_000a, 0x1001, 0xe0, 0), 0xa00e_010a);
        assert_eq!(previous(0x5031_0003, 0x00ff_ff01, 0x31, 0), 0xa003_1103, "no keys from a clock word");
        assert_eq!(previous(0, 0, 0, 0xa100_0109), 0xa100_0109);
        assert_eq!(previous(0, 0, 0, 0x1234), 0);
        // A CPU exception (the RAM-test build): a data abort, a synchronous external abort on a
        // write (DFSR 0x808: WnR, FS 0b01000); a prefetch abort (IFSR 0x0d | the vector's bit 13);
        // an undefined instruction.
        assert_eq!(exception_word(0x6000_01d7, 0x808), 0x0808_17e0);
        assert_eq!(exception_word(0x01d7, 0x200d), 0x200d_17e0);
        assert_eq!(exception_word(0x01db, 0), 0x1be0);
        assert_eq!(exception_word(0x01db, 0) & 0xff, 0xe0, "crumbs.py's error code");
        assert_eq!(stall_word(0x133, 4), 0x4133);
        assert_eq!(stall_word(0x133, 9999), 0xfff133);
        // A facts reading is never taken for a breadcrumb or a record by the next start: word 0
        // is GPMI_CTRL0 ("P1" would be CLKGATE | DEV_IRQ_EN | CS 3 | ALE...), word 5 CS2CDR
        // (bits 31..27 reserved, zero).
        assert_eq!(previous(0x2080_0840, 0x010c_0004, 0x0001_0203, 0x0007_36c1), 0);
        assert_eq!(previous(FACT_GATED, FACT_GATED, FACT_GATED, 0x0007_36c1), 0);
    }

    #[test]
    fn the_ivt_word_reads_the_raw_page_where_the_ivt_is() {
        use crate::bch::Bch;
        use prisme_g2_layout::geometry::{encode_page, Geometry};
        let g = Geometry {
            meta: 36,
            data0: 512,
            datan: 512,
            ecc0: 4,
            eccn: 4,
            nblocks: 3,
            gf: 13,
            bbm_swap: Some((1992, 4)),
        };
        let l = Layout { meta: 36, data0: 512, datan: 512, nblocks: 3, t: 4, swap: Some((1992, 4)) };
        let mut payload = vec![0x11u8; DATA];
        payload[0x400..0x404].copy_from_slice(&[0xD1, 0x00, 0x20, 0x41]);
        let raw: [u8; RAW] = encode_page(&g, &g.codes().unwrap(), &[0xff; 36], &payload, RAW).try_into().unwrap();
        assert_eq!(ivt_word(&l, &raw), 0x4120_00D1);
        // Every payload byte found where raw_bit says (the swapped byte aside).
        for b in (0..DATA).step_by(97).filter(|b| *b != 1992) {
            assert_eq!(crate::bch::byte_at(&raw, l.raw_bit(b)), payload[b], "byte {b}");
        }
        // The survey of a clean page, then of bit errors and of an erased page.
        let bch = Bch::new(4).unwrap();
        assert_eq!(crate::page::survey(&l, &bch, &raw), 0);
        let mut bad = raw;
        bad[1100] ^= 0x03;
        assert_eq!(crate::page::survey(&l, &bch, &bad), 0x200 | (1 << 4), "block 2 corrected, 2 bits");
        for k in [5usize, 600, 610, 620, 630, 640] {
            bad[k] ^= 0x80;
        }
        assert_eq!(crate::page::survey(&l, &bch, &bad) & 0xff, 3 << 2 | 1 << 4 | 1);
        assert_eq!(crate::page::survey(&l, &bch, &[0xff; RAW]), 0xaa);
        assert_eq!(raw_counts(&[0xff; RAW]), 8);
        assert_eq!(raw_counts(&[0; RAW]), 0x80);
        assert_eq!(raw_counts(&raw), 0);
    }
}
