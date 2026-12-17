use prisme_hal::{Battery, Clock};
use prisme_shell::{Kind, Shell};
use prisme_ui::{Angle, Entry, System};

fn sys() -> System {
    System {
        clock: Some(Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 }),
        battery: Some(Battery { percent: 87, charging: true }),
        ..System::default()
    }
}

fn last(sh: &Shell) -> (Kind, String) {
    sh.lines().last().cloned().unwrap()
}

#[test]
fn system_commands() {
    let (mut sh, mut s) = (Shell::new(), sys());
    sh.run("date", &mut s);
    assert_eq!(last(&sh), (Kind::Output, "Thursday 17 December 2026".into()));
    sh.run("battery", &mut s);
    assert_eq!(last(&sh).1, "87%, charging");
    sh.run("angle deg", &mut s);
    assert_eq!(s.angle, Angle::Deg);
    sh.run("entry rpn", &mut s);
    assert_eq!(s.entry, Entry::Rpn);
    sh.run("theme dark", &mut s);
    assert!(s.is_dark());
    sh.run("angle sideways", &mut s);
    assert_eq!(last(&sh), (Kind::Error, "usage: angle [rad|deg]".into()));
}

#[test]
fn anything_else_is_calculated_with_the_angle_mode() {
    let (mut sh, mut s) = (Shell::new(), sys());
    sh.run("2+3*4", &mut s);
    assert_eq!(last(&sh), (Kind::Output, "14".into()));
    sh.run("ans/2", &mut s);
    assert_eq!(last(&sh).1, "7");
    s.angle = Angle::Deg;
    sh.run("sin(30)", &mut s);
    assert_eq!(last(&sh).1, "0.5");
    sh.run("foo", &mut s);
    assert_eq!(last(&sh), (Kind::Error, "unknown name: foo".into()));
}

#[test]
fn clear_and_long_lines_wrap() {
    let (mut sh, mut s) = (Shell::new(), sys());
    sh.run("clear", &mut s);
    assert!(sh.lines().is_empty());
    sh.run(&format!("echo {}", "x".repeat(80)), &mut s);
    // "> echo xxx…" (87 chars) and the 80-char output each wrap onto two 51-char lines.
    assert_eq!(sh.lines().len(), 4);
    assert!(sh.lines().iter().all(|(_, l)| l.chars().count() <= 51));
}
