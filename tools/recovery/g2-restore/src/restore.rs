//! The restore itself, on the calculator: one block, from an image the computer sent.
//!
//! 1. Refuse anything but the window block, an image of exactly one raw block, and an image
//!    whose SHA-256 is the one the computer announced.
//! 2. Hash blocks 0..2 (the other FCB copies) and the window block, raw, before. A block that
//!    cannot be read stops everything before any write.
//! 3. Erase the window block; check it reads erased.
//! 4. Program every page of the image that is not all 0xFF, raw (data and spare exactly as
//!    stored: no ECC computed, no block-mark swap); pages all 0xFF are left erased, as a NAND
//!    writer must.
//! 5. Read the block back raw, compare it with the image byte for byte.
//! 6. Hash blocks 0..2 again: they must not have changed.
//!
//! The result is `key=value` lines ([`Outcome::report`]); a failure at any step stops the steps
//! after it and says which.

use prisme_g2_backup::sha256::{hex, sha256};

use crate::flash::BlockFlash;
use crate::window::{is_erased, GUARD_BLOCKS, WINDOW_BLOCK};

/// Why a restore was refused before anything was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal(pub String);

/// What a restore did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Every step succeeded, the block reads back as the image, blocks 0..2 unchanged.
    pub ok: bool,
    /// The step that failed (empty when `ok`).
    pub failed_step: String,
    /// The window block's SHA-256 before the erase.
    pub before: String,
    /// Blocks 0..2: SHA-256 before.
    pub guards_before: Vec<String>,
    /// Blocks 0..2: SHA-256 after (empty if not reached).
    pub guards_after: Vec<String>,
    /// The erase succeeded.
    pub erased: bool,
    /// The erased block read all 0xFF.
    pub erase_verified: bool,
    /// Pages programmed.
    pub programmed: u32,
    /// Pages left erased (all 0xFF in the image).
    pub skipped: u32,
    /// SHA-256 of the image.
    pub expected: String,
    /// SHA-256 of the block read back (empty if not reached).
    pub readback: String,
    /// `(page in the block, bits that differ)` of the pages that read back differently.
    pub mismatched: Vec<(u32, u32)>,
    /// `(page in the block, errno)`: pages that could not be read back.
    pub read_errors: Vec<(u32, i32)>,
    /// Free text for the failure.
    pub detail: String,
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
        let pairs = |v: &[(u32, u32)]| list(&v.iter().map(|(p, n)| format!("{p}:{n}")).collect::<Vec<_>>());
        let mut s = format!(
            "result={}\nfailed_step={}\ndetail={}\nblock={WINDOW_BLOCK}\nblock_before_sha256={}\nerase={}\n\
             erase_verified={}\npages_programmed={}\npages_skipped={}\nexpected_sha256={}\nreadback_sha256={}\n\
             readback_match={}\nmismatched_pages={}\nreadback_errors={}\n",
            if self.ok { "ok" } else { "failed" },
            if self.failed_step.is_empty() { "none" } else { &self.failed_step },
            if self.detail.is_empty() { "none" } else { &self.detail },
            self.before,
            if self.erased { "ok" } else { "no" },
            if self.erase_verified { "yes" } else { "no" },
            self.programmed,
            self.skipped,
            self.expected,
            if self.readback.is_empty() { "none" } else { &self.readback },
            if !self.readback.is_empty() && self.readback == self.expected { "yes" } else { "no" },
            pairs(&self.mismatched),
            list(&self.read_errors.iter().map(|(p, e)| format!("{p}:{e}")).collect::<Vec<_>>()),
        );
        for (i, b) in GUARD_BLOCKS.iter().enumerate() {
            s.push_str(&format!("block{b}_before_sha256={}\n", self.guards_before.get(i).map_or("none", |x| x)));
            s.push_str(&format!("block{b}_after_sha256={}\n", self.guards_after.get(i).map_or("none", |x| x)));
        }
        let unchanged = self.guards_after.len() == GUARD_BLOCKS.len() && self.guards_after == self.guards_before;
        s.push_str(&format!("blocks_0_2_unchanged={}\n", if unchanged { "yes" } else { "no" }));
        s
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

/// Restore `block` from `image` (whose SHA-256 must be `expect`). `Err`: refused, nothing
/// written. `Ok`: the outcome, successful or not.
pub fn restore<F: BlockFlash + ?Sized>(
    f: &mut F,
    block: u32,
    image: &[u8],
    expect: &[u8; 32],
) -> Result<Outcome, Refusal> {
    let g = f.geometry();
    if block != WINDOW_BLOCK {
        return Err(Refusal(format!("block {block} is not the write window (block {WINDOW_BLOCK} only)")));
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
    let mut o = Outcome { expected: hex(&got), ..Default::default() };
    for b in GUARD_BLOCKS {
        match hash_block(f, b) {
            Ok(h) => o.guards_before.push(h),
            Err((p, e)) => return Err(Refusal(format!("block {b} page {p} cannot be read (errno {e}): not writing"))),
        }
    }
    o.before = hash_block(f, block)
        .map_err(|(p, e)| Refusal(format!("block {block} page {p} cannot be read (errno {e}): not writing")))?;

    // Erase, and check the block reads erased.
    if let Err(e) = f.erase_block(block) {
        o.failed_step = "erase".into();
        o.detail = format!("erasing block {block} failed (errno {e}); nothing was programmed");
        guards_after(f, &mut o);
        return Ok(o);
    }
    o.erased = true;
    match read_block(f, block) {
        Ok(b) if is_erased(&b) => o.erase_verified = true,
        Ok(_) => {
            o.failed_step = "erase-verify".into();
            o.detail = format!("block {block} does not read erased after the erase; nothing was programmed");
            guards_after(f, &mut o);
            return Ok(o);
        }
        Err((p, e)) => {
            o.failed_step = "erase-verify".into();
            o.detail = format!("block {block} page {p} cannot be read after the erase (errno {e})");
            guards_after(f, &mut o);
            return Ok(o);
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
    guards_after(f, &mut o);
    if o.failed_step.is_empty() && o.guards_after != o.guards_before {
        o.failed_step = "guards".into();
        o.detail = "a block among 0..2 reads differently after the restore".into();
    }
    o.ok = o.failed_step.is_empty();
    Ok(o)
}

fn guards_after<F: BlockFlash + ?Sized>(f: &mut F, o: &mut Outcome) {
    o.guards_after = GUARD_BLOCKS
        .iter()
        .map(|b| hash_block(f, *b).unwrap_or_else(|(p, e)| format!("unreadable(page {p}, errno {e})")))
        .collect();
}
