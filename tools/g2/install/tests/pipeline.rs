//! Install and uninstall without a calculator: the calculator's tool (`pr1sme-nandinstall`'s
//! server) on a fake NAND (`FakeFlash`: erasing sets 0xFF, programming only clears bits, the
//! install kit's window 0..3 enforced) talking to the computer's side over a socket pair, from a
//! synthetic chip shaped like the stock G2's boot area. Install byte-exact in the order 3, 2, 1,
//! 0; an install interrupted after two blocks (block 0 untouched: HP's) and a failed one; the
//! uninstall from each state, byte-exact; every refusal. Never a write outside blocks 0..3.

use std::os::unix::net::UnixStream;
use std::thread;

use prisme_g2_backup::nand::Geometry;
use prisme_g2_install::elf::{Elf, Segment};
use prisme_g2_install::fcb::decode_hp;
use prisme_g2_install::images::{self, BLOCKS, RAW};
use prisme_g2_install::session::{postcheck, precheck, write_plan, Mode, Session};
use prisme_g2_install::{loader, synth};
use prisme_g2_loader::config::HpStart;
use prisme_g2_nandinstall::flash::FakeFlash;
use prisme_g2_nandinstall::serve::Server;

const BLOCKS_ON_CHIP: u32 = 80;
const GEO: Geometry =
    Geometry { size: BLOCKS_ON_CHIP as u64 * 128 * 1024, erasesize: 128 * 1024, writesize: 2048, oobsize: 64 };

fn chip() -> synth::Chip {
    synth::make(&synth::Opts::default())
}

/// A loader ELF stand-in (one segment of code bytes at the loader's entry).
fn elf() -> Elf {
    let data: Vec<u8> = (0..9000u32).map(|i| (i * 13 % 251) as u8).collect();
    Elf {
        entry: loader::ENTRY,
        segments: vec![Segment {
            paddr: loader::ENTRY,
            filesz: data.len() as u32,
            memsz: data.len() as u32 + 64,
            data,
        }],
    }
}

/// A boot-menu ELF stand-in (one segment at the menu's entry, in DRAM).
fn menu_elf() -> Elf {
    let data: Vec<u8> = (0..11000u32).map(|i| (i * 7 % 253) as u8).collect();
    Elf {
        entry: loader::MENU_ENTRY,
        segments: vec![Segment {
            paddr: loader::MENU_ENTRY,
            filesz: data.len() as u32,
            memsz: data.len() as u32 + 64,
            data,
        }],
    }
}

fn boot_blocks(raw: &[u8]) -> Vec<Vec<u8>> {
    (0..BLOCKS as usize).map(|b| raw[b * GEO.raw_block()..(b + 1) * GEO.raw_block()].to_vec()).collect()
}

fn serve(flash: FakeFlash, mut link: UnixStream) -> thread::JoinHandle<FakeFlash> {
    thread::spawn(move || {
        let mut s = Server::new(flash, "mtd_ro=/dev/fake0\nmtd_window=/dev/fake1\n".into());
        let _ = s.serve(&mut link);
        s.flash().clone()
    })
}

/// One session: what the computer reads, decides and writes; returns (ok, plan, flash after).
fn run(
    flash: FakeFlash,
    mode: Mode,
    backup: &[Vec<u8>],
    imgs: &[Vec<u8>],
    stop_after: Option<usize>,
) -> (Result<bool, String>, Vec<u32>, FakeFlash) {
    let (a, b) = UnixStream::pair().unwrap();
    let h = serve(flash, b);
    let mut a = a;
    let hp = decode_hp(&backup[0][..RAW]).unwrap();
    let res = {
        let mut s = Session::new(&mut a);
        let info = s.hello().unwrap();
        prisme_g2_install::session::check_info(&info, &GEO).unwrap();
        let now: Vec<Vec<u8>> = (0..BLOCKS).map(|k| s.raw(&GEO, k).unwrap().0).collect();
        match precheck(mode, &now, backup, Some(imgs), &hp) {
            Err(e) => (Err(e), vec![]),
            Ok((plan, _)) => {
                let targets: Vec<Vec<u8>> = if mode == Mode::Install { imgs.to_vec() } else { backup.to_vec() };
                if plan.is_empty() {
                    (Ok(true), plan)
                } else {
                    let (ok, written, _, _) = write_plan(&mut s, &plan, &targets, stop_after);
                    let (ok2, _) = postcheck(&mut s, &GEO, &written, &targets, &now);
                    (Ok(ok && ok2), plan)
                }
            }
        }
    };
    drop(a);
    (res.0, res.1, h.join().unwrap())
}

fn blocks_now(f: &FakeFlash) -> Vec<Vec<u8>> {
    (0..BLOCKS).map(|b| f.block(b).to_vec()).collect()
}

#[test]
fn install_then_uninstall_byte_exact_in_the_order_3_2_1_0() {
    let c = chip();
    let backup = boot_blocks(&c.raw);
    let img = images::build(&backup, &elf(), HpStart::Loader, false).unwrap();
    let flash = FakeFlash::new(GEO, c.raw.clone());
    let (ok, plan, f) = run(flash, Mode::Install, &backup, &img.blocks, None);
    assert_eq!(ok, Ok(true));
    assert_eq!(plan, vec![3, 2, 1, 0]);
    assert_eq!(blocks_now(&f), img.blocks);
    assert_eq!(f.erases, vec![3, 2, 1, 0]);
    assert_eq!(f.refused, 0);
    assert_eq!(&f.raw[4 * GEO.raw_block()..], &c.raw[4 * GEO.raw_block()..], "nothing past block 3 changed");
    // Installing again is refused (the boot area is not the backup's any more).
    let (ok, _, f) = run(f, Mode::Install, &backup, &img.blocks, None);
    assert!(ok.unwrap_err().contains("not the backup's"));
    assert_eq!(f.erases.len(), 4, "nothing more written");
    // Uninstall: blocks 3, 2, 1, 0 back to the backup, byte for byte.
    let (ok, plan, f) = run(f, Mode::Uninstall { allow_unknown: false }, &backup, &img.blocks, None);
    assert_eq!(ok, Ok(true));
    assert_eq!(plan, vec![3, 2, 1, 0]);
    assert_eq!(f.raw, c.raw, "the whole chip exactly as backed up");
    // Uninstall again: nothing to write.
    let (ok, plan, f) = run(f, Mode::Uninstall { allow_unknown: false }, &backup, &img.blocks, None);
    assert_eq!((ok, plan.len()), (Ok(true), 0));
    assert_eq!(f.erases.len(), 8);
}

#[test]
fn an_interrupted_install_leaves_block_0_to_hp_and_uninstall_repairs_it() {
    let c = chip();
    let backup = boot_blocks(&c.raw);
    let img = images::build(&backup, &elf(), HpStart::Loader, false).unwrap();
    // Stopped after two blocks (a simulated interruption).
    let (ok, _, f) = run(FakeFlash::new(GEO, c.raw.clone()), Mode::Install, &backup, &img.blocks, Some(2));
    assert_eq!(ok, Ok(false));
    assert_eq!(f.erases, vec![3, 2]);
    assert_eq!(f.block(0), &backup[0][..], "block 0: HP's FCB copy, read first by the ROM");
    assert_eq!(f.block(1), &backup[1][..]);
    assert_eq!(f.block(2), &img.blocks[2][..]);
    let (ok, plan, f) = run(f, Mode::Uninstall { allow_unknown: false }, &backup, &img.blocks, None);
    assert_eq!(ok, Ok(true));
    assert_eq!(plan, vec![3, 2], "only the blocks that differ from the backup");
    assert_eq!(f.raw, c.raw);

    // A bit of block 1 that does not program: block 1 fails its read-back, block 0 is untouched.
    let mut flash = FakeFlash::new(GEO, c.raw.clone());
    // A bit the image programs to 0 in block 1, page 2 (a loader page; the backup has 0xFF there).
    let page2 = &img.blocks[1][2 * GEO.raw_page()..3 * GEO.raw_page()];
    let (byte, bit) = (0..GEO.raw_page())
        .flat_map(|i| (0..8u8).map(move |k| (i, k)))
        .find(|&(i, k)| page2[i] & (1 << k) == 0)
        .unwrap();
    flash.stuck_bits.push((64 + 2, byte, bit));
    let (ok, _, f) = run(flash, Mode::Install, &backup, &img.blocks, None);
    assert_eq!(ok, Ok(false));
    assert!(!f.erases.contains(&0));
    assert_eq!(f.block(0), &backup[0][..]);
    // Uninstall: block 1 is ours with one bit off (still readable: the ECC corrects it), so it is
    // recognised; blocks 3, 2, 1 go back to the backup.
    let (ok, plan, f) = run(f, Mode::Uninstall { allow_unknown: false }, &backup, &img.blocks, None);
    assert_eq!(ok, Ok(true));
    assert_eq!(plan, vec![3, 2, 1]);
    assert_eq!(&f.raw[..], &c.raw[..]);

    // A block holding something unknown (neither the backup nor an install of ours): refused
    // unless the owner says so; then put back like the others.
    let mut raw = c.raw.clone();
    for (i, b) in raw[2 * GEO.raw_block()..2 * GEO.raw_block() + 3000].iter_mut().enumerate() {
        *b = (i * 7) as u8;
    }
    let (ok, _, f) =
        run(FakeFlash::new(GEO, raw), Mode::Uninstall { allow_unknown: false }, &backup, &img.blocks, None);
    assert!(ok.unwrap_err().contains("--allow-unknown"));
    assert!(f.erases.is_empty());
    let (ok, plan, f) = run(f, Mode::Uninstall { allow_unknown: true }, &backup, &img.blocks, None);
    assert_eq!(ok, Ok(true));
    assert_eq!(plan, vec![2]);
    assert_eq!(&f.raw[..], &c.raw[..]);
    // All four erased (an accident): only with --allow-unknown.
    let mut raw = c.raw.clone();
    raw[..4 * GEO.raw_block()].fill(0xFF);
    let (ok, _, f) =
        run(FakeFlash::new(GEO, raw), Mode::Uninstall { allow_unknown: false }, &backup, &img.blocks, None);
    assert!(ok.unwrap_err().contains("--allow-unknown"));
    let (ok, plan, f) = run(f, Mode::Uninstall { allow_unknown: true }, &backup, &img.blocks, None);
    assert_eq!((ok, plan), (Ok(true), vec![3, 2, 1, 0]));
    assert_eq!(&f.raw[..], &c.raw[..]);
}

#[test]
fn uninstall_recognises_an_install_with_another_loader_and_refuses_another_calculators_backup() {
    let c = chip();
    let backup = boot_blocks(&c.raw);
    let img = images::build(&backup, &elf(), HpStart::Loader, false).unwrap();
    let (ok, _, f) = run(FakeFlash::new(GEO, c.raw.clone()), Mode::Install, &backup, &img.blocks, None);
    assert_eq!(ok, Ok(true));
    // The computer now has a different loader (another version): its images differ, but the
    // blocks are recognised as an install of ours from this backup.
    let mut e2 = elf();
    e2.segments[0].data[5] ^= 0xff;
    let img2 = images::build(&backup, &e2, HpStart::Loader, false).unwrap();
    assert_ne!(img2.blocks, img.blocks);
    let (ok, plan, f) = run(f, Mode::Uninstall { allow_unknown: false }, &backup, &img2.blocks, None);
    assert_eq!(ok, Ok(true));
    assert_eq!(plan.len(), 4);
    assert_eq!(f.raw, c.raw);
    // Another calculator's backup (another FCB): nothing recognised, nothing written.
    let other = synth::make(&synth::Opts { fw1_pages: 71, ..Default::default() });
    let other_backup = boot_blocks(&other.raw);
    let (ok, _, f) = run(FakeFlash::new(GEO, c.raw.clone()), Mode::Install, &backup, &img.blocks, None);
    assert_eq!(ok, Ok(true));
    let erases = f.erases.len();
    let other_img = images::build(&other_backup, &elf(), HpStart::Loader, false).unwrap();
    let (ok, _, f) = run(f, Mode::Uninstall { allow_unknown: false }, &other_backup, &other_img.blocks, None);
    assert!(ok.unwrap_err().contains("is it this calculator's"));
    assert_eq!(f.erases.len(), erases);
}

#[test]
fn the_calculator_refuses_writes_outside_a_descending_plan() {
    let c = chip();
    let backup = boot_blocks(&c.raw);
    let (a, b) = UnixStream::pair().unwrap();
    let h = serve(FakeFlash::new(GEO, c.raw.clone()), b);
    let mut a = a;
    {
        let mut s = Session::new(&mut a);
        s.hello().unwrap();
        // No plan: refused.
        assert!(s.write(3, &backup[3]).unwrap_err().contains("no plan"));
        // Ascending, outside the window, repeated: refused.
        assert!(s.begin(&[0, 1]).is_err());
        assert!(s.begin(&[4, 3]).is_err());
        assert!(s.begin(&[3, 3]).is_err());
        // Declared 3 then 2: block 2 first is refused, 3 then 2 works, then nothing more.
        s.begin(&[3, 2]).unwrap();
        assert!(s.write(2, &backup[2]).unwrap_err().contains("not the plan's next block"));
        assert!(s.write(3, &backup[3]).is_ok());
        assert!(s.write(0, &backup[0]).unwrap_err().contains("not the plan's next block"));
        assert!(s.write(2, &backup[2]).is_ok());
        assert!(s.write(1, &backup[1]).unwrap_err().contains("no plan"));
        // Reads: blocks 0..3 only.
        assert!(s.hashes(3, 2).is_err());
    }
    drop(a);
    let f = h.join().unwrap();
    assert_eq!(f.erases, vec![3, 2]);
    assert_eq!(f.refused, 0);
    assert_eq!(f.raw, c.raw, "the same bytes written back");
}

#[test]
fn an_uninstall_right_after_an_interrupted_install_needs_no_restart() {
    // One calculator session (the same server): an install interrupted after two blocks (the
    // computer stopped in the middle of its plan), then at once an uninstall, which declares a
    // new plan.
    let c = chip();
    let backup = boot_blocks(&c.raw);
    let img = images::build(&backup, &elf(), HpStart::Loader, false).unwrap();
    let hp = decode_hp(&backup[0][..RAW]).unwrap();
    let (a, b) = UnixStream::pair().unwrap();
    let h = serve(FakeFlash::new(GEO, c.raw.clone()), b);
    let mut a = a;
    {
        let mut s = Session::new(&mut a);
        s.hello().unwrap();
        let now: Vec<Vec<u8>> = (0..BLOCKS).map(|k| s.raw(&GEO, k).unwrap().0).collect();
        let (plan, _) = precheck(Mode::Install, &now, &backup, Some(&img.blocks), &hp).unwrap();
        let (ok, written, ..) = write_plan(&mut s, &plan, &img.blocks, Some(2));
        assert!(!ok);
        assert_eq!(written, vec![3, 2]);
        let now: Vec<Vec<u8>> = (0..BLOCKS).map(|k| s.raw(&GEO, k).unwrap().0).collect();
        let (plan, _) =
            precheck(Mode::Uninstall { allow_unknown: false }, &now, &backup, Some(&img.blocks), &hp).unwrap();
        assert_eq!(plan, vec![3, 2]);
        let (ok, written, text, _) = write_plan(&mut s, &plan, &backup, None);
        assert!(ok, "{text}");
        assert_eq!(written, vec![3, 2]);
        let (ok, text) = postcheck(&mut s, &GEO, &written, &backup, &now);
        assert!(ok, "{text}");
    }
    drop(a);
    let f = h.join().unwrap();
    assert_eq!(f.raw, c.raw);
}

/// `--menu-on-reset` (phase 4b) changes the configuration block's words 19..21 only: without it,
/// the images are the 4a images byte for byte.
#[test]
fn menu_on_reset_changes_only_the_configuration_block() {
    use prisme_g2_loader::config::{Config, ResetRule, LEN, OFFSET};
    let c = chip();
    let backup = boot_blocks(&c.raw);
    let plain = images::build(&backup, &elf(), HpStart::Loader, false).unwrap();
    let off = images::build_with(&backup, &elf(), None, HpStart::Loader, None, false).unwrap();
    assert_eq!(plain.blocks, off.blocks);
    assert_eq!(plain.loader.bytes, off.loader.bytes);
    let rule = ResetRule::parse("srsr:8:8").unwrap();
    let on = images::build_with(&backup, &elf(), None, HpStart::Loader, Some(rule), false).unwrap();
    assert_eq!(on.config.menu_on_reset, Some(rule));
    let (a, b) = (&plain.loader.bytes, &on.loader.bytes);
    assert_eq!(a.len(), b.len());
    let differ: Vec<usize> = (0..a.len()).filter(|i| a[*i] != b[*i]).collect();
    assert!(!differ.is_empty() && differ.iter().all(|i| (OFFSET + 19 * 4..OFFSET + LEN).contains(i)), "{differ:?}");
    assert_eq!(Config::decode(&b[OFFSET..OFFSET + LEN]).unwrap().menu_on_reset, Some(rule));
}

/// The boot menu's image (phase 4b's second stage): in pages 16.. of each of blocks 0..3, named in
/// the configuration block (page, pages, hash); the first stage unchanged otherwise. Installed
/// and uninstalled byte-exact; an install with a menu is recognised by an uninstall made with
/// another version (or none).
#[test]
fn the_menu_image_goes_after_the_first_stage_and_uninstalls() {
    use prisme_g2_loader::config::{Config, MenuRef, LEN, OFFSET};
    let c = chip();
    let backup = boot_blocks(&c.raw);
    let plain = images::build(&backup, &elf(), HpStart::Loader, false).unwrap();
    let m = images::build_with(&backup, &elf(), Some(&menu_elf()), HpStart::Loader, None, false).unwrap();
    let menu = m.menu.as_ref().unwrap();
    assert_eq!(menu.pages, 7);
    assert_eq!(m.config.menu, Some(MenuRef { page: 16, pages: 7, hash: menu.hash }));
    assert_eq!(Config::decode(&m.loader.bytes[OFFSET..OFFSET + LEN]).unwrap().menu, m.config.menu);
    for k in 0..BLOCKS as usize {
        let (a, b) = (&plain.blocks[k], &m.blocks[k]);
        // Pages 0..15: the same but the loader's configuration block (page 1); 16..22 the menu.
        for p in 0..64 {
            let (x, y) = (&a[p * RAW..(p + 1) * RAW], &b[p * RAW..(p + 1) * RAW]);
            match p {
                1 => assert_ne!(x, y),
                16..=22 => assert!(x.iter().all(|v| *v == 0xFF) && y.iter().any(|v| *v != 0xFF)),
                _ => assert_eq!(x, y, "block {k} page {p}"),
            }
        }
    }
    let (ok, plan, f) = run(FakeFlash::new(GEO, c.raw.clone()), Mode::Install, &backup, &m.blocks, None);
    assert_eq!((ok, plan), (Ok(true), vec![3, 2, 1, 0]));
    assert_eq!(blocks_now(&f), m.blocks);
    // An uninstall that knows another loader (no menu): the blocks are recognised as ours.
    let (ok, plan, f) = run(f, Mode::Uninstall { allow_unknown: false }, &backup, &plain.blocks, None);
    assert_eq!((ok, plan.len()), (Ok(true), 4));
    assert_eq!(f.raw, c.raw);
}
