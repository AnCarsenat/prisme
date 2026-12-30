//! Writing blocks of Pr1sme's region, on the calculator: one block at a time, inside a plan.
//!
//! A **plan** ([`Plan`]) is the range of the region the computer declared (`BEGIN first last`);
//! its blocks are then written strictly ascending (each at most once), by [`write_block`]:
//!
//! 1. refuse anything outside the plan's range, not after the last block written, a block Linux's
//!    table calls bad, an image of other than one raw block, an image whose SHA-256 is not the
//!    one announced;
//! 2. hash the block's neighbours in the region, raw (a block that cannot be read stops
//!    everything before any write);
//! 3. erase the block; check it reads erased;
//! 4. program every page of the image that is not all 0xFF, raw (data and spare exactly as given:
//!    no ECC computed, no block-mark swap); all-0xFF pages are left erased (an all-0xFF image:
//!    the block only erased, the uninstall);
//! 5. read the block back raw and compare it with the image byte for byte;
//! 6. hash the neighbours again: they must not have changed.
//!
//! The first failure ends the plan ([`Plan::failed`]): no later block is touched.

use prisme_g2_backup::sha256::{hex, sha256};

use crate::flash::BlockFlash;
use crate::window::{block_in_window, is_erased, WINDOW_FIRST, WINDOW_LAST};

/// Why a request was refused before anything was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal(pub String);

/// A declared plan and how far it went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub first: u32,
    pub last: u32,
    /// The last block written (the next must be above it).
    pub written: Option<u32>,
    /// Blocks written and verified so far.
    pub done: usize,
    /// A block failed: the plan is over, nothing more is written in it.
    pub failed: bool,
}

impl Plan {
    /// Checks a declared plan: `first..=last` inside the region, `first <= last`.
    pub fn new(first: u32, last: u32) -> Result<Plan, Refusal> {
        if !block_in_window(first) || !block_in_window(last) || first > last {
            return Err(Refusal(format!(
                "the plan {first}..{last} is not a range of the region (blocks {WINDOW_FIRST}..{WINDOW_LAST})"
            )));
        }
        Ok(Plan { first, last, written: None, done: 0, failed: false })
    }

    /// `block` may be written next.
    pub fn allows(&self, block: u32) -> Result<(), Refusal> {
        if self.failed {
            return Err(Refusal("the plan failed: nothing more is written in it (BEGIN again)".into()));
        }
        if block < self.first || block > self.last || !block_in_window(block) {
            return Err(Refusal(format!("block {block} is outside the plan {}..{}", self.first, self.last)));
        }
        if let Some(w) = self.written {
            if block <= w {
                return Err(Refusal(format!("block {block} is not after the last block written ({w})")));
            }
        }
        Ok(())
    }
}

/// What writing one block did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    pub block: u32,
    /// Erased, programmed, read back identical, the neighbours unchanged.
    pub ok: bool,
    /// The step that failed (empty when `ok`).
    pub failed_step: String,
    pub detail: String,
    /// `(block, SHA-256 before, after)` of the neighbours.
    pub neighbours: Vec<(u32, String, String)>,
    pub erased: bool,
    pub erase_verified: bool,
    pub programmed: u32,
    pub skipped: u32,
    pub expected: String,
    pub readback: String,
    /// `(page in the block, bits that differ)`.
    pub mismatched: Vec<(u32, u32)>,
    /// `(page in the block, errno)`.
    pub read_errors: Vec<(u32, i32)>,
}

fn list<T: std::fmt::Display>(v: &[T]) -> String {
    if v.is_empty() {
        "none".into()
    } else {
        v.iter().map(ToString::to_string).collect::<Vec<_>>().join(",")
    }
}

impl Outcome {
    /// The `End` frame's text.
    pub fn report(&self) -> String {
        let mut s = format!(
            "result={}\nblock={}\nfailed_step={}\ndetail={}\nerase={}\nerase_verified={}\npages_programmed={}\n\
             pages_skipped={}\nexpected_sha256={}\nreadback_sha256={}\nreadback_match={}\nmismatched_pages={}\n\
             readback_errors={}\n",
            if self.ok { "ok" } else { "failed" },
            self.block,
            if self.failed_step.is_empty() { "none" } else { &self.failed_step },
            if self.detail.is_empty() { "none" } else { &self.detail },
            if self.erased { "ok" } else { "no" },
            if self.erase_verified { "yes" } else { "no" },
            self.programmed,
            self.skipped,
            self.expected,
            if self.readback.is_empty() { "none" } else { &self.readback },
            if !self.readback.is_empty() && self.readback == self.expected { "yes" } else { "no" },
            list(&self.mismatched.iter().map(|(p, n)| format!("{p}:{n}")).collect::<Vec<_>>()),
            list(&self.read_errors.iter().map(|(p, e)| format!("{p}:{e}")).collect::<Vec<_>>()),
        );
        for (b, before, after) in &self.neighbours {
            s.push_str(&format!("neighbour{b}_before_sha256={before}\nneighbour{b}_after_sha256={after}\n"));
        }
        s.push_str(&format!("others_unchanged={}\n", if self.others_unchanged() { "yes" } else { "no" }));
        s
    }

    /// The neighbours read the same after as before.
    pub fn others_unchanged(&self) -> bool {
        self.neighbours.iter().all(|(_, a, b)| a == b && !b.is_empty())
    }
}

/// Read a whole block raw: its bytes, or the first page that failed and its errno.
pub fn read_block<F: BlockFlash + ?Sized>(f: &mut F, block: u32) -> Result<Vec<u8>, (u32, i32)> {
    let g = f.geometry();
    let rp = g.raw_page();
    let ppb = g.pages_per_block();
    let mut out = vec![0u8; g.raw_block()];
    for p in 0..ppb {
        f.read_raw(block * ppb + p, &mut out[p as usize * rp..(p as usize + 1) * rp]).map_err(|e| (p, e))?;
    }
    Ok(out)
}

/// SHA-256 (hex) of a block read raw.
pub fn hash_block<F: BlockFlash + ?Sized>(f: &mut F, block: u32) -> Result<String, (u32, i32)> {
    read_block(f, block).map(|b| hex(&sha256(&b)))
}

/// The block's neighbours inside the region.
fn neighbours(block: u32) -> Vec<u32> {
    [block.checked_sub(1), block.checked_add(1)].into_iter().flatten().filter(|b| block_in_window(*b)).collect()
}

/// Writes `block` from `image` (whose SHA-256 must be `expect`) inside `plan`. `Err`: refused,
/// nothing written (the plan unchanged). `Ok`: the outcome; a failure ends the plan.
pub fn write_block<F: BlockFlash + ?Sized>(
    f: &mut F,
    plan: &mut Plan,
    block: u32,
    image: &[u8],
    expect: &[u8; 32],
) -> Result<Outcome, Refusal> {
    let g = f.geometry();
    plan.allows(block)?;
    if image.len() != g.raw_block() {
        return Err(Refusal(format!(
            "the image has {} bytes, a raw block {} ({} pages of {})",
            image.len(),
            g.raw_block(),
            g.pages_per_block(),
            g.raw_page()
        )));
    }
    let got = sha256(image);
    if got != *expect {
        return Err(Refusal(format!("the image's SHA-256 is {}, the computer announced {}", hex(&got), hex(expect))));
    }
    match f.is_bad(block) {
        Ok(false) => {}
        Ok(true) => return Err(Refusal(format!("block {block} is bad in Linux's table: never written"))),
        Err(e) => return Err(Refusal(format!("block {block}: the bad-block table cannot be read (errno {e})"))),
    }
    let mut o = Outcome { block, expected: hex(&got), ..Default::default() };
    for n in neighbours(block) {
        match hash_block(f, n) {
            Ok(h) => o.neighbours.push((n, h, String::new())),
            Err((p, e)) => return Err(Refusal(format!("block {n} page {p} cannot be read (errno {e}): not writing"))),
        }
    }
    let after = |f: &mut F, o: &mut Outcome| {
        for (n, _, a) in o.neighbours.iter_mut() {
            *a = hash_block(f, *n).unwrap_or_else(|(p, e)| format!("unreadable(page {p}, errno {e})"));
        }
    };
    let fail = |plan: &mut Plan, f: &mut F, mut o: Outcome, step: &str, detail: String| {
        o.failed_step = step.into();
        o.detail = detail;
        after(f, &mut o);
        plan.failed = true;
        o
    };

    if let Err(e) = f.erase_block(block) {
        let d = format!("erasing block {block} failed (errno {e}); nothing was programmed");
        return Ok(fail(plan, f, o, "erase", d));
    }
    o.erased = true;
    match read_block(f, block) {
        Ok(b) if is_erased(&b) => o.erase_verified = true,
        Ok(_) => {
            let d = format!("block {block} does not read erased after the erase; nothing was programmed");
            return Ok(fail(plan, f, o, "erase-verify", d));
        }
        Err((p, e)) => {
            let d = format!("block {block} page {p} cannot be read after the erase (errno {e})");
            return Ok(fail(plan, f, o, "erase-verify", d));
        }
    }

    let rp = g.raw_page();
    let ppb = g.pages_per_block();
    for p in 0..ppb {
        let page = &image[p as usize * rp..(p as usize + 1) * rp];
        if is_erased(page) {
            o.skipped += 1;
            continue;
        }
        if let Err(e) = f.program_raw(block * ppb + p, page) {
            o.failed_step = "program".into();
            o.detail = format!("programming page {p} of block {block} failed (errno {e})");
            break;
        }
        o.programmed += 1;
    }

    // Read back, whatever happened above: the owner must know what the block holds now.
    let mut back = vec![0u8; g.raw_block()];
    for p in 0..ppb {
        let out = &mut back[p as usize * rp..(p as usize + 1) * rp];
        if let Err(e) = f.read_raw(block * ppb + p, out) {
            o.read_errors.push((p, e));
            continue;
        }
        let want = &image[p as usize * rp..(p as usize + 1) * rp];
        let bits: u32 = out.iter().zip(want).map(|(a, b)| (a ^ b).count_ones()).sum();
        if bits > 0 {
            o.mismatched.push((p, bits));
        }
    }
    o.readback = hex(&sha256(&back));
    if o.failed_step.is_empty() && (!o.read_errors.is_empty() || !o.mismatched.is_empty()) {
        o.failed_step = "readback".into();
        o.detail = format!(
            "block {block} reads back differently from the image ({} pages differ, {} unreadable)",
            o.mismatched.len(),
            o.read_errors.len()
        );
    }
    after(f, &mut o);
    if o.failed_step.is_empty() && !o.others_unchanged() {
        o.failed_step = "others".into();
        o.detail = format!("a neighbour of block {block} reads differently after the write");
    }
    o.ok = o.failed_step.is_empty();
    plan.written = Some(block);
    if o.ok {
        plan.done += 1;
    } else {
        plan.failed = true;
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flash::FakeFlash;
    use prisme_g2_backup::nand::G2;

    fn block_image(seed: u8, written: &[u32]) -> Vec<u8> {
        let g = G2;
        let mut b = vec![0xFFu8; g.raw_block()];
        for &p in written {
            let at = p as usize * g.raw_page();
            for (i, x) in b[at..at + g.raw_page()].iter_mut().enumerate() {
                *x = (i as u8).wrapping_mul(seed).wrapping_add(p as u8);
            }
        }
        b
    }

    #[test]
    fn plans() {
        assert!(Plan::new(3840, 4095).is_ok());
        assert!(Plan::new(3900, 3900).is_ok());
        for (a, b) in [(3839, 3900), (3840, 4096), (3900, 3899), (0, 3), (4096, 4100)] {
            assert!(Plan::new(a, b).is_err(), "{a}..{b}");
        }
    }

    #[test]
    fn writes_ascending_byte_exact_and_only_the_region() {
        let mut f = FakeFlash::new(G2);
        // HP's data just below the region.
        let hp = block_image(3, &[0, 5, 63]);
        f.put_block(3839, &hp);
        let mut plan = Plan::new(3840, 4095).unwrap();
        for (i, b) in [3840u32, 3841, 3843, 4095].iter().enumerate() {
            let img = block_image(7 + i as u8, &[0, 1, 2, 3, 9]);
            let o = write_block(&mut f, &mut plan, *b, &img, &sha256(&img)).unwrap();
            assert!(o.ok, "{}", o.report());
            assert_eq!((o.programmed, o.skipped), (5, 59));
            assert_eq!(f.block(*b), img);
            assert!(o.report().contains("others_unchanged=yes"));
        }
        // Not ascending, twice, outside the plan: refused, nothing written.
        let img = block_image(1, &[0]);
        let h = sha256(&img);
        for b in [3842u32, 4095, 3839, 4096, 0] {
            assert!(write_block(&mut f, &mut plan, b, &img, &h).is_err(), "{b}");
        }
        assert_eq!(f.erases, vec![3840, 3841, 3843, 4095]);
        assert_eq!(f.refused, 0);
        assert_eq!(f.block(3839), hp, "HP's block untouched");
        assert!(f.pages.keys().all(|p| p / 64 >= 3839));
    }

    #[test]
    fn an_erased_image_only_erases() {
        let mut f = FakeFlash::new(G2);
        f.put_block(3900, &block_image(5, &[0, 1, 2]));
        let img = vec![0xFF; G2.raw_block()];
        let mut plan = Plan::new(3840, 4095).unwrap();
        let o = write_block(&mut f, &mut plan, 3900, &img, &sha256(&img)).unwrap();
        assert!(o.ok && o.erase_verified && o.programmed == 0, "{}", o.report());
        assert!(f.programs.is_empty());
        assert_eq!(f.block(3900), img);
    }

    #[test]
    fn refusals_write_nothing() {
        let mut f = FakeFlash::new(G2);
        f.bad.push(3850);
        let mut plan = Plan::new(3840, 4095).unwrap();
        let img = block_image(1, &[0]);
        let h = sha256(&img);
        assert!(write_block(&mut f, &mut plan, 3841, &img, &[0; 32]).is_err());
        assert!(write_block(&mut f, &mut plan, 3841, &img[..100], &h).is_err());
        assert!(write_block(&mut f, &mut plan, 3850, &img, &h).unwrap_err().0.contains("bad"));
        f.unreadable.push((3842 * 64 + 3, libc::EBADMSG));
        assert!(write_block(&mut f, &mut plan, 3841, &img, &h).unwrap_err().0.contains("cannot be read"));
        assert!(f.erases.is_empty() && f.programs.is_empty());
        assert_eq!(plan.done, 0);
        assert!(!plan.failed);
    }

    #[test]
    fn a_failure_stops_the_plan() {
        let mut f = FakeFlash::new(G2);
        f.stuck_bits.push((3841 * 64 + 2, 100, 3));
        let mut plan = Plan::new(3840, 3845).unwrap();
        for b in [3840u32, 3841] {
            let img = block_image(9, &[0, 1, 2]);
            let o = write_block(&mut f, &mut plan, b, &img, &sha256(&img)).unwrap();
            assert_eq!(o.ok, b != 3841, "{}", o.report());
            if b == 3841 {
                assert_eq!(o.failed_step, "readback");
                assert_eq!(o.mismatched, vec![(2, 1)]);
            }
        }
        assert!(plan.failed);
        let img = block_image(9, &[0]);
        assert!(write_block(&mut f, &mut plan, 3842, &img, &sha256(&img)).is_err());
        assert!(!f.erases.contains(&3842));
        // An erase that fails, a program that fails.
        let mut f = FakeFlash::new(G2);
        f.erase_fails_block = Some(3843);
        let mut plan = Plan::new(3840, 4095).unwrap();
        let o = write_block(&mut f, &mut plan, 3843, &img, &sha256(&img)).unwrap();
        assert_eq!(o.failed_step, "erase");
        assert!(f.programs.is_empty() && plan.failed);
        let mut f = FakeFlash::new(G2);
        f.program_fails = Some((3843 * 64, libc::EIO));
        let mut plan = Plan::new(3840, 4095).unwrap();
        let o = write_block(&mut f, &mut plan, 3843, &img, &sha256(&img)).unwrap();
        assert_eq!(o.failed_step, "program");
        assert!(plan.failed);
    }
}
