//! The whole backup pipeline on the computer, without a calculator: the calculator's reader
//! (`serve`) on a fake NAND with bad blocks, an unreadable page and bits that flip on some
//! reads, talking to the receiver over a socket pair, sometimes through a link that damages a
//! byte. The receiver must write the exact image, report what read differently or failed, and
//! never take a damaged frame.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use prisme_g2_backup::nand::{FakeNand, Geometry, Nand};
use prisme_g2_backup::proto::{parse_kv, Frame, Kind};
use prisme_g2_backup::receive::{run, Options};
use prisme_g2_backup::serve::Server;
use prisme_g2_backup::sha256::{hex, sha256};

const GEO: Geometry = Geometry { size: 24 * 128 * 1024, erasesize: 128 * 1024, writesize: 2048, oobsize: 64 };

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("prisme-g2-backup-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn options(out: PathBuf) -> Options {
    let mut o = Options::new(out);
    o.expect_g2 = false;
    o.ecc_blocks = 4;
    o.timeout = Duration::from_secs(5);
    o.label = "TEST-20261228".into();
    o.kit_info = "Pr1sme G2 NAND backup kit (test)\n".into();
    o
}

fn serve(nand: FakeNand, mut link: UnixStream) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut s = Server::new(nand, "writeable=no\nmtd=/dev/fake\n".into());
        let _ = s.serve(&mut link);
    })
}

/// Every file listed in SHA256SUMS matches, and every file is listed.
fn sums_hold(dir: &Path) {
    let sums = std::fs::read_to_string(dir.join("SHA256SUMS")).unwrap();
    let mut n = 0;
    for line in sums.lines() {
        let (h, f) = line.split_once("  ").unwrap();
        assert_eq!(hex(&sha256(&std::fs::read(dir.join(f)).unwrap())), h, "{f}");
        n += 1;
    }
    let mut count = 0;
    for e in walk(dir) {
        if e.file_name().unwrap() != "SHA256SUMS" {
            count += 1;
        }
    }
    assert_eq!(n, count, "every file is in SHA256SUMS");
}

fn walk(d: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    for e in std::fs::read_dir(d).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            v.extend(walk(&p));
        } else {
            v.push(p);
        }
    }
    v
}

#[test]
fn a_healthy_nand_is_copied_exactly_and_both_reads_agree() {
    let nand = FakeNand::new(GEO, 1);
    let raw = nand.raw.clone();
    let (dev, mut host) = UnixStream::pair().unwrap();
    let t = serve(nand, dev);
    let out = tmp("healthy");
    let r = run(&mut host, &options(out.clone())).unwrap();
    assert!(r.clean, "{}", r.summary);
    assert!(r.flaky.is_empty() && r.bad.is_empty());
    let img = std::fs::read(out.join("nand-raw.bin")).unwrap();
    assert_eq!(img.len(), 24 * 64 * 2112);
    assert!(img == raw, "the image is the NAND, byte for byte");
    assert_eq!(r.image_sha256, hex(&sha256(&raw)));
    let m = std::fs::read_to_string(out.join("manifest.txt")).unwrap();
    assert!(m.contains("pass1_match=yes") && m.contains("pass2_match=yes"), "{m}");
    assert!(m.contains(&format!("image_sha256={}", hex(&sha256(&raw)))));
    assert!(m.contains("kit: Pr1sme G2 NAND backup kit (test)"));
    // The boot area through ECC: 4 blocks of data areas; page 1 of each "corrected".
    let ecc = std::fs::read(out.join("boot-ecc.bin")).unwrap();
    assert_eq!(ecc.len(), 4 * 64 * 2048);
    assert_eq!(&ecc[..2048], &raw[..2048]);
    let tsv = std::fs::read_to_string(out.join("boot-ecc.tsv")).unwrap();
    assert!(tsv.lines().any(|l| l == "0\t1\t117\t2\t0\t2"), "{tsv}");
    assert!(r.summary.contains("pages corrected 4"), "{}", r.summary);
    let blocks = std::fs::read_to_string(out.join("blocks.tsv")).unwrap();
    assert_eq!(blocks.lines().count(), 1 + 24);
    sums_hold(&out);
    drop(host);
    t.join().unwrap();
    // A second backup never overwrites the first.
    let (dev, mut host) = UnixStream::pair().unwrap();
    let t = serve(FakeNand::new(GEO, 1), dev);
    assert!(run(&mut host, &options(out.clone())).unwrap_err().0.contains("not empty"));
    drop(host);
    t.join().unwrap();
    std::fs::remove_dir_all(out).unwrap();
}

#[test]
fn bad_blocks_read_errors_and_flipping_bits_are_reported_not_hidden() {
    let mut nand = FakeNand::new(GEO, 2);
    let raw = nand.raw.clone();
    let ppb = 64;
    nand.bad = vec![3, 17];
    nand.unreadable = vec![(5 * ppb + 2, libc::EIO)];
    // Block 9: one bit flips on the second read only (pass 2): pass 1 is right.
    nand.flips.push((9 * ppb + 10, 100, 3, vec![2]));
    // Block 12: one bit flips on the first read only (pass 1): the later reads agree.
    nand.flips.push((12 * ppb, 7, 0, vec![1]));
    let (dev, mut host) = UnixStream::pair().unwrap();
    let t = serve(nand, dev);
    let out = tmp("faults");
    let r = run(&mut host, &options(out.clone())).unwrap();
    assert!(!r.clean, "{}", r.summary);
    assert_eq!(r.flaky, vec![9, 12], "{}", r.summary);
    assert_eq!(r.bad, vec![3, 17]);
    assert!(r.summary.contains("WITH WARNINGS"));
    assert!(r.summary.contains("pages with read errors: 1"), "{}", r.summary);
    let img = std::fs::read(out.join("nand-raw.bin")).unwrap();
    let rb = 64 * 2112;
    let page = |b: usize, p: usize| (b * rb + p * 2112)..(b * rb + (p + 1) * 2112);
    // Bad blocks are read and kept like the others.
    assert_eq!(&img[3 * rb..4 * rb], &raw[3 * rb..4 * rb]);
    // The unreadable page is zeros in the image, the rest of its block intact.
    assert!(img[page(5, 2)].iter().all(|&b| b == 0));
    assert_eq!(&img[page(5, 3)], &raw[page(5, 3)]);
    // Block 9 keeps pass 1 (right); block 12 holds the version three reads agree on (right).
    assert_eq!(&img[9 * rb..10 * rb], &raw[9 * rb..10 * rb]);
    assert_eq!(&img[12 * rb..13 * rb], &raw[12 * rb..13 * rb]);
    // Every version is kept for analysis.
    for f in ["block-0009-read-1.bin", "block-0009-read-3.bin", "block-0009-read-4.bin", "block-0012-read-1.bin"] {
        assert!(out.join("flaky").join(f).exists(), "{f}");
    }
    let p1 = std::fs::read(out.join("flaky/block-0012-read-1.bin")).unwrap();
    assert_eq!(p1[7] ^ raw[12 * rb + 7], 1, "pass 1's flipped bit is kept in flaky/");
    let m = std::fs::read_to_string(out.join("manifest.txt")).unwrap();
    assert!(m.contains("flaky_blocks=[9, 12]") && m.contains("replaced_blocks=[12]"), "{m}");
    assert!(m.contains("bad_blocks=[3, 17]") && m.contains("read_error_pages=1"), "{m}");
    assert!(m.contains("block_12=2 distinct version(s)"), "{m}");
    let blocks = std::fs::read_to_string(out.join("blocks.tsv")).unwrap();
    assert!(blocks.lines().any(|l| l.starts_with("5\t0\tp2:5\tp2:5\t")), "{blocks}");
    assert!(blocks.lines().any(|l| l.starts_with("3\t1\t0\t0\t")), "{blocks}");
    sums_hold(&out);
    drop(host);
    t.join().unwrap();
    std::fs::remove_dir_all(out).unwrap();
}

/// A link that damages the `at`-th byte going from the calculator to the computer, once, and
/// adds noise before the first frame (as a console echo or a modem prober would).
fn damaging_link(dev: UnixStream, at: usize) -> UnixStream {
    let (mid, host) = UnixStream::pair().unwrap();
    let (mut dev_r, mut dev_w) = (dev.try_clone().unwrap(), dev);
    let (mut mid_r, mut mid_w) = (mid.try_clone().unwrap(), mid);
    thread::spawn(move || {
        let mut seen = 0usize;
        let mut buf = vec![0u8; 8192];
        let _ = mid_w.write_all(b"AT\r\nnoise P1B");
        while let Ok(n) = dev_r.read(&mut buf) {
            if n == 0 {
                break;
            }
            if (seen..seen + n).contains(&at) {
                buf[at - seen] ^= 0x40;
            }
            seen += n;
            if mid_w.write_all(&buf[..n]).is_err() {
                break;
            }
        }
    });
    thread::spawn(move || {
        let mut buf = vec![0u8; 256];
        while let Ok(n) = mid_r.read(&mut buf) {
            if n == 0 || dev_w.write_all(&buf[..n]).is_err() {
                break;
            }
        }
    });
    host
}

#[test]
fn a_damaged_frame_is_asked_again_and_never_taken() {
    let nand = FakeNand::new(GEO, 3);
    let raw = nand.raw.clone();
    let (dev, dev_end) = UnixStream::pair().unwrap();
    let t = serve(nand, dev);
    // Inside block 7's frame of pass 1 (the Info frame comes first, about 400 bytes).
    let mut host = damaging_link(dev_end, 7 * (64 * 2112 + 256 + 48) + 5000);
    // Noise sent to the calculator too (a modem prober): answered "unknown", ignored.
    host.write_all(b"AT\r\nATZ\r\n").unwrap();
    let out = tmp("damaged");
    let r = run(&mut host, &options(out.clone())).unwrap();
    assert!(r.clean, "{}", r.summary);
    assert!(std::fs::read(out.join("nand-raw.bin")).unwrap() == raw);
    assert!(r.summary.contains("damaged frames asked again: 1"), "{}", r.summary);
    let m = std::fs::read_to_string(out.join("manifest.txt")).unwrap();
    assert!(m.contains("pass1_match=not available"), "{m}");
    drop(host);
    drop(t);
    std::fs::remove_dir_all(out).unwrap();
}

#[test]
fn the_reader_refuses_unknown_and_out_of_range_requests() {
    let (dev, mut host) = UnixStream::pair().unwrap();
    let t = serve(FakeNand::new(GEO, 4), dev);
    let mut r = prisme_g2_backup::link::FrameReader::default();
    for (req, want) in [
        ("ERASE 0 1\n", "unknown request"),
        ("WRITE 0 1\n", "unknown request"),
        ("RAW 20 5\n", "out of range"),
        ("RAW 0 0\n", "out of range"),
    ] {
        host.write_all(req.as_bytes()).unwrap();
        let f: Frame = r.next(&mut host, Duration::from_secs(5)).unwrap();
        assert_eq!(f.kind, Kind::Error, "{req}");
        assert!(String::from_utf8_lossy(&f.payload).contains(want), "{req}");
    }
    host.write_all(b"HELLO\n").unwrap();
    let f = r.next(&mut host, Duration::from_secs(5)).unwrap();
    assert_eq!(f.kind, Kind::Info);
    let kv = parse_kv(&f.payload);
    assert!(kv.contains(&("blocks".into(), "24".into())));
    assert!(kv.contains(&("writeable".into(), "no".into())));
    // STOP ends a range early.
    host.write_all(b"HASH 0 24\nSTOP\n").unwrap();
    let mut n = 0;
    loop {
        let f = r.next(&mut host, Duration::from_secs(5)).unwrap();
        if f.kind == Kind::End {
            assert!(String::from_utf8_lossy(&f.payload).contains("aborted=1"));
            break;
        }
        n += 1;
    }
    assert!(n < 24, "{n}");
    drop(host);
    t.join().unwrap();
}

#[test]
fn a_fake_nand_reads_as_designed() {
    let mut n = FakeNand::new(GEO, 5);
    n.flips.push((0, 0, 0, vec![2]));
    let mut a = vec![0u8; 2112];
    let mut b = vec![0u8; 2112];
    n.read_raw(0, &mut a).unwrap();
    n.read_raw(0, &mut b).unwrap();
    assert_eq!(a[0] ^ b[0], 1);
}
