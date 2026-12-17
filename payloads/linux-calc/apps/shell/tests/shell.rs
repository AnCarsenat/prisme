use prisme_hal::{Battery, Clock};
use prisme_shell::{Kind, Shell};
use prisme_ui::{Angle, AppAction, Entry, System};

fn sys() -> System {
    System {
        clock: Some(Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 }),
        battery: Some(Battery { percent: 87, charging: true }),
        ..System::default()
    }
}

fn out(sh: &mut Shell, s: &mut System, cmd: &str) -> (Kind, String) {
    sh.run(cmd, s);
    sh.lines().last().cloned().unwrap()
}

#[test]
fn starts_in_home_and_navigates_like_linux() {
    let (mut sh, mut s) = (Shell::new(), sys());
    assert_eq!(out(&mut sh, &mut s, "pwd").1, "/home/user");
    assert_eq!(out(&mut sh, &mut s, "ls").1, "notes.txt  programs/");
    sh.run("cd programs", &mut s);
    assert_eq!(sh.cwd(), "/home/user/programs");
    sh.run("cd ../..", &mut s);
    assert_eq!(sh.cwd(), "/home");
    sh.run("cd", &mut s);
    assert_eq!(sh.cwd(), "/home/user", "cd alone goes home");
    assert_eq!(out(&mut sh, &mut s, "cd nowhere"), (Kind::Error, "cd: nowhere: No such file or directory".into()));
    assert_eq!(out(&mut sh, &mut s, "cat /etc/hostname").1, "pr1sme");
}

#[test]
fn files_redirect_copy_move_remove() {
    let (mut sh, mut s) = (Shell::new(), sys());
    sh.run("echo \"hello  world\" > a.txt", &mut s);
    sh.run("echo again >> a.txt", &mut s);
    assert_eq!(sh.fs().read("/home/user/a.txt").unwrap(), "hello  world\nagain\n");
    sh.run("mkdir -p x/y/z", &mut s);
    assert!(sh.fs().is_dir("/home/user/x/y/z"));
    sh.run("cp a.txt x/y", &mut s);
    assert!(sh.fs().exists("/home/user/x/y/a.txt"));
    sh.run("mv a.txt b.txt", &mut s);
    assert!(!sh.fs().exists("/home/user/a.txt") && sh.fs().exists("/home/user/b.txt"));
    assert_eq!(out(&mut sh, &mut s, "rm x"), (Kind::Error, "rm: x: Is a directory (use rm -r)".into()));
    sh.run("rm -r x", &mut s);
    assert!(!sh.fs().exists("/home/user/x"));
    sh.run("touch empty", &mut s);
    sh.run("ls -l", &mut s);
    let listing: Vec<&str> = sh.lines().iter().rev().take(4).map(|(_, l)| l.as_str()).collect();
    assert!(listing.contains(&"-      0  empty"), "{listing:?}");
    assert!(listing.contains(&"d      0  programs/"), "{listing:?}");
}

#[test]
fn system_commands() {
    let (mut sh, mut s) = (Shell::new(), sys());
    assert_eq!(out(&mut sh, &mut s, "date").1, "Thu 17 Dec 2026 14:32");
    assert_eq!(out(&mut sh, &mut s, "battery").1, "Battery 0: Charging, 87%");
    assert_eq!(out(&mut sh, &mut s, "whoami").1, "user");
    assert!(out(&mut sh, &mut s, "uname -a").1.starts_with("Pr1sme pr1sme"));
    sh.run("settings angle deg", &mut s);
    assert_eq!(s.angle, Angle::Deg);
    sh.run("settings entry rpn+", &mut s);
    assert_eq!(s.entry, Entry::RpnPlus);
    assert_eq!(out(&mut sh, &mut s, "settings angle sideways").0, Kind::Error);
}

#[test]
fn it_is_not_a_calculator() {
    let (mut sh, mut s) = (Shell::new(), sys());
    assert_eq!(out(&mut sh, &mut s, "2+3"), (Kind::Error, "2+3: command not found".into()));
}

#[test]
fn history_clear_exit() {
    let (mut sh, mut s) = (Shell::new(), sys());
    sh.run("pwd", &mut s);
    sh.run("ls", &mut s);
    assert_eq!(out(&mut sh, &mut s, "history").1, "   3  history");
    sh.run("clear", &mut s);
    assert!(sh.lines().is_empty());
    assert_eq!(sh.run("exit", &mut s), AppAction::Exit);
}
