//! Running a boot image's DCD (device configuration data) the way the boot ROM does, as an
//! opaque list of documented commands (HAB4 DCD format: i.MX6ULL reference manual, "Device
//! Configuration Data"; U-Boot `include/imximage.h`, `tools/imximage.c`):
//!
//! | Tag | Command | What the loader does |
//! |---|---|---|
//! | `0xCC` | write data: (address, value) pairs, width 1, 2 or 4; flags MASK (bit 3) and SET (bit 4): MASK clear = write the value (SET ignored), MASK = clear the value's bits, MASK+SET = set them (the reference manual's write-data table) | the write, read-modify-write for the masked forms |
//! | `0xCF` | check data: address, mask, optional count; flags select all clear / all set / any clear / any set | poll until true, at most `count` times (or the loader's own limit): false at the end refuses |
//! | `0xC0` | NOP | nothing |
//! | anything else (`0xB2` unlock, ...) | | refused: the whole DCD is left to the ROM |
//!
//! **The address rules.** Every address a command writes or polls must lie in one of
//! [`RANGES`]: the ROM's documented DCD targets for the i.MX6UL/ULL **minus** the on-chip RAM
//! (where the loader runs) and the EIM (nothing on the G2): CCM, CCM analog, IOMUXC, MMDC and
//! DRAM. Aligned to the width. A DCD that breaks a rule anywhere is refused **before any of it
//! runs** ([`validate`] first, then [`execute`]); the loader then tries HP's other image, and
//! finally lets the ROM boot it ([`crate::boot`]).
//!
//! The values are HP's and opaque: never stored, logged or interpreted beyond the command's
//! documented meaning (ADR-0003).

/// The registers and memory the loader lets a DCD write or poll: (first, end exclusive, name).
pub const RANGES: &[(u32, u32, &str)] = &[
    (0x020C_4000, 0x020C_8000, "CCM"),
    (0x020C_8000, 0x020C_9000, "CCM analog (PLLs, PMU)"),
    (0x020E_0000, 0x020E_4000, "IOMUXC"),
    (0x021B_0000, 0x021B_8000, "MMDC"),
    (0x8000_0000, 0x9000_0000, "DRAM"),
];

/// Polls of a check-data command without a count, at most (each read separated by
/// [`Bus::poll_delay`]).
pub const POLL_LIMIT: u32 = 1_000_000;

/// The hardware a DCD acts on.
pub trait Bus {
    fn read(&mut self, addr: u32, width: u8) -> u32;
    fn write(&mut self, addr: u32, width: u8, value: u32);
    /// A short pause between two polls of a check-data command.
    fn poll_delay(&mut self) {}
}

/// Why a DCD was refused or failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DcdError {
    /// The header or a command length is malformed.
    Format,
    /// A command the loader does not run (its tag).
    Command(u8),
    /// A width other than 1, 2 or 4, or a flag combination not documented.
    Parameter,
    /// An address outside [`RANGES`] or not aligned to the width.
    Address,
    /// A check-data command stayed false.
    CheckFailed,
}

/// Counts of a validated DCD (no addresses, no values).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    pub writes: u32,
    pub checks: u32,
    pub nops: u32,
}

const WRITE: u8 = 0xCC;
const CHECK: u8 = 0xCF;
const NOP: u8 = 0xC0;
const FLAG_MASK: u8 = 0x08;
const FLAG_SET: u8 = 0x10;

fn be16(b: &[u8], at: usize) -> usize {
    u16::from_be_bytes([b[at], b[at + 1]]) as usize
}
fn be32(b: &[u8], at: usize) -> u32 {
    // One bounds check, not four (the first stage's 9 pages).
    let w: [u8; 4] = b[at..at + 4].try_into().unwrap_or([0; 4]);
    u32::from_be_bytes(w)
}

/// The address is allowed for an access of `width` bytes.
pub fn allowed(addr: u32, width: u8) -> bool {
    let w = u32::from(width);
    w.is_power_of_two()
        && addr & (w - 1) == 0
        && RANGES.iter().any(|&(lo, hi, _)| addr >= lo && u64::from(addr) + u64::from(w) <= u64::from(hi))
}

fn width_of(param: u8) -> Option<u8> {
    match param & 0x07 {
        w @ (1 | 2 | 4) => Some(w),
        _ => None,
    }
}

/// One walk over the commands; `run` = `Some(bus)` executes them. (One function for both, not
/// one per bus type: the loader's image stays small.)
fn walk(dcd: &[u8], mut run: Option<&mut dyn Bus>, limit: u32) -> Result<Summary, DcdError> {
    if dcd.len() < 4 || dcd[0] != 0xD2 || dcd[3] & !1 != 0x40 || be16(dcd, 1) != dcd.len() {
        return Err(DcdError::Format);
    }
    let mut s = Summary::default();
    let mut p = 4;
    while p < dcd.len() {
        if p + 4 > dcd.len() {
            return Err(DcdError::Format);
        }
        let tag = dcd[p];
        let len = be16(dcd, p + 1);
        let param = dcd[p + 3];
        if len < 4 || p + len > dcd.len() {
            return Err(DcdError::Format);
        }
        match tag {
            WRITE => {
                let w = width_of(param).ok_or(DcdError::Parameter)?;
                let flags = param & !0x07;
                if flags & !(FLAG_MASK | FLAG_SET) != 0 {
                    return Err(DcdError::Parameter);
                }
                if (len - 4) % 8 != 0 {
                    return Err(DcdError::Format);
                }
                let mut q = p + 4;
                while q < p + len {
                    let addr = be32(dcd, q);
                    let val = be32(dcd, q + 4);
                    if !allowed(addr, w) {
                        return Err(DcdError::Address);
                    }
                    if let Some(bus) = run.as_deref_mut() {
                        // MASK clear: the value is written, SET ignored.
                        let v = if flags & FLAG_MASK == 0 {
                            val
                        } else if flags & FLAG_SET == 0 {
                            bus.read(addr, w) & !val
                        } else {
                            bus.read(addr, w) | val
                        };
                        bus.write(addr, w, v);
                    }
                    s.writes += 1;
                    q += 8;
                }
            }
            CHECK => {
                let w = width_of(param).ok_or(DcdError::Parameter)?;
                let flags = param & !0x07;
                if flags & !(FLAG_MASK | FLAG_SET) != 0 {
                    return Err(DcdError::Parameter);
                }
                let count = match len {
                    12 => None,
                    16 => Some(be32(dcd, p + 12)),
                    _ => return Err(DcdError::Format),
                };
                let addr = be32(dcd, p + 4);
                let mask = be32(dcd, p + 8);
                if !allowed(addr, w) {
                    return Err(DcdError::Address);
                }
                if let Some(bus) = run.as_deref_mut() {
                    let tries = count.unwrap_or(limit).clamp(1, limit);
                    let mut ok = false;
                    for _ in 0..tries {
                        let v = bus.read(addr, w) & mask;
                        ok = match (flags & FLAG_MASK != 0, flags & FLAG_SET != 0) {
                            (false, false) => v == 0,   // all clear
                            (false, true) => v == mask, // all set
                            (true, false) => v != mask, // any clear
                            (true, true) => v != 0,     // any set
                        };
                        if ok {
                            break;
                        }
                        bus.poll_delay();
                    }
                    if !ok {
                        return Err(DcdError::CheckFailed);
                    }
                }
                s.checks += 1;
            }
            NOP => {
                if len != 4 {
                    return Err(DcdError::Format);
                }
                s.nops += 1;
            }
            t => return Err(DcdError::Command(t)),
        }
        p += len;
    }
    Ok(s)
}

/// Checks every command against the rules without running anything.
pub fn validate(dcd: &[u8]) -> Result<Summary, DcdError> {
    walk(dcd, None, POLL_LIMIT)
}

/// Validates, then runs the DCD on `bus` (polls bounded by `limit` when a check has no count).
pub fn execute<B: Bus>(dcd: &[u8], bus: &mut B, limit: u32) -> Result<Summary, DcdError> {
    validate(dcd)?;
    walk(dcd, Some(bus), limit)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A bus that records writes and answers reads from a map.
    #[derive(Default)]
    pub struct Rec {
        pub mem: BTreeMap<u32, u32>,
        pub writes: Vec<(u32, u8, u32)>,
        pub reads: u32,
    }
    impl Bus for Rec {
        fn read(&mut self, addr: u32, _: u8) -> u32 {
            self.reads += 1;
            *self.mem.get(&addr).unwrap_or(&0)
        }
        fn write(&mut self, addr: u32, w: u8, v: u32) {
            self.writes.push((addr, w, v));
            self.mem.insert(addr, v);
        }
    }

    /// Builds a DCD from commands (tag, param, payload words).
    pub fn dcd(cmds: &[(u8, u8, &[u32])]) -> Vec<u8> {
        let mut b = vec![0xD2, 0, 0, 0x41];
        for (tag, param, words) in cmds {
            let len = 4 + 4 * words.len();
            b.extend_from_slice(&[*tag, (len >> 8) as u8, len as u8, *param]);
            for w in *words {
                b.extend_from_slice(&w.to_be_bytes());
            }
        }
        let n = b.len();
        b[1] = (n >> 8) as u8;
        b[2] = n as u8;
        b
    }

    #[test]
    fn runs_writes_checks_and_nops() {
        let d = dcd(&[
            (0xCC, 4, &[0x020C_4068, 0xffff_ffff, 0x021B_0000, 0x1234]),
            (0xCC, 4 | 0x08, &[0x020E_0010, 0x0000_00f0]),
            (0xCC, 4 | 0x18, &[0x020E_0014, 0x0000_0003]),
            (0xCC, 2, &[0x020C_8002, 0x5555]),
            (0xCC, 4 | 0x10, &[0x021B_0004, 0x77]), // SET without MASK: a plain write
            (0xCF, 4, &[0x021B_001C, 0x4000]),
            (0xCF, 4 | 0x10, &[0x021B_0018, 0x3, 5]),
            (0xC0, 0, &[]),
        ]);
        assert_eq!(validate(&d), Ok(Summary { writes: 6, checks: 2, nops: 1 }));
        let mut bus = Rec::default();
        bus.mem.insert(0x020E_0010, 0xffff);
        bus.mem.insert(0x020E_0014, 0x0100);
        bus.mem.insert(0x021B_0018, 0x7);
        assert_eq!(execute(&d, &mut bus, 100), Ok(Summary { writes: 6, checks: 2, nops: 1 }));
        assert_eq!(
            bus.writes,
            vec![
                (0x020C_4068, 4, 0xffff_ffff),
                (0x021B_0000, 4, 0x1234),
                (0x020E_0010, 4, 0xff0f),
                (0x020E_0014, 4, 0x0103),
                (0x020C_8002, 2, 0x5555),
                (0x021B_0004, 4, 0x77),
            ]
        );
    }

    #[test]
    fn refuses_before_running_anything() {
        for (bad, why) in [
            (dcd(&[(0xCC, 4, &[0x020C_4068, 1]), (0xCC, 4, &[0x020D_8044, 0x4000_0000])]), DcdError::Address), // SRC
            (dcd(&[(0xCC, 4, &[0x0090_7000, 0])]), DcdError::Address), // OCRAM: the loader
            (dcd(&[(0xCC, 4, &[0x020C_4069, 0])]), DcdError::Address), // unaligned
            (dcd(&[(0xCC, 4, &[0x8fff_fffe, 0])]), DcdError::Address), // straddles DRAM's end
            (dcd(&[(0xCC, 4, &[0x0180_6000, 0])]), DcdError::Address), // GPMI (NAND)
            (dcd(&[(0xCC, 4, &[0x021B_C000, 0])]), DcdError::Address), // OCOTP (fuses)
            (dcd(&[(0xCC, 3, &[0x020C_4068, 0])]), DcdError::Parameter),
            (dcd(&[(0xCC, 4 | 0x20, &[0x020C_4068, 0])]), DcdError::Parameter),
            (dcd(&[(0xB2, 0, &[1])]), DcdError::Command(0xB2)),
            (dcd(&[(0xCF, 4, &[0x020C_4068])]), DcdError::Format),
            (dcd(&[(0xCF, 4, &[0x020A_0000, 1])]), DcdError::Address),
            (dcd(&[(0xC0, 0, &[1])]), DcdError::Format),
        ] {
            assert_eq!(validate(&bad), Err(why));
            let mut bus = Rec::default();
            assert_eq!(execute(&bad, &mut bus, 10), Err(why));
            assert!(bus.writes.is_empty(), "nothing runs from a refused DCD");
        }
        let mut d = dcd(&[(0xCC, 4, &[0x020C_4068, 1])]);
        d[2] += 1;
        assert_eq!(validate(&d), Err(DcdError::Format));
        assert_eq!(validate(&[0xD2, 0, 4, 0x42]), Err(DcdError::Format));
    }

    #[test]
    fn a_check_that_stays_false_fails_after_its_count() {
        let d = dcd(&[(0xCC, 4, &[0x020C_4068, 1]), (0xCF, 4 | 0x10, &[0x021B_0018, 0x1, 7])]);
        let mut bus = Rec::default();
        assert_eq!(execute(&d, &mut bus, 1000), Err(DcdError::CheckFailed));
        assert_eq!(bus.reads, 7);
        let d = dcd(&[(0xCF, 4 | 0x08, &[0x021B_0018, 0x1])]);
        let mut bus = Rec::default();
        bus.mem.insert(0x021B_0018, 1);
        assert_eq!(execute(&d, &mut bus, 50), Err(DcdError::CheckFailed));
        assert_eq!(bus.reads, 50);
        bus.mem.insert(0x021B_0018, 0);
        assert!(execute(&d, &mut bus, 50).is_ok());
    }
}
