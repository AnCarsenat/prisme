//! Writing blocks of the boot area, on the calculator: one block at a time, inside a plan.
//!
//! A **plan** ([`Plan`]) is the list of blocks the computer declared (`BEGIN 3210`): 1 to 4
//! blocks of the window, strictly descending (install and uninstall both write block 3 first and
//! block 0 last, so that while any block is being rewritten, a block the ROM reads before it
//! still holds a whole FCB). Each block is then written by [`write_block`]:
//!
//! 1. refuse anything but the plan's next block, an image of exactly one raw block, and an image
//!    whose SHA-256 is the one announced;
//! 2. hash the four blocks, raw (a block that cannot be read stops everything before any write);
//! 3. erase the block; check it reads erased;
//! 4. program every page of the image that is not all 0xFF, raw (data and spare exactly as
//!    given: no ECC computed, no block-mark swap); all-0xFF pages are left erased;
//! 5. read the block back raw and compare it with the image byte for byte;
//! 6. hash the other three blocks again: they must not have changed.
//!
//! The first failure ends the plan ([`Plan::failed`]): no later block (block 0 last) is touched.

use prisme_g2_backup::sha256::{hex, sha256};

use crate::flash::BlockFlash;
use crate::window::{block_in_window, is_erased, READABLE_BLOCKS};

/// Why a request was refused before anything was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal(pub String);

/// A declared plan and how far it went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The blocks, in the order they are written.
    pub blocks: Vec<u32>,
    /// Blocks written and verified so far.
    pub done: usize,
    /// A block failed: the plan is over, nothing more is written in it.
    pub failed: bool,
}

impl Plan {
    /// Checks a declared plan: 1 to 4 blocks of the window, strictly descending.
    pub fn new(blocks: &[u32]) -> Result<Plan, Refusal> {
        if blocks.is_empty() || blocks.len() > READABLE_BLOCKS as usize {
            return Err(Refusal(format!("a plan has 1 to {READABLE_BLOCKS} blocks, not {}", blocks.len())));
        }
        if let Some(b) = blocks.iter().find(|b| !block_in_window(**b)) {
            return Err(Refusal(format!("block {b} is outside the write window (blocks 0..3)")));
        }
        if blocks.windows(2).any(|w| w[0] <= w[1]) {
            return Err(Refusal(format!(
                "the plan {blocks:?} is not strictly descending (block 3 first, block 0 last)"
            )));
        }
        Ok(Plan { blocks: blocks.to_vec(), done: 0, failed: false })
    }

    /// The block the plan expects next, if any.
    pub fn next(&self) -> Option<u32> {
        if self.failed {
            None
        } else {
            self.blocks.get(self.done).copied()
        }
    }

    /// The plan is over (all written, or failed).
    pub fn over(&self) -> bool {
        self.next().is_none()
    }
}

/// What writing one block did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    pub block: u32,
    /// Erased, programmed, read back identical, the other blocks unchanged.
    pub ok: bool,
    /// The step that failed (empty when `ok`).
    pub failed_step: String,
    pub detail: String,
    /// SHA-256 of blocks 0..3 before (raw).
    pub before: Vec<String>,
    /// SHA-256 of blocks 0..3 after (raw; empty if not reached).
    pub after: Vec<String>,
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
        for b in 0..READABLE_BLOCKS as usize {
            s.push_str(&format!("block{b}_before_sha256={}\n", self.before.get(b).map_or("none", |x| x)));
            s.push_str(&format!("block{b}_after_sha256={}\n", self.after.get(b).map_or("none", |x| x)));
        }
        s.push_str(&format!("others_unchanged={}\n", if self.others_unchanged() { "yes" } else { "no" }));
        s
    }

    /// The three other blocks read the same after as before.
    pub fn others_unchanged(&self) -> bool {
        self.after.len() == READABLE_BLOCKS as usize
            && self.before.len() == READABLE_BLOCKS as usize
            && (0..READABLE_BLOCKS as usize).all(|b| b == self.block as usize || self.before[b] == self.after[b])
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

fn hashes_after<F: BlockFlash + ?Sized>(f: &mut F, o: &mut Outcome) {
    o.after = (0..READABLE_BLOCKS)
        .map(|b| hash_block(f, b).unwrap_or_else(|(p, e)| format!("unreadable(page {p}, errno {e})")))
        .collect();
}

/// Writes the plan's next block from `image` (whose SHA-256 must be `expect`). `Err`: refused,
/// nothing written (the plan unchanged). `Ok`: the outcome; a failure ends the plan.
pub fn write_block<F: BlockFlash + ?Sized>(
    f: &mut F,
    plan: &mut Plan,
    block: u32,
    image: &[u8],
    expect: &[u8; 32],
) -> Result<Outcome, Refusal> {
    let g = f.geometry();
    match plan.next() {
        Some(b) if b == block => {}
        Some(b) => return Err(Refusal(format!("block {block} is not the plan's next block ({b})"))),
        None => return Err(Refusal("no plan in progress (BEGIN first; a failed plan writes nothing more)".into())),
    }
    if !block_in_window(block) {
        return Err(Refusal(format!("block {block} is outside the write window (blocks 0..3)")));
    }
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
    let mut o = Outcome { block, expected: hex(&got), ..Default::default() };
    for b in 0..READABLE_BLOCKS {
        match hash_block(f, b) {
            Ok(h) => o.before.push(h),
            Err((p, e)) => return Err(Refusal(format!("block {b} page {p} cannot be read (errno {e}): not writing"))),
        }
    }
    let fail = |plan: &mut Plan, f: &mut F, mut o: Outcome, step: &str, detail: String| {
        o.failed_step = step.into();
        o.detail = detail;
        hashes_after(f, &mut o);
        plan.failed = true;
        o
    };

    // Erase, and check the block reads erased.
    if let Err(e) = f.erase_block(block) {
        return Ok(fail(
            plan,
            f,
            o,
            "erase",
            format!("erasing block {block} failed (errno {e}); nothing was programmed"),
        ));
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

    // Program the pages that are not erased in the image.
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
    hashes_after(f, &mut o);
    if o.failed_step.is_empty() && !o.others_unchanged() {
        o.failed_step = "others".into();
        o.detail = format!("a block other than {block} reads differently after the write");
    }
    o.ok = o.failed_step.is_empty();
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
    use prisme_g2_backup::nand::Geometry;

    /// A small chip: 16 blocks of 64 pages of 2048 + 64 bytes.
    fn geo() -> Geometry {
        Geometry { size: 16 * (128 << 10), erasesize: 128 << 10, writesize: 2048, oobsize: 64 }
    }

    fn block_image(seed: u8, written: &[u32]) -> Vec<u8> {
        let g = geo();
        let mut b = vec![0xFFu8; g.raw_block()];
        for &p in written {
            let at = p as usize * g.raw_page();
            for (i, x) in b[at..at + g.raw_page()].iter_mut().enumerate() {
                *x = (i as u8).wrapping_mul(seed).wrapping_add(p as u8);
            }
        }
        b
    }

    fn chip() -> FakeFlash {
        let g = geo();
        let mut raw = vec![0xFFu8; g.raw_block() * 16];
        for b in 0..4usize {
            let img = block_image(3, &[0]);
            raw[b * g.raw_block()..(b + 1) * g.raw_block()].copy_from_slice(&img);
        }
        FakeFlash::new(g, raw)
    }

    #[test]
    fn plans() {
        assert!(Plan::new(&[3, 2, 1, 0]).is_ok());
        assert!(Plan::new(&[2, 0]).is_ok());
        assert!(Plan::new(&[0]).is_ok());
        for bad in [&[][..], &[0, 1][..], &[3, 3][..], &[4, 3][..], &[3, 2, 1, 0, 0][..], &[1, 2][..]] {
            assert!(Plan::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn writes_3_2_1_0_byte_exact() {
        let mut f = chip();
        let mut plan = Plan::new(&[3, 2, 1, 0]).unwrap();
        for (i, b) in [3u32, 2, 1, 0].iter().enumerate() {
            let img = block_image(7 + i as u8, &[0, 1, 2, 3, 9]);
            let o = write_block(&mut f, &mut plan, *b, &img, &sha256(&img)).unwrap();
            assert!(o.ok, "{}", o.report());
            assert_eq!(o.programmed, 5);
            assert_eq!(o.skipped, 59);
            assert_eq!(f.block(*b), &img[..]);
            assert!(o.report().contains("others_unchanged=yes"));
        }
        assert!(plan.over() && !plan.failed);
        assert_eq!(f.erases, vec![3, 2, 1, 0]);
        assert_eq!(f.refused, 0);
        // Nothing past the window was touched.
        assert!(f.raw[4 * geo().raw_block()..].iter().all(|b| *b == 0xFF));
    }

    #[test]
    fn refusals_write_nothing() {
        let mut f = chip();
        let mut plan = Plan::new(&[3, 2, 1, 0]).unwrap();
        let img = block_image(1, &[0]);
        let h = sha256(&img);
        // Not the next block.
        assert!(write_block(&mut f, &mut plan, 0, &img, &h).is_err());
        // Wrong hash, wrong length.
        assert!(write_block(&mut f, &mut plan, 3, &img, &[0; 32]).is_err());
        assert!(write_block(&mut f, &mut plan, 3, &img[..100], &h).is_err());
        assert!(f.erases.is_empty() && f.programs.is_empty());
        assert_eq!(plan.done, 0);
        assert!(!plan.failed);
        // A block of the chip that cannot be read: nothing written.
        f.unreadable.push((70, libc::EBADMSG));
        assert!(write_block(&mut f, &mut plan, 3, &img, &h).unwrap_err().0.contains("cannot be read"));
        assert!(f.erases.is_empty());
    }

    #[test]
    fn a_failure_stops_the_plan_before_block_0() {
        // A bit that does not program in block 1: block 1 fails its read-back, block 0 untouched.
        let mut f = chip();
        let before0 = f.block(0).to_vec();
        f.stuck_bits.push((64 + 2, 100, 3));
        let mut plan = Plan::new(&[3, 2, 1, 0]).unwrap();
        for b in [3u32, 2, 1] {
            let img = block_image(9, &[0, 1, 2]);
            let o = write_block(&mut f, &mut plan, b, &img, &sha256(&img)).unwrap();
            assert_eq!(o.ok, b != 1, "{}", o.report());
            if b == 1 {
                assert_eq!(o.failed_step, "readback");
                assert_eq!(o.mismatched, vec![(2, 1)]);
            }
        }
        assert!(plan.failed && plan.over());
        let img = block_image(9, &[0]);
        assert!(write_block(&mut f, &mut plan, 0, &img, &sha256(&img)).is_err());
        assert_eq!(f.block(0), &before0[..], "block 0 untouched: HP's FCB copy 0");
        assert!(!f.erases.contains(&0));
        // An erase that fails: nothing programmed, the plan over.
        let mut f = chip();
        f.erase_fails_block = Some(3);
        let mut plan = Plan::new(&[3, 2]).unwrap();
        let o = write_block(&mut f, &mut plan, 3, &img, &sha256(&img)).unwrap();
        assert_eq!(o.failed_step, "erase");
        assert!(f.programs.is_empty());
        assert!(plan.failed);
        // A program that fails.
        let mut f = chip();
        f.program_fails = Some((3 * 64, libc::EIO));
        let mut plan = Plan::new(&[3]).unwrap();
        let o = write_block(&mut f, &mut plan, 3, &img, &sha256(&img)).unwrap();
        assert_eq!(o.failed_step, "program");
        assert!(plan.failed);
    }
}
