//! `pr1sme-nandrestore`, the restore kit's block-3 restore tool (on the calculator).
//!
//! ```text
//! pr1sme-nandrestore serve TTY MTD_RO MTD_WINDOW   answer the computer on TTY (/dev/ttyGS1)
//! pr1sme-nandrestore info MTD_RO MTD_WINDOW        print what HELLO would answer
//! ```
//!
//! MTD_RO: the whole chip, read-only (`/dev/mtd0`); MTD_WINDOW: block 3 alone (`/dev/mtd1`).
//! Any other layout is refused (`prisme_g2_restore::mtd`). The only write it can make is the
//! restore of block 3 from an image the computer sends with its SHA-256.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("pr1sme-nandrestore runs on Linux only");
    std::process::exit(2);
}

#[cfg(target_os = "linux")]
mod linux {
    use std::os::unix::io::AsRawFd;
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use prisme_g2_backup::port::make_raw;
    use prisme_g2_restore::mtd::{sysfs, WindowMtd, MTD_WRITEABLE};
    use prisme_g2_restore::serve::Server;
    use prisme_g2_restore::window::READABLE_BLOCKS;

    /// The kernel's messages about the NAND (the window patch's line included).
    fn kernel_nand_lines() -> Vec<String> {
        let mut buf = vec![0u8; 1 << 18];
        // SAFETY: SYSLOG_ACTION_READ_ALL (3) fills at most buf.len() bytes of buf.
        let n = unsafe { libc::klogctl(3, buf.as_mut_ptr() as *mut libc::c_char, buf.len() as libc::c_int) };
        if n <= 0 {
            return vec![];
        }
        String::from_utf8_lossy(&buf[..n as usize])
            .lines()
            .filter(|l| {
                let l = l.to_ascii_lowercase();
                ["gpmi", "nand", "mtd", "pr1sme", "bch", "bad block", "partition"].iter().any(|k| l.contains(k))
            })
            .map(|l| l.chars().filter(|c| !c.is_control()).collect())
            .collect()
    }

    fn extra_info(ro: &Path, rw: &Path, m: &mut WindowMtd) -> String {
        let wr = |f: u32| if f & MTD_WRITEABLE != 0 { "yes" } else { "no" };
        let mut s = format!(
            "mtd_ro={}\nmtd_ro_name={}\nmtd_ro_writeable={}\nmtd_window={}\nmtd_window_name={}\nmtd_window_offset={}\n\
             mtd_window_size={}\nmtd_window_writeable={}\n",
            ro.display(),
            sysfs(ro, "name"),
            wr(m.flags.0),
            rw.display(),
            sysfs(rw, "name"),
            sysfs(rw, "offset"),
            sysfs(rw, "size"),
            wr(m.flags.1),
        );
        let bad: Vec<String> = (0..READABLE_BLOCKS)
            .map(|b| match m.is_bad(b) {
                Ok(true) => format!("{b}:bad"),
                Ok(false) => format!("{b}:good"),
                Err(e) => format!("{b}:errno{e}"),
            })
            .collect();
        s.push_str(&format!("linux_bad_table_0_3={}\n", bad.join(",")));
        let rd = |p: &str| std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default();
        s.push_str(&format!("kernel={}\ncmdline={}\n", rd("/proc/sys/kernel/osrelease"), rd("/proc/cmdline")));
        for (i, l) in kernel_nand_lines().iter().enumerate() {
            s.push_str(&format!("kmsg{i:02}={l}\n"));
        }
        s
    }

    pub fn main() -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["info", ro, rw] => {
                let (ro, rw) = (Path::new(ro), Path::new(rw));
                match WindowMtd::open(ro, rw) {
                    Ok(mut m) => {
                        let extra = extra_info(ro, rw, &mut m);
                        print!("{}", Server::new(m, extra).info());
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("pr1sme-nandrestore: {e}");
                        ExitCode::from(1)
                    }
                }
            }
            ["serve", tty, ro, rw] => serve(Path::new(tty), Path::new(ro), Path::new(rw)),
            _ => {
                eprintln!("usage: pr1sme-nandrestore serve TTY MTD_RO MTD_WINDOW | info MTD_RO MTD_WINDOW");
                ExitCode::from(2)
            }
        }
    }

    fn serve(tty: &Path, ro: &Path, rw: &Path) -> ExitCode {
        let mut m = match WindowMtd::open(ro, rw) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("pr1sme-nandrestore: {e}; not serving");
                // init restarts it: not more often than this.
                std::thread::sleep(Duration::from_secs(30));
                return ExitCode::from(1);
            }
        };
        let extra = extra_info(ro, rw, &mut m);
        let mut server = Server::new(m, extra);
        eprintln!(
            "pr1sme-nandrestore: reading {} (read-only), window {} (block 3), serving on {}",
            ro.display(),
            rw.display(),
            tty.display()
        );
        loop {
            let port = std::fs::OpenOptions::new().read(true).write(true).open(tty);
            let mut port = match port {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("pr1sme-nandrestore: {}: {e}", tty.display());
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
            };
            if let Err(e) = make_raw(port.as_raw_fd()) {
                eprintln!("pr1sme-nandrestore: {}: {e}", tty.display());
            }
            if let Err(e) = server.serve(&mut port) {
                eprintln!("pr1sme-nandrestore: {}: {e}; reopening", tty.display());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}
