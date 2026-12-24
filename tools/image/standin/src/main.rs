//! `pr1sme` stand-in: proves the Pr1sme Linux image boots, until the real launcher binary (with
//! its fbdev/evdev backend) replaces it under the same name. tools/image/run-qemu.sh waits for
//! the "Pr1sme up" line.

use std::fs;
use std::io::Write;
use std::process::Command;
use std::time::Duration;

use prisme_cas::{engine, Settings};

fn main() {
    println!("Pr1sme up (stand-in for the launcher)");
    match framebuffer() {
        Ok(Some(info)) => println!("pr1sme: framebuffer {info} filled"),
        Ok(None) => println!("pr1sme: no framebuffer (/dev/fb0 absent)"),
        Err(e) => println!("pr1sme: framebuffer error: {e}"),
    }

    let mut cas = engine();
    match cas.eval("factor(x^2-1)", Settings::default()) {
        Ok(r) => println!("pr1sme: cas {}: factor(x^2-1) = {r}", cas.name()),
        Err(e) => println!("pr1sme: cas {}: {e}", cas.name()),
    }

    match Command::new("micropython").args(["-c", "print('micropython', 6*7)"]).output() {
        Ok(o) => print!("pr1sme: {}", String::from_utf8_lossy(&o.stdout)),
        Err(e) => println!("pr1sme: micropython: {e}"),
    }
    println!("pr1sme: ready");
    let _ = std::io::stdout().flush();

    // The real launcher never returns; nor does the stand-in (init would restart it).
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

/// Fill /dev/fb0 with Pr1sme's blue, if the kernel has a framebuffer. Geometry from sysfs.
fn framebuffer() -> std::io::Result<Option<String>> {
    let sys = "/sys/class/graphics/fb0";
    if fs::metadata("/dev/fb0").is_err() {
        return Ok(None);
    }
    let read = |f: &str| fs::read_to_string(format!("{sys}/{f}")).map(|s| s.trim().to_string());
    let size = read("virtual_size")?;
    let (w, h) = size.split_once(',').unwrap_or(("0", "0"));
    let (w, h): (usize, usize) = (w.parse().unwrap_or(0), h.parse().unwrap_or(0));
    let bpp: usize = read("bits_per_pixel")?.parse().unwrap_or(16);
    let stride: usize = read("stride").ok().and_then(|s| s.parse().ok()).unwrap_or(w * bpp / 8);
    let mut line = vec![0u8; stride];
    match bpp {
        16 => {
            // RGB565 #1f5fbf
            let px: u16 = (0x1f >> 3) << 11 | (0x5f >> 2) << 5 | (0xbf >> 3);
            for c in line.chunks_exact_mut(2) {
                c.copy_from_slice(&px.to_le_bytes());
            }
        }
        _ => {
            for c in line.chunks_exact_mut(4) {
                c.copy_from_slice(&[0xbf, 0x5f, 0x1f, 0xff]);
            }
        }
    }
    let mut fb = fs::OpenOptions::new().write(true).open("/dev/fb0")?;
    for _ in 0..h {
        fb.write_all(&line)?;
    }
    Ok(Some(format!("{w}x{h} {bpp} bpp")))
}
