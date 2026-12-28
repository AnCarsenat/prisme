//! `pr1sme-nanddump`, the backup kit's NAND reader (on the calculator).
//!
//! ```text
//! pr1sme-nanddump serve TTY MTD   answer the computer on TTY (the data port, /dev/ttyGS1)
//! pr1sme-nanddump info MTD        print what HELLO would answer
//! ```
//!
//! It opens MTD read-only and refuses a writeable device (`tools/g2/backup`, `crate::mtd`).

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("pr1sme-nanddump runs on Linux only");
    std::process::exit(2);
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use prisme_g2_backup::mtd::{Mtd, MTD_WRITEABLE};
    use prisme_g2_backup::port::make_raw;
    use prisme_g2_backup::serve::Server;
    use std::os::unix::io::AsRawFd;

    /// The kernel's messages about the NAND (the read-only patch's line included).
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
                ["gpmi", "nand", "mtd", "pr1sme", "bch", "bad block"].iter().any(|k| l.contains(k))
            })
            .map(|l| l.chars().filter(|c| !c.is_control()).collect())
            .collect()
    }

    fn sysfs(mtd: &Path, attr: &str) -> String {
        let base = mtd.file_name().and_then(|s| s.to_str()).unwrap_or("mtd0");
        std::fs::read_to_string(format!("/sys/class/mtd/{base}/{attr}"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    }

    fn extra_info(path: &Path, m: &Mtd) -> String {
        let mut s = format!(
            "mtd={}\nname={}\ntype={}\nflags={:#x}\nwriteable={}\necc_strength={}\necc_step_size={}\n",
            path.display(),
            sysfs(path, "name"),
            m.kind,
            m.flags,
            if m.flags & MTD_WRITEABLE != 0 { "yes" } else { "no" },
            sysfs(path, "ecc_strength"),
            sysfs(path, "ecc_step_size"),
        );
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
            ["info", mtd] => {
                let p = Path::new(mtd);
                match Mtd::open(p) {
                    Ok(m) => {
                        let extra = extra_info(p, &m);
                        print!("{}", Server::new(m, extra).info());
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("pr1sme-nanddump: {e}");
                        ExitCode::from(1)
                    }
                }
            }
            ["serve", tty, mtd] => serve(Path::new(tty), Path::new(mtd)),
            _ => {
                eprintln!("usage: pr1sme-nanddump serve TTY MTD | info MTD");
                ExitCode::from(2)
            }
        }
    }

    fn serve(tty: &Path, mtd: &Path) -> ExitCode {
        let m = match Mtd::open(mtd) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("pr1sme-nanddump: {e}; not serving");
                // init restarts it: not more often than this.
                std::thread::sleep(Duration::from_secs(30));
                return ExitCode::from(1);
            }
        };
        let extra = extra_info(mtd, &m);
        let mut server = Server::new(m, extra);
        server.progress_every = 512;
        eprintln!("pr1sme-nanddump: reading {} (read-only), serving on {}", mtd.display(), tty.display());
        loop {
            let port = std::fs::OpenOptions::new().read(true).write(true).open(tty);
            let mut port = match port {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("pr1sme-nanddump: {}: {e}", tty.display());
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
            };
            if let Err(e) = make_raw(port.as_raw_fd()) {
                eprintln!("pr1sme-nanddump: {}: {e}", tty.display());
            }
            if let Err(e) = server.serve(&mut port) {
                eprintln!("pr1sme-nanddump: {}: {e}; reopening", tty.display());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}
