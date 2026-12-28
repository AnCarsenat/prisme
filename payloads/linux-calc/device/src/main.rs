//! `pr1sme`: the program the G2 image starts (`/usr/bin/pr1sme`). It opens the Linux backend
//! (`prisme-hal-linux`: framebuffer, evdev, sysfs), puts the apps' files on disk, and runs the
//! launcher until SIGTERM or SIGINT, or until the user asks to restart into HP OS (Settings >
//! System): then it syncs the files and exits with [`EXIT_RESTART_HP_OS`], which the session
//! script (`/usr/sbin/pr1sme-session`) turns into a reboot. Restart into USB loading mode is the
//! same with [`EXIT_RESTART_USB_LOADING`] (the script runs `reboot -s`). Restart Pr1sme exits
//! with [`EXIT_RESTART_PRISME`] after the same sync: the script starts `pr1sme` again at once,
//! no reboot. See
//! `payloads/linux-calc/README.md`.
//!
//! ```text
//! pr1sme [--dark] [--root DIR | --mem]
//! pr1sme [--root DIR] --python CODE
//! ```
//!
//! Shell: the Shell app is a real login shell (`$SHELL -l`, else `/bin/sh -l`, as root) on a
//! pseudo-terminal, starting in the home folder below (`/` with `--mem`); never during an exam.
//!
//! Files: the apps see `/home/user/...`; on disk that is `$PRISME_ROOT/home/user/...`
//! (`--root`, default `/var/lib/pr1sme`), seeded on first start. A root of `/` maps paths one
//! to one. `--mem` keeps files in memory (lost at exit), as the simulator does.

use std::path::PathBuf;
use std::process::ExitCode;

const DEFAULT_ROOT: &str = "/var/lib/pr1sme";

/// Exit status meaning "restart the calculator into HP OS" (Settings > System > Restart to HP
/// OS). `pr1sme` never reboots by itself: `/usr/sbin/pr1sme-session` (tools/image) runs
/// `sync; reboot -f` when it sees this status. Keep both in step.
pub const EXIT_RESTART_HP_OS: u8 = 10;

/// Exit status meaning "restart into the boot ROM's USB loading mode" (Settings > System > USB
/// loading mode). The session script runs `reboot -s` on it: the kernel's
/// `pr1sme-reboot-usb` driver sets the chip's boot-mode override and the watchdog resets it.
/// Keep both in step.
pub const EXIT_RESTART_USB_LOADING: u8 = 11;

/// Exit status meaning "start Pr1sme again" (Settings > System > Restart Pr1sme). The session
/// script reboots nothing on it: it logs the request and exits at once, and init starts it (and
/// `pr1sme`) again. The files stay where they are (`/var/lib/pr1sme`). Keep both in step.
pub const EXIT_RESTART_PRISME: u8 = 12;

struct Args {
    dark: bool,
    root: Option<PathBuf>,
    mem: bool,
    /// Run this as a script with the apps' files, print what it printed, and exit (system tests).
    python: Option<String>,
}

fn parse(args: impl Iterator<Item = String>, env_root: Option<String>) -> Result<Args, String> {
    let mut a = Args { dark: false, root: env_root.map(PathBuf::from), mem: false, python: None };
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dark" => a.dark = true,
            "--mem" => a.mem = true,
            "--root" => a.root = Some(args.next().ok_or("--root needs a folder")?.into()),
            "--python" => a.python = Some(args.next().ok_or("--python needs code")?),
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(a)
}

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    use prisme_hal_linux::{catch_termination, log, sync_files, Config, Device};
    use std::cell::RefCell;
    use std::rc::Rc;

    let args = match parse(std::env::args().skip(1), std::env::var("PRISME_ROOT").ok()) {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("pr1sme: {e}");
            }
            eprintln!("usage: pr1sme [--dark] [--root DIR | --mem] | [--root DIR] --python CODE   (see payloads/linux-calc/README.md)");
            return ExitCode::from(2);
        }
    };
    if let Some(code) = &args.python {
        return script(args.root.as_deref().unwrap_or(DEFAULT_ROOT.as_ref()), code);
    }
    catch_termination();

    // The real shell starts in the apps' home folder when the files are on disk.
    let mut shell_home = PathBuf::from("/");
    let fs: prisme_fs::SharedFs = if args.mem {
        log!("files in memory (--mem)");
        prisme_fs::shared()
    } else {
        let root = args.root.unwrap_or_else(|| DEFAULT_ROOT.into());
        match prisme_fs::DiskFs::open_seeded(&root) {
            Ok(d) => {
                log!("files under {}", root.display());
                python_files(d.root());
                shell_home = d.root().join("home/user");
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
    // The Shell app is a real shell (as root, like pr1sme), never during an exam (the
    // launcher's rule, ADR-0016).
    device.enable_terminal(&shell_home);
    let theme = if args.dark { prisme_launcher::DARK } else { prisme_launcher::LIGHT };
    log!("started");
    let ended = prisme_launcher::run_logged(&mut device, theme, fs, &mut |line| log!("{line}"));
    // The console goes back to text mode before the session script takes over.
    drop(device);
    match ended {
        prisme_launcher::Ended::Closed => {
            log!("stopped");
            ExitCode::SUCCESS
        }
        prisme_launcher::Ended::RestartPr1sme => {
            sync_files();
            log!("restart of Pr1sme: files synced, exit {EXIT_RESTART_PRISME}");
            ExitCode::from(EXIT_RESTART_PRISME)
        }
        prisme_launcher::Ended::RestartToHpOs => {
            sync_files();
            log!("restart to HP OS: files synced, exit {EXIT_RESTART_HP_OS}");
            ExitCode::from(EXIT_RESTART_HP_OS)
        }
        prisme_launcher::Ended::RestartToUsbLoading => {
            sync_files();
            log!("restart into USB loading mode: files synced, exit {EXIT_RESTART_USB_LOADING}");
            ExitCode::from(EXIT_RESTART_USB_LOADING)
        }
    }
}

/// Python scripts get the apps' files: they start in `/home/user` and reach nothing else.
#[cfg(target_os = "linux")]
fn python_files(root: &std::path::Path) {
    use prisme_hal_linux::log;
    use prisme_python::process::{set_files, Files};
    match prisme_python::sandbox::abi() {
        Some(v) => log!("python: scripts confined to {}/home/user (Landlock {v})", root.display()),
        None => log!("python: no Landlock in this kernel; scripts are refused while an exam hides files"),
    }
    set_files(Some(Files::under(root, &prisme_launcher::EXAM_STORES)));
}

/// `--python CODE`: one script, as the Python app runs it (in `/home/user`, confined), with no
/// screen; `prisme` calls are refused. Exit 0 if it ended without an error.
#[cfg(target_os = "linux")]
fn script(root: &std::path::Path, code: &str) -> ExitCode {
    use prisme_python::{process::Process, Host, Python};
    struct NoHost;
    impl Host for NoHost {
        fn call(&mut self, verb: &str, _: &str) -> Result<String, String> {
            Err(format!("{verb}: not available with --python"))
        }
    }
    if let Err(e) = prisme_fs::DiskFs::open_seeded(root) {
        eprintln!("pr1sme: cannot use {} ({e})", root.display());
        return ExitCode::FAILURE;
    }
    python_files(root);
    let out = Process::new().run(code, &mut NoHost);
    print!("{}", out.text);
    match out.error {
        Some(e) => {
            println!("error: {e}");
            ExitCode::FAILURE
        }
        None => ExitCode::SUCCESS,
    }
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
        assert_eq!(p(&["--python", "print(1)"], None).unwrap().python.as_deref(), Some("print(1)"));
        assert!(p(&["--python"], None).is_err());
    }

    #[test]
    fn restart_code_is_the_one_the_session_script_reboots_on() {
        // tools/image/.../usr/sbin/pr1sme-session must test the same number; a bad argument (2)
        // or a failure (1) must never reboot the calculator.
        let script =
            include_str!("../../../../tools/image/external/board/common/rootfs-overlay/usr/sbin/pr1sme-session");
        assert!(
            script.contains(&format!("\"$status\" -eq {EXIT_RESTART_HP_OS}")),
            "pr1sme-session reboots on {EXIT_RESTART_HP_OS}"
        );
        assert!(![0, 1, 2].contains(&EXIT_RESTART_HP_OS));
    }

    /// Runs the image's `pr1sme-poweroff` with stand-ins for `sync`, `poweroff`, `sleep` and
    /// `reboot` (first in `PATH`: they only record their arguments) on a fake sysfs. Returns
    /// its exit status and the commands it ran.
    #[cfg(unix)]
    fn poweroff_script(driver_bound: bool) -> (Option<i32>, Vec<String>) {
        use std::os::unix::fs::PermissionsExt;
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../tools/image/external/board/common/rootfs-overlay/usr/sbin/pr1sme-poweroff"
        );
        let dir = std::env::temp_dir().join(format!("pr1sme-poweroff-{}-{driver_bound}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join("bin");
        let drivers = dir.join("sys/bus/platform/drivers/syscon-poweroff");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&drivers).unwrap();
        if driver_bound {
            std::fs::create_dir(drivers.join("20cc000.snvs:snvs-poweroff")).unwrap();
        }
        let calls = dir.join("calls");
        for name in ["sync", "poweroff", "sleep", "reboot"] {
            let stub = bin.join(name);
            std::fs::write(&stub, format!("#!/bin/sh\necho \"{name} $*\" >> '{}'\n", calls.display())).unwrap();
            std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
        let status = std::process::Command::new("/bin/sh")
            .arg(script)
            .env("PATH", path)
            .env("PRISME_SYSFS", dir.join("sys"))
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        let ran = std::fs::read_to_string(&calls).unwrap_or_default().lines().map(String::from).collect();
        let _ = std::fs::remove_dir_all(&dir);
        (status.code(), ran)
    }

    /// Off: sync first; without a power-off driver nothing else (exit 3: pr1sme turns the
    /// screen off instead); with one, `poweroff -f`, and if that returns (the power stayed on)
    /// a wait, then the restart to HP OS (`reboot -h`, never the USB loading mode).
    #[cfg(unix)]
    #[test]
    fn the_power_off_script_syncs_then_powers_off_or_says_it_cannot() {
        let (status, ran) = poweroff_script(false);
        assert_eq!((status, ran), (Some(3), vec!["sync ".to_string()]), "no driver: nothing but sync");
        let (status, ran) = poweroff_script(true);
        assert_eq!(status, Some(0), "the stand-in reboot returns 0");
        assert_eq!(ran, ["sync ", "poweroff -f", "sleep 5", "sync ", "reboot -h"]);
    }

    #[test]
    fn usb_loading_code_is_the_one_the_session_script_reboots_usb_on() {
        let script =
            include_str!("../../../../tools/image/external/board/common/rootfs-overlay/usr/sbin/pr1sme-session");
        let at = script
            .find(&format!("\"$status\" -eq {EXIT_RESTART_USB_LOADING}"))
            .expect("pr1sme-session tests the USB loading code");
        let branch = &script[at..at + script[at..].find("\nfi").expect("its branch ends")];
        assert!(branch.contains("exec reboot -s"), "and runs `reboot -s` on it: {branch}");
        let at = script.find(&format!("\"$status\" -eq {EXIT_RESTART_HP_OS}")).unwrap();
        let branch = &script[at..at + script[at..].find("\nfi").expect("its branch ends")];
        assert!(branch.contains("exec reboot -h"), "HP OS: `reboot -h`, never the USB loading mode: {branch}");
        assert!(![0, 1, 2, EXIT_RESTART_HP_OS].contains(&EXIT_RESTART_USB_LOADING));
    }

    /// Runs the image's `pr1sme-session` with a stand-in `pr1sme` that exits with `status`,
    /// and stand-ins for `reboot` and `sleep` (they only record their arguments), on a fake
    /// framebuffer. Returns the script's exit status, the commands it ran and what it printed.
    #[cfg(unix)]
    fn session_script(status: u8) -> (Option<i32>, Vec<String>, String) {
        use std::os::unix::fs::PermissionsExt;
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../tools/image/external/board/common/rootfs-overlay/usr/sbin/pr1sme-session"
        );
        let dir = std::env::temp_dir().join(format!("pr1sme-session-{}-{status}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(dir.join("fb0"), b"").unwrap();
        let calls = dir.join("calls");
        let stub = |name: &str, body: String| {
            let p = bin.join(name);
            std::fs::write(
                &p,
                format!(
                    "#!/bin/sh
{body}
"
                ),
            )
            .unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        for name in ["reboot", "sleep"] {
            stub(name, format!("echo \"{name} $*\" >> '{}'", calls.display()));
        }
        stub("pr1sme", format!("echo \"pr1sme $*\" >> '{}'; exit {status}", calls.display()));
        // The script sets its own PATH and runs /usr/bin/pr1sme: a copy that finds the
        // stand-ins first (never this machine's `reboot`) and reads no /etc/default/pr1sme.
        let text = std::fs::read_to_string(script).unwrap();
        let path_line = "export PATH=/usr/bin:/bin:/usr/sbin:/sbin";
        assert!(text.contains(path_line), "the stand-ins must come first in the script's PATH");
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
        let text = text
            .replace(path_line, &format!("export PATH='{path}'"))
            .replace("/usr/bin/pr1sme", &bin.join("pr1sme").display().to_string())
            .replace("/etc/default/pr1sme", &dir.join("none").display().to_string())
            .replace("exec reboot ", &format!("exec '{}' ", bin.join("reboot").display()));
        let copy = dir.join("pr1sme-session");
        std::fs::write(&copy, text).unwrap();
        let out = std::process::Command::new("/bin/sh")
            .arg(&copy)
            .env("PRISME_FB", dir.join("fb0"))
            .env("HOME", &dir)
            .output()
            .unwrap();
        let ran = std::fs::read_to_string(&calls).unwrap_or_default().lines().map(String::from).collect();
        let _ = std::fs::remove_dir_all(&dir);
        (out.status.code(), ran, String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Each status does what the README's table says: 10 and 11 reboot (HP OS, USB loading
    /// mode), 12 restarts Pr1sme at once (no reboot, no pause), anything else restarts it after
    /// a second.
    #[cfg(unix)]
    #[test]
    fn the_session_script_acts_on_each_exit_status() {
        let (code, ran, out) = session_script(EXIT_RESTART_PRISME);
        assert_eq!(code, Some(0));
        assert_eq!(ran, ["pr1sme "], "no reboot, no pause: init starts it again at once");
        assert!(out.contains("restart of Pr1sme requested"), "{out}");
        let (_, ran, _) = session_script(EXIT_RESTART_HP_OS);
        assert_eq!(ran, ["pr1sme ", "reboot -h"]);
        let (_, ran, _) = session_script(EXIT_RESTART_USB_LOADING);
        assert_eq!(ran, ["pr1sme ", "reboot -s"]);
        for status in [0, 1, 2] {
            let (_, ran, out) = session_script(status);
            assert_eq!(ran, ["pr1sme ", "sleep 1"], "status {status}: a pause, never a reboot");
            assert!(out.contains(&format!("exited with status {status}; restarting")), "{out}");
        }
        assert!(![0, 1, 2, EXIT_RESTART_HP_OS, EXIT_RESTART_USB_LOADING].contains(&EXIT_RESTART_PRISME));
    }
}
