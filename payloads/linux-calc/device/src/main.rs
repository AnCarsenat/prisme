//! `pr1sme`: the program the G2 image starts (`/usr/bin/pr1sme`). It opens the Linux backend
//! (`prisme-hal-linux`: framebuffer, evdev, sysfs), puts the apps' files on disk, and runs the
//! launcher until SIGTERM or SIGINT. See `payloads/linux-calc/README.md`.
//!
//! ```text
//! pr1sme [--dark] [--root DIR | --mem]
//! ```
//!
//! Files: the apps see `/home/user/...`; on disk that is `$PRISME_ROOT/home/user/...`
//! (`--root`, default `/var/lib/pr1sme`), seeded on first start. A root of `/` maps paths one
//! to one. `--mem` keeps files in memory (lost at exit), as the simulator does.

use std::path::PathBuf;
use std::process::ExitCode;

const DEFAULT_ROOT: &str = "/var/lib/pr1sme";

struct Args {
    dark: bool,
    root: Option<PathBuf>,
    mem: bool,
}

fn parse(args: impl Iterator<Item = String>, env_root: Option<String>) -> Result<Args, String> {
    let mut a = Args { dark: false, root: env_root.map(PathBuf::from), mem: false };
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dark" => a.dark = true,
            "--mem" => a.mem = true,
            "--root" => a.root = Some(args.next().ok_or("--root needs a folder")?.into()),
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(a)
}

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    use prisme_hal_linux::{catch_termination, log, Config, Device};
    use std::cell::RefCell;
    use std::rc::Rc;

    let args = match parse(std::env::args().skip(1), std::env::var("PRISME_ROOT").ok()) {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("pr1sme: {e}");
            }
            eprintln!("usage: pr1sme [--dark] [--root DIR | --mem]   (see payloads/linux-calc/README.md)");
            return ExitCode::from(2);
        }
    };
    catch_termination();

    let fs: prisme_fs::SharedFs = if args.mem {
        log!("files in memory (--mem)");
        prisme_fs::shared()
    } else {
        let root = args.root.unwrap_or_else(|| DEFAULT_ROOT.into());
        match prisme_fs::DiskFs::open_seeded(&root) {
            Ok(d) => {
                log!("files under {}", root.display());
                Rc::new(RefCell::new(d))
            }
            Err(e) => {
                log!("cannot use {} ({e}); files in memory, lost at exit", root.display());
                prisme_fs::shared()
            }
        }
    };

    let mut device = match Device::open(Config::from_env()) {
        Ok(d) => d,
        Err(e) => {
            log!("cannot open the display: {e}");
            return ExitCode::FAILURE;
        }
    };
    let theme = if args.dark { prisme_launcher::DARK } else { prisme_launcher::LIGHT };
    log!("started");
    prisme_launcher::run_with_fs(&mut device, theme, fs);
    log!("stopped");
    ExitCode::SUCCESS
}

#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    let _ = parse(std::env::args().skip(1), None);
    eprintln!("pr1sme runs on Linux only; on the desktop use the simulator (cargo run -p prisme-sim)");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[&str], env: Option<&str>) -> Result<Args, String> {
        parse(v.iter().map(|s| s.to_string()), env.map(String::from))
    }

    #[test]
    fn arguments() {
        let a = p(&["--dark", "--root", "/data"], Some("/env")).unwrap();
        assert!(a.dark && !a.mem);
        assert_eq!(a.root, Some(PathBuf::from("/data")), "--root beats PRISME_ROOT");
        assert_eq!(p(&[], Some("/env")).unwrap().root, Some(PathBuf::from("/env")));
        assert!(p(&["--mem"], None).unwrap().mem);
        assert!(p(&["--root"], None).is_err());
        assert!(p(&["--bogus"], None).is_err());
        assert_eq!(p(&["--help"], None).err(), Some(String::new()));
    }
}
