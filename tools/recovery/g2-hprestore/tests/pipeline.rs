//! The whole HP restore: the calculator's tool (`Server` over a `FakeFlash`, the kit's window
//! 4..4095 enforced like the kernel) talking to the computer's side over a socket pair, from a
//! synthetic backup. A chip of 64 blocks (the G2's block size).

use std::os::unix::net::UnixStream;
use std::thread;

use prisme_g2_backup::nand::{Geometry, G2};
use prisme_g2_hprestore::flash::FakeFlash;
use prisme_g2_hprestore::host::{check_info, run, synth_backup, Backup, Mode, Session};
use prisme_g2_hprestore::serve::Server;

fn geo() -> Geometry {
    Geometry { size: 64 * u64::from(G2.erasesize), ..G2 }
}

struct Tmp(std::path::PathBuf);
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn tmp(name: &str) -> Tmp {
    let p = std::env::temp_dir().join(format!("hprestore-pipeline-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    Tmp(p)
}

/// The calculator holding `chip` (raw), Linux's bad blocks `bad`; runs `f` with a session.
fn with_calculator<T>(
    chip: &[u8],
    bad: &[u32],
    f: impl FnOnce(&mut Session<'_, UnixStream>, Vec<u32>) -> T,
) -> (T, FakeFlash) {
    let g = geo();
    let mut flash = FakeFlash::new(g);
    for k in 0..g.blocks() {
        flash.put_block(k, &chip[k as usize * g.raw_block()..(k as usize + 1) * g.raw_block()]);
    }
    flash.bad = bad.to_vec();
    let (mut a, mut b) = UnixStream::pair().unwrap();
    let srv = thread::spawn(move || {
        let mut s = Server::new(flash, String::new());
        let _ = s.serve(&mut b);
        s.flash().clone()
    });
    let mut s = Session::new(&mut a);
    let info = s.hello().unwrap();
    let bad_now = check_info(&info, &g).unwrap();
    let out = f(&mut s, bad_now);
    drop(s);
    drop(a);
    (out, srv.join().unwrap())
}

#[test]
fn a_full_restore_writes_only_what_differs_and_never_blocks_0_to_3_or_a_bad_one() {
    let t = tmp("full");
    let written: Vec<u32> = [0u32, 1, 2, 3, 4, 5, 6, 7, 12, 13, 14, 20, 40].to_vec();
    let backup_chip = synth_backup(&t.0, &geo(), &written, &[30], 9).unwrap();
    let b = Backup::open(&t.0, geo()).unwrap();
    let g = geo();
    let rb = g.raw_block();
    // The calculator now: blocks 0..3 the loader's (different), HP's storage partly gone (12, 13
    // erased), foreign data in 50 (the backup's is erased), 20 different, a bad block 30.
    let mut now = backup_chip.clone();
    for k in 0..4usize {
        now[k * rb..(k + 1) * rb].fill(0x11);
    }
    now[12 * rb..14 * rb].fill(0xFF);
    now[50 * rb..51 * rb].fill(0x5A);
    now[20 * rb + 7] ^= 0x40;
    let (r, flash) = with_calculator(&now, &[30], |s, bad| run(s, &b, Mode::Restore, &bad, false, true).unwrap());
    assert!(r.ok, "{}", r.text);
    assert_eq!(r.written, vec![12, 13, 20]);
    assert_eq!(r.erased, vec![50]);
    for k in 4..g.blocks() {
        if k != 30 {
            assert_eq!(flash.block(k), &backup_chip[k as usize * rb..(k as usize + 1) * rb], "block {k}");
        }
    }
    assert_eq!(flash.block(0), vec![0x11; rb], "block 0 (the loader's) untouched");
    assert!(flash.erases.iter().all(|k| *k >= 4 && *k != 30));
    assert_eq!(flash.refused, 0);
    // Again: nothing to do.
    let (r2, flash2) = with_calculator(
        &flash.pages.iter().fold(vec![0xFFu8; rb * 64], |mut c, (p, d)| {
            c[*p as usize * g.raw_page()..(*p as usize + 1) * g.raw_page()].copy_from_slice(d);
            c
        }),
        &[30],
        |s, bad| run(s, &b, Mode::Restore, &bad, false, true).unwrap(),
    );
    assert!(r2.ok && r2.written.is_empty() && r2.erased.is_empty(), "{}", r2.text);
    assert!(flash2.erases.is_empty());
}

#[test]
fn the_proof_rewrites_identical_blocks_and_refuses_otherwise() {
    let t = tmp("proof");
    let written: Vec<u32> = [4u32, 5, 6, 7, 10, 11].to_vec();
    let chip = synth_backup(&t.0, &geo(), &written, &[], 3).unwrap();
    let b = Backup::open(&t.0, geo()).unwrap();
    let (r, flash) = with_calculator(&chip, &[], |s, bad| run(s, &b, Mode::Proof(8, 15), &bad, false, true).unwrap());
    assert!(r.ok, "{}", r.text);
    assert_eq!(r.written, vec![10, 11]);
    assert_eq!(r.erased, vec![8, 9, 12, 13, 14, 15]);
    assert_eq!(flash.erases, (8..=15).collect::<Vec<_>>());
    let rb = geo().raw_block();
    for k in 0..64usize {
        assert_eq!(flash.block(k as u32), &chip[k * rb..(k + 1) * rb]);
    }
    // A block in the range that is no longer the backup's: refused, nothing written.
    let mut now = chip.clone();
    now[11 * rb + 3] ^= 1;
    let (e, flash) = with_calculator(&now, &[], |s, bad| run(s, &b, Mode::Proof(8, 15), &bad, false, true));
    assert!(e.unwrap_err().contains("HP has written there"));
    assert!(flash.erases.is_empty() && flash.programs.is_empty());
    // Not confirmed: the plan only.
    let (r, flash) = with_calculator(&chip, &[], |s, bad| run(s, &b, Mode::Restore, &bad, false, false).unwrap());
    assert!(r.text.contains("nothing written") && flash.erases.is_empty());
}

#[test]
fn another_calculators_backup_is_refused() {
    let t = tmp("other");
    let chip = synth_backup(&t.0, &geo(), &[4, 5, 6, 7, 10], &[], 3).unwrap();
    let b = Backup::open(&t.0, geo()).unwrap();
    let mut now = chip.clone();
    now[5 * geo().raw_block()] ^= 0x80;
    let (e, flash) = with_calculator(&now, &[], |s, bad| run(s, &b, Mode::Restore, &bad, false, true));
    assert!(e.unwrap_err().contains("this calculator's backup"));
    assert!(flash.erases.is_empty());
}
