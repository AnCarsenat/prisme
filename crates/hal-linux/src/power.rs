//! The power readout ([`prisme_hal::PowerReadout`]) from `/proc` and `/sys`, read-only. Every
//! lookup takes the roots (`/proc`, `/sys` on the device), so tests run on fake trees; the
//! parsers are plain functions over the files' text.
//!
//! | Part | Source |
//! |---|---|
//! | CPU busy / total | `/proc/stat`, the first `cpu` line (busy = all but idle and iowait) |
//! | processes | `/proc/<pid>/stat` (`utime + stime`), named by `comm`, or the script for a Python interpreter (`/proc/<pid>/cmdline`) |
//! | interrupts | `/proc/interrupts`, every count summed |
//! | core clock | `cpufreq` (`devices/system/cpu/cpu0/cpufreq/scaling_cur_freq`) if present, else debugfs `kernel/debug/clk/arm/clk_rate` |
//! | USB power | a `power_supply` of type `USB` or `Mains` with `online`; else the gadget controller's `class/udc/*/state` (`not attached`: no cable) |
//!
//! Nothing here writes anything (G2 safety rules: no PMIC access, no cpufreq changes).

use alloc::string::String;
use alloc::vec::Vec;
use std::fs;
use std::path::Path;

use prisme_hal::ProcCpu;

fn read_trim(p: &Path) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().into())
}

/// `/proc/stat`'s first `cpu` line: (busy, total) clock ticks since boot.
pub fn parse_stat(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let v: Vec<u64> = line.split_whitespace().skip(1).filter_map(|f| f.parse().ok()).collect();
    if v.len() < 4 {
        return None;
    }
    // user nice system idle iowait irq softirq steal (guest times are already in user/nice).
    let total: u64 = v.iter().take(8).sum();
    let idle = v[3] + v.get(4).copied().unwrap_or(0);
    Some((total - idle, total))
}

/// `/proc/<pid>/stat`: (comm, utime + stime). The name is between the first `(` and the last
/// `)`: it may hold spaces and parentheses itself.
pub fn parse_pid_stat(text: &str) -> Option<(String, u64)> {
    let (open, close) = (text.find('(')?, text.rfind(')')?);
    let name = text.get(open + 1..close)?.into();
    // After ")": state(3) ppid pgrp session tty tpgid flags minflt cminflt majflt cmajflt utime(14) stime(15).
    let rest: Vec<&str> = text.get(close + 1..)?.split_whitespace().collect();
    let utime: u64 = rest.get(11)?.parse().ok()?;
    let stime: u64 = rest.get(12)?.parse().ok()?;
    Some((name, utime + stime))
}

/// What to call a process: the script a Python interpreter runs (`python3 loop.py` → `loop.py`),
/// else its `comm`. `cmdline` is NUL-separated.
pub fn process_name(comm: &str, cmdline: &[u8]) -> String {
    let interp = comm.starts_with("python") || comm == "py" || comm == "micropython";
    if interp {
        let script = cmdline
            .split(|b| *b == 0)
            .skip(1)
            .filter_map(|a| core::str::from_utf8(a).ok())
            .find(|a| a.ends_with(".py"));
        if let Some(s) = script {
            return s.rsplit('/').next().unwrap_or(s).into();
        }
    }
    comm.into()
}

/// `/proc/interrupts`: every count of every line and CPU, summed.
pub fn parse_interrupts(text: &str) -> u64 {
    text.lines()
        .skip(1) // the CPU header
        .filter_map(|l| l.split_once(':'))
        .map(|(_, counts)| counts.split_whitespace().map_while(|f| f.parse::<u64>().ok()).sum::<u64>())
        .sum()
}

/// Every process under `proc` with its CPU time.
pub fn processes(proc: &Path) -> Vec<ProcCpu> {
    let mut v = Vec::new();
    for e in fs::read_dir(proc).into_iter().flatten().flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let Ok(stat) = fs::read_to_string(e.path().join("stat")) else { continue };
        let Some((comm, ticks)) = parse_pid_stat(&stat) else { continue };
        let cmdline = fs::read(e.path().join("cmdline")).unwrap_or_default();
        v.push(ProcCpu { pid, name: process_name(&comm, &cmdline), ticks });
    }
    v.sort_by_key(|p| p.pid);
    v
}

/// The ARM core clock in MHz: cpufreq's current frequency if the kernel has cpufreq, else the
/// clock framework's debugfs (the G2 image: no cpufreq, debugfs mounted read-only).
pub fn cpu_mhz(sys: &Path) -> Option<u32> {
    let khz =
        read_trim(&sys.join("devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")).and_then(|s| s.parse::<u64>().ok());
    if let Some(k) = khz {
        return Some(((k + 500) / 1000) as u32);
    }
    let hz = read_trim(&sys.join("kernel/debug/clk/arm/clk_rate"))?.parse::<u64>().ok()?;
    Some(((hz + 500_000) / 1_000_000) as u32)
}

/// External power present: a USB or Mains supply's `online`, else the USB gadget controller's
/// state (`not attached` means no cable; anything else, VBUS is there). `None`: nothing says.
pub fn usb_present(sys: &Path) -> Option<bool> {
    let mut seen = None;
    for d in crate::sysfs::entries(&sys.join("class/power_supply")) {
        let kind = read_trim(&d.join("type"));
        if matches!(kind.as_deref(), Some("USB") | Some("Mains")) {
            if let Some(on) = read_trim(&d.join("online")) {
                seen = Some(seen.unwrap_or(false) || on == "1");
            }
        }
    }
    if seen.is_some() {
        return seen;
    }
    crate::sysfs::entries(&sys.join("class/udc"))
        .into_iter()
        .find_map(|d| read_trim(&d.join("state")))
        .map(|s| s != "not attached")
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use std::path::PathBuf;

    const STAT: &str = "cpu  4705 150 1120 16250 520 20 35 0 0 0\n\
                        cpu0 4705 150 1120 16250 520 20 35 0 0 0\n\
                        intr 114930548 113199788 3 0 5 263 0 4 [...]\n\
                        ctxt 1990473\nbtime 1062191376\nprocesses 2915\n";

    #[test]
    fn stat_busy_and_total() {
        // total = 4705+150+1120+16250+520+20+35+0 = 22800; idle = 16250+520.
        assert_eq!(parse_stat(STAT), Some((22800 - 16770, 22800)));
        assert_eq!(parse_stat("cpu0 1 2 3 4\n"), None, "only the summary line counts");
        assert_eq!(parse_stat("cpu  1 2\n"), None);
        assert_eq!(parse_stat(""), None);
        // An old kernel with four fields.
        assert_eq!(parse_stat("cpu 10 0 10 80\n"), Some((20, 100)));
    }

    #[test]
    fn pid_stat_with_awkward_names() {
        let s = "305 (giac) S 210 210 210 0 -1 4194560 812 0 0 0 1234 56 0 0 20 0 1 0 900 4567 89\n";
        assert_eq!(parse_pid_stat(s), Some(("giac".into(), 1290)));
        let s = "77 (my (odd) app) R 1 77 77 0 -1 0 0 0 0 0 7 3 0 0 20 0 1 0 1 1 1\n";
        assert_eq!(parse_pid_stat(s), Some(("my (odd) app".into(), 10)));
        assert_eq!(parse_pid_stat("1 (init) S 0"), None, "cut short");
        assert_eq!(parse_pid_stat("garbage"), None);
    }

    #[test]
    fn python_processes_are_named_by_their_script() {
        assert_eq!(process_name("python3", b"python3\0/home/user/programs/loop.py\0"), "loop.py");
        assert_eq!(process_name("python3", b"python3\0-u\0-c\0print(1)\0"), "python3", "no script");
        assert_eq!(process_name("doom", b"/apps/doom/doom\0-iwad\0x.wad\0"), "doom");
        assert_eq!(process_name("micropython", b"micropython\0a.py\0"), "a.py");
    }

    #[test]
    fn interrupts_are_summed() {
        let t = "           CPU0       \n 16:     123456       GPC  55 Level     i.MX Timer Tick\n\
                 47:        789       GPC  40 Level     2184000.usb\nIPI0:          0  CPU wakeup interrupts\nErr:          0\n";
        assert_eq!(parse_interrupts(t), 123456 + 789);
        assert_eq!(parse_interrupts(""), 0);
    }

    struct Tree(PathBuf);

    impl Tree {
        fn new(tag: &str) -> Tree {
            let p = std::env::temp_dir().join(format!("prisme-power-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Tree(p)
        }

        fn file(&self, rel: &str, data: &[u8]) -> &Self {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, data).unwrap();
            self
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn processes_from_a_proc_tree() {
        let t = Tree::new("proc");
        t.file("1/stat", b"1 (init) S 0 1 1 0 -1 0 0 0 0 0 5 5 0 0 20 0 1 0 1 1 1\n")
            .file("1/cmdline", b"init\0")
            .file("412/stat", b"412 (python3) R 210 1 1 0 -1 0 0 0 0 0 900 100 0 0 20 0 1 0 1 1 1\n")
            .file("412/cmdline", b"python3\0/home/user/programs/spin.py\0")
            .file("self/stat", b"ignored")
            .file("stat", STAT.as_bytes());
        let p = processes(&t.0);
        assert_eq!(
            p,
            [
                ProcCpu { pid: 1, name: "init".into(), ticks: 10 },
                ProcCpu { pid: 412, name: "spin.py".into(), ticks: 1000 }
            ]
        );
    }

    #[test]
    fn clock_from_cpufreq_or_debugfs() {
        let t = Tree::new("mhz");
        assert_eq!(cpu_mhz(&t.0), None);
        t.file("kernel/debug/clk/arm/clk_rate", b"396000000\n");
        assert_eq!(cpu_mhz(&t.0), Some(396));
        t.file("devices/system/cpu/cpu0/cpufreq/scaling_cur_freq", b"792000\n");
        assert_eq!(cpu_mhz(&t.0), Some(792), "cpufreq first");
    }

    #[test]
    fn usb_power_from_a_supply_or_the_gadget() {
        let t = Tree::new("usb");
        assert_eq!(usb_present(&t.0), None, "nothing says");
        t.file("class/udc/ci_hdrc.0/state", b"not attached\n");
        assert_eq!(usb_present(&t.0), Some(false));
        t.file("class/udc/ci_hdrc.0/state", b"configured\n");
        assert_eq!(usb_present(&t.0), Some(true));
        // A supply with `online` wins over the gadget.
        t.file("class/power_supply/usb/type", b"USB\n").file("class/power_supply/usb/online", b"0\n");
        assert_eq!(usb_present(&t.0), Some(false));
        t.file("class/power_supply/ac/type", b"Mains\n").file("class/power_supply/ac/online", b"1\n");
        assert_eq!(usb_present(&t.0), Some(true));
    }
}
