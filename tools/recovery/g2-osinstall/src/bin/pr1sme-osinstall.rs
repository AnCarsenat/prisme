//! `pr1sme-osinstall`, the Pr1sme install kit's tool (on the calculator): writes or erases blocks
//! of 12..4095, in a declared, ascending plan, from Pr1sme's image as the computer sends it.
//!
//! ```text
//! pr1sme-osinstall serve TTY MTD_RO MTD_WINDOW   answer the computer on TTY (/dev/ttyGS1)
//! pr1sme-osinstall info MTD_RO MTD_WINDOW        print what HELLO would answer
//! ```
//!
//! MTD_RO: the whole chip, read-only (`/dev/mtd0`); MTD_WINDOW: blocks 12..4095 (`/dev/mtd1`). Any
//! other layout is refused (`prisme_g2_osinstall::mtd`).

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("pr1sme-osinstall runs on Linux only");
    std::process::exit(2);
}

#[cfg(target_os = "linux")]
mod linux {
    use std::os::unix::io::AsRawFd;
    use std::path::Path;
    use std::process::ExitCode;
    use std::time::Duration;

    use prisme_g2_backup::port::make_raw;
    use prisme_g2_osinstall::mtd::{sysfs, WindowMtd, MTD_WRITEABLE};
    use prisme_g2_osinstall::serve::Server;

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
                        eprintln!("pr1sme-osinstall: {e}");
                        ExitCode::from(1)
                    }
                }
            }
            ["serve", tty, ro, rw] => serve(Path::new(tty), Path::new(ro), Path::new(rw)),
            _ => {
                eprintln!("usage: pr1sme-osinstall serve TTY MTD_RO MTD_WINDOW | info MTD_RO MTD_WINDOW");
                ExitCode::from(2)
            }
        }
    }

    fn serve(tty: &Path, ro: &Path, rw: &Path) -> ExitCode {
        let mut m = match WindowMtd::open(ro, rw) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("pr1sme-osinstall: {e}; not serving");
                // init restarts it: not more often than this.
                std::thread::sleep(Duration::from_secs(30));
                return ExitCode::from(1);
            }
        };
        let extra = extra_info(ro, rw, &mut m);
        let mut server = Server::new(m, extra);
        eprintln!(
            "pr1sme-osinstall: reading {} (read-only), window {} (blocks 12..), serving on {}",
            ro.display(),
            rw.display(),
            tty.display()
        );
        loop {
            let port = std::fs::OpenOptions::new().read(true).write(true).open(tty);
            let mut port = match port {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("pr1sme-osinstall: {}: {e}", tty.display());
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
            };
            if let Err(e) = make_raw(port.as_raw_fd()) {
                eprintln!("pr1sme-osinstall: {}: {e}", tty.display());
            }
            if let Err(e) = server.serve(&mut port) {
                eprintln!("pr1sme-osinstall: {}: {e}; reopening", tty.display());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}
