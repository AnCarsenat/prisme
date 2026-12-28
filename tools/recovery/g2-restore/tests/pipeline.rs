//! The whole restore without a calculator: the calculator's tool (`serve`) on a fake NAND
//! (`FakeFlash`: erasing sets 0xFF, programming only clears bits, the kernel's window enforced)
//! talking to the computer's side over a socket pair, from a synthetic backup folder. Faults: a
//! bit that does not program (the read-back must catch it), an erase that fails (nothing may be
//! programmed), a page that fails to program, a damaged image frame, and every request that must
//! be refused. Never a write outside block 3.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread;

use prisme_g2_backup::nand::Geometry;
use prisme_g2_backup::proto::{kv, Frame, Kind};
use prisme_g2_backup::sha256::{hex, sha256};
use prisme_g2_restore::backup::{extract, Extracted};
use prisme_g2_restore::flash::FakeFlash;
use prisme_g2_restore::host::{check_after, check_before, Session};
use prisme_g2_restore::serve::Server;
use prisme_g2_restore::window::WINDOW_BLOCK;

const GEO: Geometry = Geometry { size: 8 * 128 * 1024, erasesize: 128 * 1024, writesize: 2048, oobsize: 64 };

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("prisme-g2-restore-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A synthetic chip: blocks 0..2 like FCB blocks (page 0 written, marker byte 0x00, the rest
/// erased), block 3 likewise plus pages 5 and 63, the other blocks pseudo-random or erased.
fn chip() -> Vec<u8> {
    let rp = GEO.raw_page();
    let ppb = GEO.pages_per_block() as usize;
    let mut raw = vec![0xFFu8; GEO.raw_block() * GEO.blocks() as usize];
    let mut x = 0x1234_5678u32;
    let mut rnd = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as u8
    };
    for b in 0..4usize {
        let mut pages = vec![0usize];
        if b == 3 {
            pages.extend([5, 63]);
        }
        for p in pages {
            let page = &mut raw[(b * ppb + p) * rp..(b * ppb + p + 1) * rp];
            for v in page.iter_mut() {
                *v = rnd();
            }
            page[2048] = 0x00;
        }
    }
    for v in raw[5 * GEO.raw_block()..6 * GEO.raw_block()].iter_mut() {
        *v = rnd();
    }
    raw
}

/// A backup folder of `raw`, as `tools/g2/backup` writes it (`nand-raw.bin`, `blocks.tsv`).
fn backup_dir(name: &str, raw: &[u8]) -> PathBuf {
    let d = tmp(name);
    std::fs::write(d.join("nand-raw.bin"), raw).unwrap();
    let mut tsv = "block\tbad\tread_errors_pass1\tread_errors_pass2\tsha256_pass1\tsha256_pass2\tnote\n".to_string();
    for (b, blk) in raw.chunks(GEO.raw_block()).enumerate() {
        let h = hex(&sha256(blk));
        tsv.push_str(&format!("{b}\t{}\t0\t0\t{h}\t{h}\t\n", u8::from(b < 4)));
    }
    std::fs::write(d.join("blocks.tsv"), tsv).unwrap();
    d
}

fn serve(flash: FakeFlash, mut link: UnixStream) -> thread::JoinHandle<FakeFlash> {
    thread::spawn(move || {
        let mut s = Server::new(flash, "mtd_ro=/dev/fake0\nmtd_window=/dev/fake1\n".into());
        let _ = s.serve(&mut link);
        s.flash().clone()
    })
}

struct Run {
    flash: FakeFlash,
    report: Result<Vec<(String, String)>, String>,
    after_ok: Option<bool>,
}

/// The computer's whole sequence (`prisme-g2-restore restore`) against a fake calculator.
fn run(flash: FakeFlash, backup: &Extracted) -> Run {
    let (mut a, b) = UnixStream::pair().unwrap();
    let h = serve(flash, b);
    let mut s = Session::new(&mut a);
    let info = s.hello().unwrap();
    check_before(&info, backup, &GEO).unwrap();
    let report = s.restore(WINDOW_BLOCK, &backup.image);
    let after_ok = report.as_ref().ok().map(|r| {
        let hashes = s.hashes(0, 4).unwrap();
        let (raw, st) = s.raw(&GEO, WINDOW_BLOCK).unwrap();
        let (ok, summary) = check_after(r, &hashes, &raw, &st, backup);
        eprintln!("{summary}");
        ok
    });
    drop(s);
    drop(a);
    Run { flash: h.join().unwrap(), report, after_ok }
}

fn get<'a>(r: &'a [(String, String)], k: &str) -> &'a str {
    kv(r, k).unwrap_or_else(|| panic!("no {k} in {r:?}"))
}

fn window_only(f: &FakeFlash) {
    assert_eq!(f.refused, 0, "a write outside the window was attempted");
    assert!(f.erases.iter().all(|b| *b == WINDOW_BLOCK), "{:?}", f.erases);
    assert!(f.programs.iter().all(|p| (192..256).contains(p)), "{:?}", f.programs);
}

#[test]
fn block_3_is_restored_byte_for_byte_and_nothing_else_changes() {
    let raw = chip();
    let dir = backup_dir("same", &raw);
    let backup = extract(&dir, &GEO, 3).unwrap();
    let r = run(FakeFlash::new(GEO, raw.clone()), &backup);
    let rep = r.report.unwrap();
    assert_eq!(get(&rep, "result"), "ok", "{rep:?}");
    assert_eq!(get(&rep, "erase"), "ok");
    assert_eq!(get(&rep, "erase_verified"), "yes");
    assert_eq!(get(&rep, "pages_programmed"), "3");
    assert_eq!(get(&rep, "pages_skipped"), "61");
    assert_eq!(get(&rep, "readback_match"), "yes");
    assert_eq!(get(&rep, "readback_sha256"), backup.sha256);
    assert_eq!(get(&rep, "blocks_0_2_unchanged"), "yes");
    assert_eq!(r.after_ok, Some(true));
    // One erase of block 3, three page programs inside it; the chip is exactly as before.
    assert_eq!(r.flash.erases, vec![3]);
    assert_eq!(r.flash.programs, vec![192, 197, 255]);
    window_only(&r.flash);
    assert_eq!(r.flash.raw, raw, "the visible effect of the restore is none");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_block_that_changed_is_put_back_from_the_backup() {
    // The fake calculator's block 3 differs from the backup only for this test (the real host
    // refuses that case: check_before). The restore itself must put the backup's bytes back.
    let raw = chip();
    let dir = backup_dir("changed", &raw);
    let backup = extract(&dir, &GEO, 3).unwrap();
    let mut other = raw.clone();
    other[3 * GEO.raw_block() + 100] ^= 0xFF;
    other[3 * GEO.raw_block() + 10 * GEO.raw_page()] = 0;
    let (mut a, b) = UnixStream::pair().unwrap();
    let h = serve(FakeFlash::new(GEO, other), b);
    let mut s = Session::new(&mut a);
    let info = s.hello().unwrap();
    let refused = check_before(&info, &backup, &GEO).unwrap_err();
    assert!(refused.contains("[3] read differently from the backup"), "{refused}");
    let rep = s.restore(3, &backup.image).unwrap();
    assert_eq!(get(&rep, "result"), "ok", "{rep:?}");
    drop(s);
    drop(a);
    let f = h.join().unwrap();
    assert_eq!(f.block(3), backup.image.as_slice());
    window_only(&f);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_bit_that_does_not_program_is_caught_by_the_read_back() {
    let raw = chip();
    let dir = backup_dir("flip", &raw);
    let backup = extract(&dir, &GEO, 3).unwrap();
    let mut f = FakeFlash::new(GEO, raw);
    // A cell of page 5 that stays 1: find a bit that the image programs to 0.
    let byte = (0..2112).find(|i| backup.image[5 * 2112 + i] & 1 == 0).unwrap();
    f.stuck_bits.push((3 * 64 + 5, byte, 0));
    let r = run(f, &backup);
    let rep = r.report.unwrap();
    assert_eq!(get(&rep, "result"), "failed");
    assert_eq!(get(&rep, "failed_step"), "readback");
    assert_eq!(get(&rep, "mismatched_pages"), "5:1");
    assert_eq!(get(&rep, "readback_match"), "no");
    assert_eq!(r.after_ok, Some(false), "the computer's own read-back must fail too");
    window_only(&r.flash);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_failed_erase_programs_nothing() {
    let raw = chip();
    let dir = backup_dir("erase", &raw);
    let backup = extract(&dir, &GEO, 3).unwrap();
    let mut f = FakeFlash::new(GEO, raw);
    f.erase_fails = Some(libc::EIO);
    let r = run(f, &backup);
    let rep = r.report.unwrap();
    assert_eq!(get(&rep, "result"), "failed");
    assert_eq!(get(&rep, "failed_step"), "erase");
    assert_eq!(get(&rep, "erase"), "no");
    assert_eq!(get(&rep, "pages_programmed"), "0");
    assert_eq!(get(&rep, "blocks_0_2_unchanged"), "yes");
    assert!(r.flash.programs.is_empty());
    assert_eq!(r.after_ok, Some(false));
    window_only(&r.flash);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_failed_program_stops_and_is_reported() {
    let raw = chip();
    let dir = backup_dir("prog", &raw);
    let backup = extract(&dir, &GEO, 3).unwrap();
    let mut f = FakeFlash::new(GEO, raw);
    f.program_fails = Some((3 * 64 + 5, libc::EIO));
    let r = run(f, &backup);
    let rep = r.report.unwrap();
    assert_eq!(get(&rep, "failed_step"), "program");
    assert_eq!(get(&rep, "pages_programmed"), "1");
    assert_eq!(r.flash.programs, vec![192, 197]);
    assert_eq!(r.after_ok, Some(false));
    window_only(&r.flash);
    std::fs::remove_dir_all(dir).unwrap();
}

fn raw_exchange(link: &mut UnixStream, bytes: &[u8]) {
    link.write_all(bytes).unwrap();
    link.flush().unwrap();
}

#[test]
fn every_other_write_request_is_refused_and_nothing_is_written() {
    let raw = chip();
    let image = raw[3 * GEO.raw_block()..4 * GEO.raw_block()].to_vec();
    let (mut a, b) = UnixStream::pair().unwrap();
    let h = serve(FakeFlash::new(GEO, raw.clone()), b);
    let mut s = Session::new(&mut a);
    // Another block, through the host's own call (the device refuses it too).
    let e = s.restore(2, &raw[2 * GEO.raw_block()..3 * GEO.raw_block()]).unwrap_err();
    assert!(e.contains("block 2 is not the write window"), "{e}");
    let e = s.restore(4, &raw[4 * GEO.raw_block()..5 * GEO.raw_block()]).unwrap_err();
    assert!(e.contains("block 4 is not the write window"), "{e}");
    // Reads beyond blocks 0..3.
    assert!(s.hashes(3, 2).unwrap_err().contains("only blocks 0..3"));
    assert!(s.hashes(0, 4).is_ok());
    drop(s);
    // An image that is not the one announced; a damaged frame; a frame for another block;
    // an image of the wrong length.
    let good = sha256(&image);
    let mut fr = prisme_g2_backup::link::FrameReader::default();
    let mut expect_refusal = |line: String, frame: Vec<u8>, needle: &str| {
        raw_exchange(&mut a, line.as_bytes());
        let ready = fr.next(&mut a, std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(ready.kind, Kind::Info, "{ready:?}");
        raw_exchange(&mut a, &frame);
        let ans = fr.next(&mut a, std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(ans.kind, Kind::Error, "{ans:?}");
        let t = String::from_utf8_lossy(&ans.payload).into_owned();
        assert!(t.contains(needle) && t.contains("nothing written"), "{t}");
    };
    let line = format!("RESTORE 3 {}\n", hex(&good));
    let mut other = image.clone();
    other[7] ^= 1;
    expect_refusal(line.clone(), Frame { kind: Kind::Raw, flags: 0, block: 3, payload: other }.encode(), "SHA-256");
    let mut damaged = Frame { kind: Kind::Raw, flags: 0, block: 3, payload: image.clone() }.encode();
    damaged[5000] ^= 0x10;
    expect_refusal(line.clone(), damaged, "no valid image frame");
    expect_refusal(
        line.clone(),
        Frame { kind: Kind::Raw, flags: 0, block: 4, payload: image.clone() }.encode(),
        "got a Raw frame for block 4",
    );
    let short = image[..GEO.raw_block() - 1].to_vec();
    expect_refusal(
        format!("RESTORE 3 {}\n", hex(&sha256(&short))),
        Frame { kind: Kind::Raw, flags: 0, block: 3, payload: short }.encode(),
        "a raw block",
    );
    // Words that are not requests: no ERASE, WRITE, MARKBAD... exist.
    for w in ["ERASE 3 1\n", "WRITE 3\n", "MARKBAD 3\n", "RESTORE 3\n"] {
        raw_exchange(&mut a, w.as_bytes());
        let ans = fr.next(&mut a, std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(ans.kind, Kind::Error);
        assert!(ans.payload.starts_with(b"unknown request"), "{w}");
    }
    drop(a);
    let f = h.join().unwrap();
    assert!(f.erases.is_empty() && f.programs.is_empty(), "{:?} {:?}", f.erases, f.programs);
    assert_eq!(f.raw, raw);
}

#[test]
fn the_backup_must_vouch_for_the_block() {
    let raw = chip();
    let dir = backup_dir("tamper", &raw);
    assert!(extract(&dir, &GEO, 3).is_ok());
    // The image changed after the backup: refused.
    let mut bad = raw.clone();
    bad[3 * GEO.raw_block() + 1] ^= 1;
    std::fs::write(dir.join("nand-raw.bin"), &bad).unwrap();
    assert!(extract(&dir, &GEO, 3).unwrap_err().contains("does not match its record"));
    // A short image.
    std::fs::write(dir.join("nand-raw.bin"), &raw[..raw.len() - 1]).unwrap();
    assert!(extract(&dir, &GEO, 3).unwrap_err().contains("a whole raw chip"));
    // A block the backup read with errors, or whose passes disagree.
    std::fs::write(dir.join("nand-raw.bin"), &raw).unwrap();
    let tsv = std::fs::read_to_string(dir.join("blocks.tsv")).unwrap();
    let line3 = tsv.lines().find(|l| l.starts_with("3\t")).unwrap().to_string();
    let errs = line3.replacen("\t0\t0\t", "\t0\t2\t", 1);
    std::fs::write(dir.join("blocks.tsv"), tsv.replace(&line3, &errs)).unwrap();
    assert!(extract(&dir, &GEO, 3).unwrap_err().contains("with errors"));
    let h = hex(&sha256(&raw[3 * GEO.raw_block()..4 * GEO.raw_block()]));
    let flaky = line3.replacen(&format!("{h}\t{h}"), &format!("{h}\t{}", "0".repeat(64)), 1);
    std::fs::write(dir.join("blocks.tsv"), tsv.replace(&line3, &flaky)).unwrap();
    assert!(extract(&dir, &GEO, 3).unwrap_err().contains("disagree"));
    // A missing folder.
    assert!(extract(Path::new("/nonexistent/backup"), &GEO, 3).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
