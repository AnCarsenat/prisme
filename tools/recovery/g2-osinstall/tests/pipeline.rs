//! The whole Pr1sme install: the calculator's tool (`Server` over a `FakeFlash`, the kit's window
//! 77..4095 and Linux's bad blocks enforced like the kernel) talking to the computer's side over a
//! socket pair. A chip of 200 blocks (the G2's block size).

use std::collections::BTreeMap;
use std::os::unix::net::UnixStream;
use std::thread;

use prisme_g2_backup::nand::{Geometry, G2};
use prisme_g2_install::synth::fcb_payload;
use prisme_g2_layout::structs::Fcb;
use prisme_g2_loader::config::HpStart;
use prisme_g2_loader::osimage::{REGION_BLOCKS, REGION_FIRST, SKIP_BYTES};
use prisme_g2_osinstall::flash::FakeFlash;
use prisme_g2_osinstall::host::{check_info, run, Session};
use prisme_g2_osinstall::image::{build, test_kit, Image};
use prisme_g2_osinstall::serve::Server;

const BLOCKS: u32 = 200;

fn geo() -> Geometry {
    Geometry { size: u64::from(BLOCKS) * u64::from(G2.erasesize), ..G2 }
}

fn image(bad: &[u32]) -> Image {
    let f = Fcb::parse(&fcb_payload(70, 3)).unwrap();
    let cfg = prisme_g2_install::images::config_from(&f, 4, 64, HpStart::Loader).unwrap();
    let mut skip = [0u8; SKIP_BYTES];
    for i in 0..REGION_BLOCKS {
        let b = REGION_FIRST + i as u32;
        if bad.contains(&b) || b >= BLOCKS {
            skip[i / 8] |= 1 << (i % 8);
        }
    }
    build(&test_kit(&[0x55; 2000], 1_200_000), &skip, &f.geometry(), &cfg, prisme_g2_loader::osimage::SLOT_PR1SME)
        .unwrap()
}

/// The calculator: `flash`; runs `f` with a session and Linux's bad blocks.
fn with_calculator<T>(flash: FakeFlash, f: impl FnOnce(&mut Session<'_, UnixStream>, Vec<u32>) -> T) -> (T, FakeFlash) {
    let (mut a, mut b) = UnixStream::pair().unwrap();
    let srv = thread::spawn(move || {
        let mut s = Server::new(flash, String::new());
        let _ = s.serve(&mut b);
        s.flash().clone()
    });
    let mut s = Session::new(&mut a);
    let info = s.hello().unwrap();
    let bad_now = check_info(&info, &geo()).unwrap();
    let out = f(&mut s, bad_now);
    drop(s);
    drop(a);
    (out, srv.join().unwrap())
}

fn hp_chip(bad: &[u32]) -> FakeFlash {
    let g = geo();
    let mut flash = FakeFlash::new(g);
    // HP's boot area (0..11), firmware images (12..76) and storage (77..150).
    for b in 0..150 {
        flash.put_block(b, &vec![(b as u8) ^ 0x3C; g.raw_block()]);
    }
    flash.bad = bad.to_vec();
    flash
}

#[test]
fn the_install_writes_the_image_erases_hps_firmware_and_storage_and_never_blocks_0_to_11_or_a_bad_one() {
    let bad = [100u32, 160];
    let img = image(&bad);
    let before: BTreeMap<u32, Vec<u8>> = (0..12).map(|b| (b, hp_chip(&bad).block(b))).collect();
    let (r, flash) = with_calculator(hp_chip(&bad), |s, bad_now| {
        assert_eq!(bad_now, bad);
        run(s, &geo(), &img.blocks, &bad, &bad_now, true).unwrap()
    });
    assert!(r.ok, "{}", r.text);
    assert!(
        r.text.contains("to erase (HP's firmware images 12..76 and HP OS's storage: GONE after this)"),
        "{}",
        r.text
    );
    assert!(r.log.contains("\n12\terase-hp-firmware\t") && r.log.contains("\n76\terase-hp-firmware\t"));
    assert!(r.log.contains("\tbad\t"), "the plan lists every block");
    for (b, raw) in &before {
        assert_eq!(&flash.block(*b), raw, "block {b} (the loader, the DBBT, 8..11) untouched");
    }
    for b in 12..BLOCKS {
        if bad.contains(&b) {
            continue;
        }
        let want = img.blocks.get(&b).cloned().unwrap_or_else(|| vec![0xFF; geo().raw_block()]);
        assert_eq!(flash.block(b), want, "block {b}");
    }
    assert!(flash.erases.iter().all(|b| *b >= 12 && !bad.contains(b)));
    assert_eq!(flash.refused, 0);
    // Again: nothing to do.
    let n = flash.erases.len();
    let (r2, flash2) = with_calculator(flash, |s, bad_now| run(s, &geo(), &img.blocks, &bad, &bad_now, true).unwrap());
    assert!(r2.ok && r2.written.is_empty() && r2.erased.is_empty(), "{}", r2.text);
    assert_eq!(flash2.erases.len(), n);
}

#[test]
fn without_confirmation_nothing_is_written_and_a_new_bad_block_is_refused() {
    let img = image(&[]);
    let (r, flash) =
        with_calculator(hp_chip(&[]), |s, bad_now| run(s, &geo(), &img.blocks, &[], &bad_now, false).unwrap());
    assert!(r.text.contains("nothing written") && flash.erases.is_empty() && flash.programs.is_empty());
    // The calculator has a bad block the image does not skip: refused.
    let (e, flash) = with_calculator(hp_chip(&[90]), |s, bad_now| run(s, &geo(), &img.blocks, &[], &bad_now, true));
    assert!(e.unwrap_err().contains("not skipped by the image"));
    assert!(flash.erases.is_empty());
}
