use std::path::PathBuf;

use prisme_hal::headless::{read_png_rgb, write_png, Headless};
use prisme_hal::{Battery, BootSource, Clock, Event, Framebuffer, Key, TouchPhase};
use prisme_launcher::{run, Action, AppId, Ended, Host, HostAction, Launcher, Theme, DARK, LIGHT};
use prisme_ui::{Angle, Entry, System};

fn key(k: Key) -> Event {
    Event::Key { key: k, pressed: true }
}

fn tap(x: u16, y: u16) -> Event {
    Event::Touch { x, y, phase: TouchPhase::Up }
}

/// What the host draws, as RGB pixels.
fn shot(h: &Host) -> Vec<[u8; 3]> {
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    fb.to_rgb888()
}

const CLOCK: Clock = Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 };
const BATTERY: Battery = Battery { percent: 87, charging: false, plugged: false, full: false };

fn host(theme: Theme) -> Host {
    Host::new(System { theme, clock: Some(CLOCK), battery: Some(BATTERY), ..System::default() })
}

/// The G2 keys a person presses to type `s`: digits and operators directly, lowercase letters as
/// Alpha, key; capitals as Shift, Alpha, key.
fn keys_for(s: &str) -> Vec<Key> {
    const DIGITS: [Key; 10] =
        [Key::D0, Key::D1, Key::D2, Key::D3, Key::D4, Key::D5, Key::D6, Key::D7, Key::D8, Key::D9];
    let mut out = Vec::new();
    for c in s.chars() {
        let k = match c {
            '0'..='9' => DIGITS[c as usize - '0' as usize],
            '+' => Key::Plus,
            '-' => Key::Minus,
            '*' => Key::Multiply,
            '/' => Key::Divide,
            '^' => Key::Pow,
            '.' => Key::Dot,
            ' ' => Key::Space,
            '(' => Key::Paren,
            '[' => {
                out.push(Key::Shift);
                Key::Paren
            }
            ']' => Key::Right,
            ',' => Key::Comma,
            '=' => {
                out.push(Key::Shift);
                Key::Dot
            }
            '<' => {
                out.push(Key::Shift);
                Key::D4
            }
            '>' => {
                out.push(Key::Shift);
                Key::D5
            }
            ')' => Key::Right, // Paren typed "()": step over the closing bracket
            c if c.is_ascii_lowercase() => {
                out.push(Key::Alpha);
                Key::for_alpha(c).unwrap()
            }
            c if c.is_ascii_uppercase() => {
                out.extend([Key::Shift, Key::Alpha]);
                Key::for_alpha(c.to_ascii_lowercase()).unwrap()
            }
            // Other Alpha legends: # : " _ ;
            c if Key::for_alpha(c).is_some() => {
                out.push(Key::Alpha);
                Key::for_alpha(c).unwrap()
            }
            c => panic!("no key for {c:?}"),
        };
        out.push(k);
    }
    out
}

/// Press and release each key, as the keyboard does (a modifier held down holds for every
/// key pressed while it is down: prisme_ui::held).
fn press(h: &mut Host, keys: &[Key]) {
    for &k in keys {
        h.handle(key(k));
        h.handle(Event::Key { key: k, pressed: false });
    }
}

fn type_line(h: &mut Host, s: &str) {
    press(h, &keys_for(s));
    h.handle(key(Key::Enter));
}

// ---- home screen ----

#[test]
fn light_is_the_default_theme_and_textbook_the_default_entry() {
    let s = System::default();
    assert_eq!(s.theme, LIGHT);
    assert_eq!(s.entry, Entry::Textbook);
    assert_eq!(Theme::default(), LIGHT);
}

#[test]
fn left_right_step_through_all_apps_and_wrap() {
    let mut l = Launcher::new();
    assert_eq!(l.selected(), AppId::Cas);
    assert_eq!(l.handle(key(Key::Right)), Action::Redraw);
    assert_eq!(l.selected(), AppId::Calc);
    l.handle(key(Key::Left));
    l.handle(key(Key::Left));
    assert_eq!(l.selected(), AppId::Sheet, "left from the first app wraps to the last");
    l.handle(key(Key::Right));
    assert_eq!(l.selected(), AppId::Cas, "and right from the last back to the first");
}

#[test]
fn up_down_stay_in_the_column_and_skip_empty_cells() {
    let mut l = Launcher::new();
    l.handle(key(Key::Down));
    assert_eq!(l.selected(), AppId::Editor);
    l.handle(key(Key::Down));
    assert_eq!(l.selected(), AppId::Matrix, "the third row");
    l.handle(key(Key::Down));
    assert_eq!(l.selected(), AppId::Cas, "down past the last row wraps to the top");
    l.handle(key(Key::Up));
    assert_eq!(l.selected(), AppId::Matrix, "up from the top wraps to the lowest app in the column");
    let mut l = Launcher::new();
    l.handle(key(Key::Right));
    l.handle(key(Key::Down));
    assert_eq!(l.selected(), AppId::Files);
    l.handle(key(Key::Down));
    assert_eq!(l.selected(), AppId::Solve, "the third row, second column");
    let mut l = Launcher::new();
    l.handle(key(Key::Right));
    l.handle(key(Key::Right));
    l.handle(key(Key::Down));
    assert_eq!(l.selected(), AppId::Settings);
    l.handle(key(Key::Down));
    assert_eq!(l.selected(), AppId::Stats, "the third row, third column");
    let mut l = Launcher::new();
    for _ in 0..4 {
        l.handle(key(Key::Right));
    }
    assert_eq!(l.selected(), AppId::Shell);
    l.handle(key(Key::Down));
    assert_eq!(l.selected(), AppId::Program);
    l.handle(key(Key::Down));
    assert_eq!(l.selected(), AppId::Shell, "the empty third row is skipped");
}

#[test]
fn digits_open_directly_and_alpha_selects_by_initial() {
    let mut l = Launcher::new();
    assert_eq!(l.handle(key(Key::D5)), Action::Launch(AppId::Shell));
    assert_eq!(l.handle(key(Key::D9)), Action::Launch(AppId::About));
    assert_eq!(l.handle(key(Key::D0)), Action::Launch(AppId::Program), "0: the tenth");
    // Alpha + E: the first app starting with E.
    l.handle(key(Key::Alpha));
    assert_eq!(l.handle(key(Key::for_alpha('e').unwrap())), Action::Redraw);
    assert_eq!(l.selected(), AppId::Editor);
    // After Alpha, a digit key is a letter, not an app number: Alpha + 1 is "Y" — no app.
    l.handle(key(Key::Alpha));
    assert_eq!(l.handle(key(Key::D1)), Action::None);
    assert_eq!(l.selected(), AppId::Editor);
}

#[test]
fn letters_open_the_apps_after_the_tenth_as_the_toolbox_picks_its_lines() {
    // As in the Toolbox: 1-9, 0, then A, B, C... and a letter key needs no Alpha.
    let mut l = Launcher::new();
    assert_eq!(l.handle(key(Key::for_alpha('a').unwrap())), Action::Launch(AppId::Matrix), "A: the 11th");
    assert_eq!(l.handle(key(Key::Toolbox)), Action::Launch(AppId::Solve), "B: the Toolbox key");
    assert_eq!(l.handle(key(Key::Template)), Action::Launch(AppId::Stats), "C");
    assert_eq!(l.handle(key(Key::Xttn)), Action::Launch(AppId::Sheet), "D: the x t θ n key");
    assert_eq!(l.selected(), AppId::Sheet);
    // No 15th app: E does nothing, nor does a letter further on.
    assert_eq!(l.handle(key(Key::AbC)), Action::None);
    assert_eq!(l.handle(key(Key::Sin)), Action::None, "G");
    assert_eq!(l.selected(), AppId::Sheet);
    // The same numbers as the menus use for their lines.
    for (i, c) in [(0, '1'), (9, '0'), (10, 'A'), (12, 'C')] {
        assert_eq!(prisme_ui::menu::label(i), Some(c));
    }
}

#[test]
fn letters_follow_the_sort_order_like_digits() {
    let mut l = Launcher::new();
    l.handle(tap(53 + 10, 232)); // Sort: A to Z
    assert_eq!(l.sort(), prisme_launcher::Sort::Alphabetical);
    // About CAS Calc Editor Files Graph Matrices Program Python Settings | Sheet Shell Solve Stats
    assert_eq!(l.handle(key(Key::D1)), Action::Launch(AppId::About));
    assert_eq!(l.handle(key(Key::D0)), Action::Launch(AppId::Settings));
    assert_eq!(l.handle(key(Key::Vars)), Action::Launch(AppId::Sheet), "A");
    assert_eq!(l.handle(key(Key::Template)), Action::Launch(AppId::Solve), "C");
    assert_eq!(l.handle(key(Key::Xttn)), Action::Launch(AppId::Stats), "D");
}

#[test]
fn letter_keys_open_apps_from_the_host_too() {
    let mut h = host(LIGHT);
    press(&mut h, &[Key::Vars]);
    assert_eq!(h.app_name(), Some("Matrices"));
    press(&mut h, &[Key::Apps, Key::Toolbox]);
    assert_eq!(h.app_name(), Some("Solve"), "on the home screen the Toolbox key is B");
    // Alpha + letter still only selects by name (the letter does not open its cell).
    press(&mut h, &[Key::Apps, Key::Alpha, Key::Template]);
    assert_eq!(h.app_name(), None);
    assert_eq!(h.home.selected(), AppId::Cas, "Alpha C: the first app starting with C");
}

#[test]
fn tap_opens_the_cell_under_the_finger() {
    let mut l = Launcher::new();
    assert_eq!(l.handle(tap(10, 90)), Action::Launch(AppId::Editor));
    assert_eq!(Launcher::new().hit(10, 5), None, "top bar");
    assert_eq!(Launcher::new().hit(300, 90), Some(9), "Program");
    assert_eq!(Launcher::new().hit(10, 150), Some(10), "Matrices");
    assert_eq!(Launcher::new().hit(100, 150), Some(11), "Solve");
    assert_eq!(Launcher::new().hit(150, 150), Some(12), "Stats");
    assert_eq!(Launcher::new().hit(200, 150), Some(13), "Sheet");
    assert_eq!(Launcher::new().hit(270, 150), None, "empty cell");
    assert_eq!(Launcher::new().hit(10, 220), None, "bottom line");
}

// ---- global behaviour, like the HP Prime ----

#[test]
fn keys_work_as_on_hp_os() {
    let mut h = host(LIGHT);
    h.handle(key(Key::Home));
    assert_eq!(h.app_name(), Some("Calc"), "Home: the Home view (the calculator)");
    h.handle(key(Key::Cas));
    assert_eq!(h.app_name(), Some("CAS"), "CAS: the CAS");
    press(&mut h, &[Key::Shift, Key::Home]);
    assert_eq!(h.app_name(), Some("Settings"), "Shift+Home: settings");
    h.handle(key(Key::Apps));
    assert_eq!(h.app_name(), None, "Apps: the Application Library");
    h.handle(key(Key::Home));
    golden(&h, "home-view.png");
}

#[test]
fn shift_esc_clears_the_history() {
    let mut h = host(LIGHT);
    h.handle(key(Key::Home));
    let empty = screen(&h);
    type_line(&mut h, "1+2");
    assert_ne!(screen(&h), empty);
    press(&mut h, &[Key::Shift, Key::Esc]);
    assert_eq!(screen(&h), empty, "Clear: history gone");
    assert_eq!(h.app_name(), Some("Calc"), "and still in the app");
}

#[test]
fn library_sort_and_reset() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D2)); // Calc
    type_line(&mut h, "6*7");
    h.handle(key(Key::Apps));
    assert_eq!(h.kept(), 1);
    // Reset (soft key 1), then OK: Calc loses its history.
    h.handle(tap(10, 230));
    golden(&h, "library-reset.png");
    h.handle(key(Key::Enter));
    assert_eq!(h.kept(), 0);
    // Sort: fixed -> A to Z: About first.
    h.handle(tap(53 + 10, 230));
    assert_eq!(h.home.sort(), prisme_launcher::Sort::Alphabetical);
    h.handle(key(Key::D1));
    assert_eq!(h.app_name(), Some("About"));
}

#[test]
fn tapping_the_angle_in_the_top_bar_switches_rad_and_deg() {
    let mut h = host(LIGHT);
    let x = (150..300)
        .find(|&x| prisme_ui::topbar::hit(&h.sys, x, 6) == Some(prisme_ui::topbar::TopBarHit::Angle))
        .expect("angle label on the bar");
    assert_eq!(h.handle(tap(x, 6)), HostAction::Redraw);
    assert_eq!(h.sys.angle, Angle::Deg);
    h.handle(tap(x, 6));
    assert_eq!(h.sys.angle, Angle::Rad);
    h.handle(tap(30, 6));
    assert!(h.panel_open(), "tapping the time opens the status panel");
    h.handle(key(Key::Esc));
    assert!(!h.panel_open());
}

#[test]
fn apps_key_returns_home_and_on_turns_the_screen_off_everywhere() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D2));
    assert_eq!(h.app_name(), Some("Calc"));
    assert_eq!(h.handle(key(Key::On)), HostAction::ScreenOff);
    h.handle(key(Key::Apps));
    assert_eq!(h.app_name(), None);
    assert_eq!(h.handle(key(Key::On)), HostAction::ScreenOff, "on the home screen too");
}

#[test]
fn run_loop_turns_the_screen_off_with_backlight_off_and_on() {
    let mut p = Headless::new();
    p.tap_key(Key::On).tap_key(Key::D1).tap_key(Key::Esc);
    run(&mut p, LIGHT);
    assert_eq!((p.screen_offs, p.suspends, p.power_offs), (1, 0, 0), "On: the screen off, not Off");
    assert_eq!(p.backlight, Some(255), "backlight restored after the wake");
}

// ---- Off: Shift+On, as on HP OS: at once, a suspend that keeps everything ----

#[test]
fn shift_on_is_off_at_once_and_keeps_everything() {
    let mut h = host(LIGHT);
    h.sys.boot = BootSource::Ram;
    h.handle(key(Key::D2)); // Calc
    for k in [Key::D4, Key::D2] {
        h.handle(key(k));
    }
    let before = shot(&h);
    h.take_log();
    press(&mut h, &[Key::Shift]);
    assert_eq!(h.handle(key(Key::On)), HostAction::Suspend, "no question: nothing is lost");
    assert_eq!(h.take_log(), ["off: suspend (Shift+On)"]);
    // Awake: the same app, the same entry line, Shift spent.
    assert_eq!(h.app_name(), Some("Calc"));
    assert_eq!(shot(&h), before, "the screen as it was");
    assert_eq!(h.handle(key(Key::D7)), HostAction::Redraw, "a digit types (Shift was cleared)");
    // Plain On is still the screen off.
    assert_eq!(h.handle(key(Key::On)), HostAction::ScreenOff);
}

/// The run loop: Shift+On suspends the platform with the backlight off, and turns it back on
/// after the wake; no power-off.
#[test]
fn run_loop_suspends_on_shift_on() {
    let mut p = Headless::new();
    p.tap_key(Key::Shift).tap_key(Key::On).tap_key(Key::D1).tap_key(Key::Esc);
    let mut lines = Vec::new();
    prisme_launcher::run_logged(&mut p, LIGHT, prisme_fs::shared(), &mut |l| lines.push(l.to_string()));
    assert_eq!((p.suspends, p.screen_offs, p.power_offs), (1, 0, 0));
    assert_eq!(p.backlight, Some(255), "backlight restored after the wake");
    assert!(lines.iter().any(|l| l == "off: suspend (Shift+On)"), "{lines:?}");
}

/// Off during an exam: allowed, and the exam is still on after the wake-up, with its blocked
/// apps and time limit as they were (a suspend keeps the RAM; nothing restarts).
#[test]
fn off_keeps_the_exam_on() {
    let mut h = host(LIGHT);
    h.sys.exam = true;
    h.tick();
    h.take_log();
    press(&mut h, &[Key::Shift]);
    assert_eq!(h.handle(key(Key::On)), HostAction::Suspend);
    assert!(h.take_log().iter().any(|l| l.contains("during an exam")), "logged");
    h.tick();
    assert!(h.sys.exam, "still in exam mode after the wake");
}

/// Settings > System > Power off: the real power-off, last of the System rows (Up from the
/// first row reaches it on every boot), after a question that says what is lost. The build is
/// pinned so the images do not change with every commit.
fn settings_power_off(h: &mut Host) {
    pinned_settings(h);
    for k in [Key::D3, Key::Up, Key::Enter] {
        h.handle(key(k));
    }
}

#[test]
fn power_off_is_in_settings_and_asks_first() {
    let mut h = host(LIGHT);
    h.sys.boot = BootSource::Ram;
    h.take_log();
    settings_power_off(&mut h);
    assert_eq!(h.app_name(), Some("Settings"));
    golden(&h, "power-off-question.png");
    assert!(h.take_log().is_empty(), "nothing requested yet");
    assert_eq!(h.handle(key(Key::Esc)), HostAction::Redraw, "Esc keeps it on");
    assert_eq!(h.handle(key(Key::Enter)), HostAction::Redraw, "Enter asks again");
    assert_eq!(h.handle(key(Key::Enter)), HostAction::PowerOff, "Enter: off");
    assert_eq!(h.take_log(), ["off: power-off requested"]);
    // The OK soft key too.
    h.handle(key(Key::Enter));
    assert_eq!(h.handle(tap(5 * 53 + 20, 235)), HostAction::PowerOff, "OK soft key");
}

/// What a power-off loses and what the next On starts depend on the boot: after a NAND boot
/// the next On starts Pr1sme again (HP OS is erased), after a RAM boot what the NAND holds.
/// The files are kept only after a NAND boot with Pr1sme's storage mounted; every other case says
/// they are lost. Each question fits the screen.
#[test]
fn the_power_off_question_follows_the_boot_source() {
    use prisme_launcher::{
        off_question, OFF_QUESTION_NAND, OFF_QUESTION_NAND_KEPT, OFF_QUESTION_RAM, OFF_QUESTION_UNKNOWN,
    };
    assert_eq!(off_question(BootSource::Ram, false), OFF_QUESTION_RAM);
    assert_eq!(off_question(BootSource::Nand, false), OFF_QUESTION_NAND);
    assert_eq!(off_question(BootSource::Nand, true), OFF_QUESTION_NAND_KEPT);
    assert_eq!(off_question(BootSource::Unknown, false), OFF_QUESTION_UNKNOWN);
    assert_eq!(off_question(BootSource::Ram, true), OFF_QUESTION_RAM, "kept only on a NAND boot's storage");
    assert!(OFF_QUESTION_NAND_KEPT.contains("kept") && !OFF_QUESTION_NAND_KEPT.contains("lost"));
    assert!(OFF_QUESTION_NAND_KEPT.contains("starts Pr1sme again") && !OFF_QUESTION_NAND_KEPT.contains("HP OS"));
    assert!(OFF_QUESTION_NAND.contains("lost") && OFF_QUESTION_NAND.contains("starts Pr1sme again"));
    assert!(!OFF_QUESTION_NAND.contains("HP OS"), "HP OS is erased after a NAND install");
    assert!(OFF_QUESTION_RAM.contains("lost") && OFF_QUESTION_RAM.contains("HP OS, if still there"));
    assert!(OFF_QUESTION_UNKNOWN.contains("lost") && !OFF_QUESTION_UNKNOWN.contains("HP OS"));
    for (boot, kept) in
        [(BootSource::Ram, false), (BootSource::Nand, false), (BootSource::Nand, true), (BootSource::Unknown, false)]
    {
        let lines = prisme_ui::font::wrap(off_question(boot, kept), 320 - 20);
        assert!(lines.len() <= 3, "{boot:?}: short, three lines at most: {lines:?}");
    }
    let mut h = host(LIGHT);
    h.sys.boot = BootSource::Nand;
    settings_power_off(&mut h);
    golden(&h, "power-off-question-nand.png");
    assert_eq!(h.handle(key(Key::Enter)), HostAction::PowerOff, "the same after a NAND boot");
}

/// The run loop takes the boot source from the platform: after a NAND boot, Settings > System
/// has no Restart to HP OS, so the keys that chose it on a RAM boot reach USB loading mode.
#[test]
fn run_loop_takes_the_boot_source_from_the_platform() {
    let keys = [Key::D8, Key::D3, Key::Down, Key::Down, Key::Enter, Key::Enter];
    let mut p = Headless::new();
    p.boot = BootSource::Ram;
    for k in keys {
        p.tap_key(k);
    }
    assert_eq!(run(&mut p, LIGHT), Ended::RestartToHpOs);
    let mut p = Headless::new();
    p.boot = BootSource::Nand;
    for k in keys {
        p.tap_key(k);
    }
    assert_eq!(run(&mut p, LIGHT), Ended::RestartToUsbLoading, "the HP OS row is information");
}

/// HP OS turns off during an exam; so does Pr1sme's Power off: it ends Pr1sme and the exam
/// with it (both are in RAM), and the request says so in the log.
#[test]
fn power_off_is_allowed_during_an_exam() {
    let mut h = host(LIGHT);
    h.sys.exam = true;
    h.tick();
    h.take_log();
    settings_power_off(&mut h);
    assert_eq!(h.handle(key(Key::Enter)), HostAction::PowerOff);
    assert!(h.sys.exam, "the host does not end the exam itself");
    assert!(h.take_log().iter().any(|l| l.contains("during an exam")), "logged");
}

/// The run loop asks the platform to power off; if the machine is still on, Off (a suspend)
/// instead, and the loop goes on: the exam, the apps, the files as they were.
#[test]
fn run_loop_powers_off_and_suspends_if_still_on() {
    let mut p = Headless::new();
    for k in [Key::D8, Key::D3, Key::Up, Key::Enter, Key::Enter, Key::D1, Key::Esc] {
        p.tap_key(k);
    }
    let mut lines = Vec::new();
    let ended = prisme_launcher::run_logged(&mut p, LIGHT, prisme_fs::shared(), &mut |l| lines.push(l.to_string()));
    assert_eq!(ended, Ended::Closed);
    assert_eq!(p.power_offs, 1);
    assert_eq!(p.suspends, 1, "still on: Off instead");
    assert_eq!(p.backlight, Some(255), "and back on after the wake");
    assert!(lines.iter().any(|l| l == "off: power-off requested"), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("still on; Off (suspend) instead")), "{lines:?}");
    // Cancelled: no power-off at all.
    let mut p = Headless::new();
    for k in [Key::D8, Key::D3, Key::Up, Key::Enter, Key::Esc, Key::D1] {
        p.tap_key(k);
    }
    run(&mut p, LIGHT);
    assert_eq!((p.power_offs, p.suspends), (0, 0));
}

// ---- golden images of every screen. Regenerate with `UPDATE_GOLDEN=1 cargo test`. ----

fn golden(h: &Host, file: &str) {
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(file);
    if std::env::var_os("UPDATE_GOLDEN").is_some() || !path.exists() {
        write_png(&fb, &path).unwrap();
        if std::env::var_os("UPDATE_GOLDEN").is_none() {
            panic!("golden image was missing: created {}, review and commit it", path.display());
        }
    }
    let want = read_png_rgb(&path).unwrap();
    let diff = want.iter().zip(&fb.to_rgb888()).filter(|(a, b)| a != b).count();
    assert_eq!(diff, 0, "{diff} pixels differ from {}", path.display());
}

#[test]
fn golden_home_light() {
    golden(&host(LIGHT), "home-light.png");
}

#[test]
fn golden_home_dark() {
    golden(&host(DARK), "home-dark.png");
}

/// The cells after the tenth are labelled A, B, C (their keys); Alpha M selected Matrices, and
/// its long description stops short of the hint.
#[test]
fn golden_library_letters() {
    let mut h = host(LIGHT);
    press(&mut h, &[Key::Alpha, Key::Neg]);
    assert_eq!(h.home.selected(), AppId::Matrix);
    golden(&h, "library-letters.png");
}

#[test]
fn golden_status_panel() {
    let mut h = host(LIGHT);
    h.handle(tap(30, 6)); // the time in the top bar
    golden(&h, "panel.png");
}

#[test]
fn golden_calc_textbook() {
    let mut h = host(LIGHT);
    h.sys.angle = Angle::Deg;
    h.handle(key(Key::D2));
    press(&mut h, &[Key::Sin, Key::D3, Key::D0]);
    h.handle(key(Key::Enter));
    type_line(&mut h, "(1+2)/3^2");
    press(&mut h, &[Key::Shift, Key::Square, Key::D2]);
    h.handle(key(Key::Enter));
    // 2^10 − 1/4, typed in 2D: → leaves the exponent before the minus.
    press(&mut h, &[Key::D2, Key::Pow, Key::D1, Key::D0, Key::Right, Key::Minus, Key::D1, Key::Divide, Key::D4]);
    h.handle(key(Key::Enter));
    // A fraction being typed: the cursor is in the denominator.
    press(&mut h, &[Key::D1, Key::Plus, Key::Xttn, Key::Divide, Key::D3]);
    golden(&h, "calc-textbook.png");
}

#[test]
fn golden_calc_tap_moves_the_cursor() {
    // As the simulator sends a mouse click: finger down, then up, through the launcher.
    let mut h = host(LIGHT);
    h.handle(key(Key::D2));
    let keys = [Key::D1, Key::Plus, Key::Xttn, Key::Divide, Key::D3, Key::Right, Key::Minus, Key::D2];
    press(&mut h, &keys);
    // Where Calc draws that line: its baseline on the bottom edge, growing upwards.
    let mut m = prisme_ui::mathinput::MathInput::new();
    for k in keys {
        m.key(k);
    }
    let (_, _, down) = m.metrics();
    let input_y = prisme_ui::CONTENT.top_left.y + prisme_ui::CONTENT.size.height as i32 - prisme_ui::font::ROW - 2;
    let ch = prisme_ui::font::CH;
    let base = (input_y + ch - 3).min(input_y + ch - down);
    // The right of the x, over the fraction bar: the cursor goes after the x, in the numerator.
    let x = 6 + prisme_ui::font::advance("1+") + 3 + prisme_ui::font::advance("x") - 1;
    let y = base - ch / 3 - 3;
    for phase in [TouchPhase::Down, TouchPhase::Up] {
        h.handle(Event::Touch { x: x as u16, y: y as u16, phase });
    }
    press(&mut h, &[Key::Square]);
    golden(&h, "calc-tap-cursor.png");
}

#[test]
fn golden_calc_rpn() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::Rpn;
    h.handle(key(Key::D2));
    // 3 Enter 4 +  ->  7
    press(&mut h, &[Key::D3, Key::Enter, Key::D4, Key::Plus]);
    // 2 Enter 10 x^y  ->  1024
    press(&mut h, &[Key::D2, Key::Enter, Key::D1, Key::D0, Key::Pow]);
    // 30 SIN in degrees -> 0.5, with 1.5 being typed.
    h.sys.angle = Angle::Deg;
    press(&mut h, &[Key::D3, Key::D0, Key::Sin, Key::D1, Key::Dot, Key::D5]);
    golden(&h, "calc-rpn.png");
}

#[test]
fn golden_shell() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D5));
    type_line(&mut h, "ls");
    type_line(&mut h, "cat notes.txt");
    type_line(&mut h, "mkdir work");
    type_line(&mut h, "cd work");
    type_line(&mut h, "date");
    type_line(&mut h, "battery");
    type_line(&mut h, "foo");
    press(&mut h, &keys_for("uname"));
    golden(&h, "shell.png");
}

/// Shift and Alpha, NumWorks' way, in a text line (Shell) and in Textbook (Calc): the badge at
/// the right end of the line says what the next key types. `a*` small letters locked, Shift in
/// the lock: `A*`; one Shift, Alpha in Calc: `A`.
#[test]
fn golden_typing_badges() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D5));
    // Alpha, Alpha: "ls" in small letters, then Shift switches the lock to capitals.
    press(&mut h, &[Key::Alpha, Key::Alpha, Key::Square, Key::D9]);
    golden(&h, "typing-lower-lock.png");
    press(&mut h, &[Key::Shift]);
    golden(&h, "typing-upper-lock.png");
    // That Shift chose the case: it starts no Shift combination, Home is the Home view.
    h.handle(key(Key::Home));
    assert_eq!(h.app_name(), Some("Calc"), "Shift in a lock is not Shift+Home");
    // Alpha, Shift: one capital (the other order of Shift, Alpha).
    press(&mut h, &[Key::D2, Key::Alpha, Key::Shift]);
    golden(&h, "typing-capital.png");
    press(&mut h, &[Key::Shift, Key::Menu]);
    assert_eq!(h.softkeys_armed(), None, "Alpha, Shift, Shift: a small letter, not Shift+Menu");
    // The letter typed ("a" on Vars), Alpha is off: Shift starts Shift+Home again.
    press(&mut h, &[Key::Vars, Key::Shift, Key::Home]);
    assert_eq!(h.app_name(), Some("Settings"));
}

/// A PC keyboard's characters (`Event::Char`) type themselves whatever Shift and Alpha are, and
/// an Alpha lock stays on: the G2 key pressed after them still types its letter.
#[test]
fn pc_characters_keep_an_alpha_lock() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D5)); // Shell
    let chars = |h: &mut Host, s: &str| {
        for c in s.chars() {
            h.handle(Event::Char(c));
        }
    };
    // No lock: as typed.
    chars(&mut h, "echo aA7 > f1");
    h.handle(key(Key::Enter));
    // Small letters locked: the characters, then Sin types "g" (the lock is still on).
    press(&mut h, &[Key::Alpha, Key::Alpha]);
    chars(&mut h, "echo aA7 > f");
    press(&mut h, &[Key::Sin, Key::Enter]);
    press(&mut h, &[Key::Alpha]); // lock off
                                  // Capitals locked: Sin types "G".
    press(&mut h, &[Key::Shift, Key::Alpha, Key::Alpha]);
    chars(&mut h, "echo aA7 > f");
    press(&mut h, &[Key::Sin, Key::Enter]);
    let fs = h.fs();
    let fs = fs.borrow();
    for f in ["f1", "fg", "fG"] {
        assert_eq!(fs.read(&format!("/home/user/{f}")).unwrap().trim_end(), "aA7", "{f}");
    }
}

fn down(h: &mut Host, k: Key) {
    h.handle(Event::Key { key: k, pressed: true });
}

fn up(h: &mut Host, k: Key) {
    h.handle(Event::Key { key: k, pressed: false });
}

/// Keys pressed while Alpha (or Shift, or both) is held down all get it (prisme_ui::held), and
/// releasing it leaves the Shell's line as before: the next keys type what they print.
#[test]
fn held_modifiers_type_every_key_in_the_shell() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D5)); // Shell
    down(&mut h, Key::Alpha);
    press(&mut h, &[Key::AbC, Key::Template, Key::Cos, Key::Comma]); // e c h o
    up(&mut h, Key::Alpha);
    press(&mut h, &[Key::Space]);
    down(&mut h, Key::Shift);
    down(&mut h, Key::Alpha);
    press(&mut h, &[Key::Comma, Key::Log]); // O K
    up(&mut h, Key::Alpha);
    up(&mut h, Key::Shift);
    press(&mut h, &[Key::Space, Key::Shift, Key::D5, Key::Space]); // " > "
    down(&mut h, Key::Alpha);
    press(&mut h, &[Key::Pow, Key::D1]); // f y
    up(&mut h, Key::Alpha);
    press(&mut h, &[Key::D7, Key::Enter]); // 7: the hold left nothing pending
                                           // In a small-letters lock, Alpha held types the digits; the lock is back after it.
    press(&mut h, &keys_for("echo hi > "));
    press(&mut h, &[Key::Alpha, Key::Alpha, Key::Pow]); // f
    down(&mut h, Key::Alpha);
    press(&mut h, &[Key::D2, Key::D3]);
    up(&mut h, Key::Alpha);
    press(&mut h, &[Key::D2, Key::Enter]); // z: still locked
    let fs = h.fs();
    let fs = fs.borrow();
    assert_eq!(fs.read("/home/user/fy7").unwrap().trim_end(), "OK");
    assert_eq!(fs.read("/home/user/f23z").unwrap().trim_end(), "hi");
}

/// A key let go while Alpha is down does not make Alpha a hold: Alpha pressed and released with
/// no key pressed between is a tap, whatever was released meanwhile.
#[test]
fn a_release_during_a_tap_keeps_the_tap() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D5)); // Shell
    press(&mut h, &keys_for("echo "));
    down(&mut h, Key::D7); // 7
    down(&mut h, Key::Alpha);
    up(&mut h, Key::D7);
    up(&mut h, Key::Alpha); // a tap: one small letter
    press(&mut h, &[Key::D8, Key::D8]); // r 8
    press(&mut h, &keys_for(" > f"));
    h.handle(key(Key::Enter));
    let fs = h.fs();
    assert_eq!(fs.borrow().read("/home/user/f").unwrap().trim_end(), "7r8");
}

/// In Calc: Shift and Alpha held give capitals, Shift held alone every key's Shift function.
#[test]
fn held_modifiers_type_every_key_in_calc() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::Algebraic;
    h.handle(key(Key::Home));
    down(&mut h, Key::Shift);
    down(&mut h, Key::Alpha);
    press(&mut h, &[Key::D7]); // Q
    up(&mut h, Key::Shift);
    up(&mut h, Key::Alpha);
    press(&mut h, &keys_for(":="));
    down(&mut h, Key::Shift);
    press(&mut h, &[Key::Log, Key::D3]); // 10^ pi
    up(&mut h, Key::Shift);
    press(&mut h, &[Key::Plus, Key::D1, Key::Enter]); // +1: nothing pending after the hold
    let q = h.sys.vars[16].expect("Q is set");
    assert!((q - (10f64.powf(core::f64::consts::PI) + 1.0)).abs() < 1e-6, "Q = {q}");
    // A tap is still one key: Shift, 3, ×, 3 is pi*3.
    press(&mut h, &keys_for("R:="));
    press(&mut h, &[Key::Shift, Key::D3, Key::Multiply, Key::D3, Key::Enter]);
    let r = h.sys.vars[17].expect("R is set");
    assert!((r - core::f64::consts::PI * 3.0).abs() < 1e-9, "R = {r}");
    // Shift held: its global combinations work for every key too (Shift+Home: Settings).
    down(&mut h, Key::Shift);
    press(&mut h, &[Key::D3, Key::Home]);
    up(&mut h, Key::Shift);
    assert_eq!(h.app_name(), Some("Settings"));
}

/// The built-in shell scrolled back by a drag: the top bar says how far.
#[test]
fn golden_shell_scrolled_back() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D5));
    type_line(&mut h, "help");
    type_line(&mut h, "ls -l");
    type_line(&mut h, "date");
    type_line(&mut h, "help");
    h.handle(Event::Touch { x: 150, y: 40, phase: TouchPhase::Down });
    for y in (50..=112).step_by(6) {
        h.handle(Event::Touch { x: 150, y, phase: TouchPhase::Move });
    }
    h.handle(Event::Touch { x: 150, y: 112, phase: TouchPhase::Up });
    golden(&h, "shell-scrolled.png");
}

#[test]
fn golden_calc_rpn_plus_timeline() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::RpnPlus;
    h.handle(key(Key::D2));
    press(&mut h, &[Key::D5, Key::D5, Key::Minus]);
    press(&mut h, &[Key::D3, Key::Enter, Key::D4, Key::Plus, Key::D2, Key::Multiply]);
    h.handle(tap(4 * 53 + 10, 230)); // HIST
    h.handle(key(Key::Up));
    golden(&h, "calc-rpn-plus-timeline.png");
}

// ---- Graph ----

#[test]
fn golden_graph_plot() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D3));
    golden(&h, "graph-plot.png");
}

#[test]
fn golden_graph_trace() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D3));
    h.handle(key(Key::Enter)); // trace starts at x = 0 on F1
    for _ in 0..25 {
        h.handle(key(Key::Right));
    }
    golden(&h, "graph-trace.png");
}

#[test]
fn golden_graph_symb_and_num() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D3));
    // Symb: edit F3 to 1/x.
    h.handle(key(Key::Symb));
    press(&mut h, &[Key::Down, Key::Down, Key::Enter, Key::D1, Key::Divide, Key::Xttn, Key::Enter]);
    golden(&h, "graph-symb.png");
    h.handle(key(Key::Num));
    golden(&h, "graph-num.png");
}

fn graph_lines(h: &mut Host, lines: &[&str]) {
    h.handle(key(Key::D3));
    h.handle(key(Key::Symb));
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            h.handle(key(Key::Down));
        }
        // Enter edits; clear the old line, type the new one.
        press(h, &[Key::Enter, Key::Shift, Key::Up, Key::Backspace]); // select it all, delete
        for _ in 0..40 {
            press(h, &[Key::Shift]);
            h.handle(key(Key::Backspace));
        }
        type_line(h, l);
    }
}

#[test]
fn golden_graph_kinds() {
    let mut h = host(LIGHT);
    graph_lines(&mut h, &["y<x/2", "r=4cos(3t)", "(7cos(t),3sin(t))", "x^2+y^2=36"]);
    golden(&h, "graph-kinds-symb.png");
    h.handle(key(Key::Plot));
    golden(&h, "graph-kinds-plot.png");
}

#[test]
fn golden_graph_fcn() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D3));
    h.handle(key(Key::Menu)); // the soft keys, as on HP OS
    golden(&h, "graph-plot-menu.png");
    h.handle(tap(3 * 53 + 10, 230)); // Fcn
    golden(&h, "graph-fcn-menu.png");
    h.handle(key(Key::D2)); // intersection of sin(x) and x^2/5-1 nearest to x = 0
    golden(&h, "graph-intersection.png");
}

#[test]
fn golden_graph_zoom() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D3));
    h.handle(key(Key::Menu));
    h.handle(tap(53 + 10, 230)); // zoom auto -> x&y
    h.handle(tap(53 + 10, 230)); // -> x
    h.handle(tap(10, 230)); // Zoom
    golden(&h, "graph-zoom-menu.png");
    h.handle(key(Key::D5)); // Y in
    golden(&h, "graph-zoom-y-in.png");
}

// ---- CAS (with a stand-in engine answering like Giac; the real one needs the giac feature) ----

struct GiacLike;

impl prisme_cas::Cas for GiacLike {
    fn eval(&mut self, input: &str, _: prisme_cas::Settings) -> Result<String, String> {
        Ok(match input {
            "factor(x^2-1)" => "(x-1)*(x+1)",
            "diff(sin(x)^2)" => "2*cos(x)*sin(x)",
            "int(1/(1+x^2))" => "atan(x)",
            "simplify(sqrt(8)/2)" => "sqrt(2)",
            "solve(x^2=2)" => "[-sqrt(2),sqrt(2)]",
            _ => return Err("not in the stand-in".into()),
        }
        .into())
    }
    fn name(&self) -> String {
        "stand-in".into()
    }
}

#[test]
fn golden_cas() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::Algebraic;
    h.open_app(Box::new(prisme_cas_app::CasApp::new(Box::new(GiacLike))));
    for line in ["factor(x^2-1)", "diff(sin(x)^2)", "int(1/(1+x^2))", "simplify(sqrt(8)/2)", "solve(x^2=2)"] {
        type_line(&mut h, line);
    }
    golden(&h, "cas.png");
}

// ---- Settings, About, Files; one filesystem for the session ----

#[test]
fn a_file_made_in_the_shell_shows_in_files_and_survives_leaving() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D5)); // Shell
    type_line(&mut h, "echo hello > memo");
    h.handle(key(Key::Apps)); // leave the Shell
    h.handle(key(Key::D5)); // open it again
    type_line(&mut h, "cat memo");
    h.handle(key(Key::Apps));
    h.handle(key(Key::D7)); // Files
    golden(&h, "files.png");
}

#[test]
fn golden_settings_and_about() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D8));
    golden(&h, "settings.png");
    h.handle(key(Key::Apps));
    h.handle(key(Key::D9));
    golden(&h, "about.png");
}

/// Settings with a pinned build, so images don't change with every commit.
fn pinned_settings(h: &mut Host) {
    let b = prisme_ui::build::Build::Development { commit: "0123456789ab", modified: false };
    h.open_app(Box::new(prisme_sysapps::Settings::new("none", b)));
}

#[test]
fn golden_settings_tabs() {
    let mut h = host(LIGHT);
    pinned_settings(&mut h);
    h.handle(key(Key::D2));
    golden(&h, "settings-display.png");
    h.handle(key(Key::D3));
    golden(&h, "settings-system.png");
    h.handle(key(Key::D4));
    golden(&h, "settings-exam.png");
}

#[test]
fn exam_mode_blocks_apps_and_shows_the_badge() {
    let mut h = host(LIGHT);
    h.sys.exam = true;
    golden(&h, "home-exam.png");
    h.handle(key(Key::D1)); // CAS
    assert_eq!(h.app_name(), Some("CAS"));
    let mut fb = Framebuffer::new();
    h.draw(&mut fb); // the blocked screen, not the CAS
    h.handle(key(Key::Apps));
    h.handle(key(Key::D2)); // Calc stays allowed
    assert_eq!(h.app_name(), Some("Calc"));
    let sys = System::default();
    assert!(prisme_launcher::exam_blocked(AppId::Shell, &sys) && !prisme_launcher::exam_blocked(AppId::Graph, &sys));
}

#[test]
fn brightness_drives_the_backlight() {
    let mut p = Headless::new();
    p.tap_key(Key::D8).tap_key(Key::D2).tap_key(Key::Down).tap_key(Key::Minus).tap_key(Key::Minus);
    run(&mut p, LIGHT);
    assert_eq!(p.backlight, Some(204), "80 % of 255");
}

#[test]
fn golden_editor() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D6)); // Editor
    h.handle(tap(10, 230)); // open
    h.handle(key(Key::Enter)); // notes.txt
                               // The end of the line: Shift+→ selects, Shift+→ goes to the end, Esc keeps the cursor there.
    press(&mut h, &[Key::Down, Key::Shift, Key::Right, Key::Shift, Key::Right, Key::Esc, Key::Enter]);
    type_line(&mut h, "f(x) = x^2 - 2");
    press(&mut h, &keys_for("roots near 1.41"));
    golden(&h, "editor.png");
}

#[test]
fn golden_graph_many() {
    let mut h = host(LIGHT);
    graph_lines(&mut h, &["sin(x)", "cos(x)", "x/4", "-x/4", "x^2/8-3", "3", "-3", "sin(2x)/2"]);
    golden(&h, "graph-many-symb.png");
    h.handle(key(Key::Plot));
    golden(&h, "graph-many-plot.png");
}

// ---- Toolbox ----

#[test]
fn toolbox_inserts_into_calc_and_it_evaluates() {
    let mut h = host(LIGHT);
    h.sys.angle = Angle::Deg;
    h.handle(key(Key::D2)); // Calc, textbook
    h.handle(key(Key::Toolbox));
    assert!(h.toolbox_open());
    h.handle(key(Key::D2)); // Trigonometry: a cascading sub-menu
    golden(&h, "toolbox.png");
    h.handle(key(Key::D1)); // sin()
    assert!(!h.toolbox_open());
    press(&mut h, &[Key::D3, Key::D0, Key::Enter]);
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    // The answer, 0.5, is checked through Calc's own tests; here: the menu closed and typing went on.
}

#[test]
fn toolbox_has_cas_commands_only_in_the_cas_app() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D1)); // CAS
    h.handle(key(Key::Toolbox));
    h.handle(key(Key::Toolbox)); // the Toolbox key again: CAS tab
    press(&mut h, &[Key::D1, Key::D2]); // Algebra > factor()
    assert!(!h.toolbox_open());
}

#[test]
fn alpha_toolbox_still_types_b_and_no_toolbox_without_a_text_entry() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D5)); // Shell
    press(&mut h, &[Key::Alpha, Key::Toolbox]);
    assert!(!h.toolbox_open(), "Alpha + Toolbox types B");
    h.handle(key(Key::Apps));
    h.handle(key(Key::D3)); // Graph, Plot view: nothing to type into
    h.handle(key(Key::Toolbox));
    assert!(!h.toolbox_open());
    // In Symb, while editing a line, it works.
    press(&mut h, &[Key::Symb, Key::Enter, Key::Toolbox]);
    assert!(h.toolbox_open());
}

/// With the real engine (`--features giac`): the CAS app answers through Giac. The screen is
/// written to target/real-cas.png (not a golden image: CI builds without Giac).
#[cfg(feature = "giac")]
#[test]
fn real_giac_in_the_cas_app() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::Algebraic;
    h.handle(key(Key::D1)); // CAS
    for line in ["a:=5", "f(x):=x^2+a", "f(3)", "inv([[1,2],[3,4]])", "solve(x^2=2,x)"] {
        type_line(&mut h, line);
    }
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/real-cas.png");
    write_png(&fb, &out).unwrap();
    h.handle(key(Key::Vars));
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    write_png(&fb, &out.with_file_name("real-cas-vars.png")).unwrap();
}

/// A script, the CAS app's engine and the Home variables together.
#[cfg(feature = "giac")]
#[test]
fn real_giac_from_a_python_script() {
    use prisme_python::{Python, Services};
    let mut sys = System::default();
    let mut cas = prisme_cas::engine();
    let code = "from prisme import *\nprint(cas('factor(x^2-1)'))\nvars['A'] = float(cas('int(x,x,0,3)', approx=True))";
    let out = prisme_python::engine().run(code, &mut Services { cas: &mut *cas, sys: &mut sys });
    assert_eq!((out.text.as_str(), out.error), ("(x-1)*(x+1)\n", None));
    assert_eq!(sys.var("A"), Some(4.5));
    // The example in docs/PYTHON.md.
    let doc = include_str!("../../../../docs/PYTHON.md");
    let example =
        doc.split("```python\n").skip(1).map(|b| b.split("```").next().unwrap()).find(|b| b.contains("cas(")).unwrap();
    let out = prisme_python::engine().run(example, &mut Services { cas: &mut *cas, sys: &mut sys });
    assert_eq!(out.error, None);
    assert!((sys.var("R").unwrap() - 1.324717957).abs() < 1e-8, "{}", out.text);
}

// ---- Python (a scripted stand-in: the real interpreter's version would change the images) ----

struct PyLike;

impl prisme_python::Python for PyLike {
    fn name(&mut self) -> String {
        "MicroPython 1.24.1".into()
    }
    fn run(&mut self, code: &str, _: &mut dyn prisme_python::Host) -> prisme_python::Output {
        let (text, error) = match code {
            "2**100" => ("1267650600228229401496703205376\n", None),
            "sqrt(2)" => ("1.414213562373095\n", None),
            "for i in range(4):\n    print(i,i**2)" => ("0 0\n1 1\n2 4\n3 9\n", None),
            "1/0" => ("", Some("ZeroDivisionError: divide by zero")),
            c if c.contains("boom") => ("x = 1\n", Some("NameError: name 'boom' is not defined (line 3)")),
            c if c.starts_with("# Run me") => ("1 1 1.0\n2 4 1.4142\n3 9 1.7321\n4 16 2.0\n5 25 2.2361\n", None),
            _ => ("", None),
        };
        prisme_python::Output { text: text.into(), error: error.map(String::from) }
    }
    fn names(&mut self) -> prisme_python::Names {
        let list = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        prisme_python::Names {
            available: list("prisme math cmath random time json re os sys"),
            imported: vec![
                ("prisme".into(), list("angle() calc() cas() vars")),
                ("random".into(), list("choice() getrandbits() randint() random() randrange() seed() uniform()")),
            ],
            defined: list("area() r"),
        }
    }
    fn restart(&mut self) {}
}

fn python_host() -> Host {
    let mut h = host(LIGHT);
    h.open_app(Box::new(prisme_python_app::PythonApp::new(Box::new(PyLike), prisme_fs::shared())));
    h
}

#[test]
fn golden_python_shell() {
    let mut h = python_host();
    // ^ types ** in Python
    press(&mut h, &[Key::D2, Key::Pow, Key::D1, Key::D0, Key::D0, Key::Enter]);
    press(&mut h, &[Key::Shift, Key::Square, Key::D2, Key::Enter]); // sqrt(2)
    h.handle(tap(2 * 53 + 10, 230)); // for i in range(|):
    press(&mut h, &[Key::D4, Key::Enter]);
    press(&mut h, &keys_for("print(i,i"));
    press(&mut h, &[Key::Pow, Key::D2, Key::Enter]);
    h.handle(key(Key::Enter)); // the empty line runs the block
    press(&mut h, &[Key::D1, Key::Divide, Key::D0, Key::Enter]);
    golden(&h, "python.png");
}

#[test]
fn golden_python_run_and_toolbox() {
    let mut h = python_host();
    h.handle(tap(10, 230)); // run
    golden(&h, "python-run.png");
    h.handle(key(Key::Enter)); // hello.py
    h.handle(key(Key::Toolbox));
    assert!(h.toolbox_open());
    h.handle(key(Key::D1)); // Syntax
    golden(&h, "python-toolbox.png");
}

// ---- programs called from Calc and the CAS ----

const GEO: &str =
    "from math import pi\n\n@export\ndef area(r):\n    return pi*r**2\n\n@export\ndef hyp(a, b):\n    return (a*a + b*b) ** 0.5\n";

fn with_geo() -> Host {
    let h = host(LIGHT);
    h.fs().borrow_mut().write("/home/user/programs/geo.py", GEO, false).unwrap();
    h
}

/// The real interpreter runs the program (host only: no ARM Python under qemu-arm). Only the
/// numbers show, so the image does not depend on which Python it is.
#[cfg(not(target_arch = "arm"))]
#[test]
fn golden_calc_calls_a_program() {
    let mut h = with_geo();
    h.handle(key(Key::D2)); // Calc, textbook
    type_line(&mut h, "area(2)");
    type_line(&mut h, "hyp(3,4)+1");
    press(&mut h, &keys_for("2area(1"));
    golden(&h, "calc-program.png");
}

/// Autocompletion offers a program's exported function, its file in the help line; completed,
/// its argument hint shows inside the brackets.
#[test]
fn completion_offers_program_functions_in_calc() {
    let mut h = with_geo();
    h.handle(key(Key::D2)); // Calc, textbook
    press(&mut h, &keys_for("1+ar"));
    golden(&h, "complete-calc-program.png");
    h.handle(key(Key::Right)); // area(|)
    press(&mut h, &keys_for("2"));
    golden(&h, "complete-calc-program-hint.png");
}

#[test]
fn the_toolbox_lists_program_functions_in_calc() {
    let mut h = with_geo();
    h.handle(key(Key::D2)); // Calc
                            // Math, Const, Catlg, then Program.
    press(&mut h, &[Key::Toolbox, Key::Toolbox, Key::Toolbox, Key::Toolbox]);
    assert!(h.toolbox_open());
    golden(&h, "calc-program-toolbox.png");
    h.handle(key(Key::Enter)); // area()
    assert!(!h.toolbox_open());
}

// ---- apps keep their data; ps and kill ----

fn screen(h: &Host) -> Vec<[u8; 3]> {
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    fb.to_rgb888()
}

#[test]
fn leaving_an_app_keeps_its_data() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D2)); // Calc
    type_line(&mut h, "6*7");
    let before = screen(&h);
    h.handle(key(Key::Apps));
    assert_eq!(h.app_name(), None);
    assert_eq!(h.kept(), 1);
    h.handle(key(Key::D3)); // Graph, then back to Calc
    h.handle(key(Key::Esc));
    h.handle(key(Key::Apps));
    h.handle(key(Key::D2));
    assert_eq!(screen(&h), before, "Calc came back with its history");
    assert_eq!(h.kept(), 1, "Graph is kept too, Calc is on screen");
}

#[test]
fn ps_lists_apps_and_kill_ends_one() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D2)); // Calc: pid 2
    type_line(&mut h, "1+1");
    h.handle(key(Key::Apps));
    h.handle(key(Key::D5)); // Shell: pid 3
    type_line(&mut h, "ps");
    golden(&h, "shell-ps.png");
    type_line(&mut h, "kill 2");
    assert_eq!(h.kept(), 0, "Calc's data is gone");
    type_line(&mut h, "kill 1");
    type_line(&mut h, "kill 3"); // the shell itself: back home
    assert_eq!(h.app_name(), None);
}

#[test]
fn exam_mode_drops_kept_apps_it_blocks() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D5)); // Shell
    h.handle(key(Key::Apps));
    h.handle(key(Key::D2)); // Calc
    h.handle(key(Key::Apps));
    assert_eq!(h.kept(), 2);
    h.sys.exam = true;
    h.handle(key(Key::Right));
    assert_eq!(h.kept(), 1, "Shell is blocked in exams: its state is dropped; Calc stays");
}

// ---- restart Pr1sme ----

/// Settings > System, the selection on "Restart Pr1sme" (under "Reset settings").
fn prisme_row(h: &mut Host) {
    pinned_settings(h);
    h.handle(key(Key::D3));
    h.handle(key(Key::Down));
}

#[test]
fn golden_restart_prisme_asks_first() {
    for (theme, name) in [(LIGHT, "light"), (DARK, "dark")] {
        let mut h = host(theme);
        prisme_row(&mut h);
        golden(&h, &format!("settings-prisme-{name}.png"));
        assert_eq!(h.handle(key(Key::Enter)), HostAction::Redraw, "Enter only asks");
        assert!(!h.restart_requested());
        golden(&h, &format!("settings-prisme-ask-{name}.png"));
        assert_eq!(h.handle(key(Key::Esc)), HostAction::Redraw, "Esc cancels");
        assert!(!h.restart_requested());
        assert_eq!(h.app_name(), Some("Settings"), "still in Settings");
        h.handle(key(Key::Enter));
        h.take_log();
        assert_eq!(h.handle(key(Key::Enter)), HostAction::RestartPr1sme, "Enter confirms");
        assert_eq!(h.restart(), Some(Ended::RestartPr1sme), "not a restart of the calculator");
        assert!(h.take_log().iter().any(|l| l == "restart of Pr1sme requested"), "logged");
    }
}

#[test]
fn restart_prisme_soft_keys_cancel_and_ok() {
    let mut h = host(LIGHT);
    prisme_row(&mut h);
    h.handle(key(Key::Enter));
    h.handle(tap(4 * 53 + 20, 235)); // "cancel"
    assert!(!h.restart_requested());
    h.handle(key(Key::Enter));
    assert_eq!(h.handle(tap(5 * 53 + 20, 235)), HostAction::RestartPr1sme, "OK");
}

#[test]
fn restart_prisme_is_not_offered_during_an_exam() {
    let mut h = host(LIGHT);
    h.sys.exam_cfg.data = prisme_ui::system::ExamData::Hide;
    h.sys.exam = true;
    h.tick(); // the exam starts: files hidden
    prisme_row(&mut h);
    for k in [Key::Enter, Key::Enter, Key::Down, Key::Enter, Key::Enter, Key::Down, Key::Enter, Key::Enter] {
        let a = h.handle(key(k));
        assert!(!matches!(a, HostAction::RestartPr1sme | HostAction::RestartToHpOs | HostAction::RestartToUsbLoading));
    }
    assert!(!h.restart_requested(), "the row is information, not a choice");
    assert!(h.sys.exam && !h.fs().borrow().exists("/home/user/notes.txt"), "the exam goes on, files stay hidden");
}

/// An app asking anyway (not Settings) is refused during an exam: a restart would end it and
/// the next start would bring hidden files back. The refusal is logged.
#[test]
fn the_host_refuses_a_restart_of_prisme_during_an_exam() {
    struct Restarter;
    impl prisme_ui::App for Restarter {
        fn name(&self) -> &str {
            "Restarter"
        }
        fn softkeys(&self, _: &System) -> [&str; 6] {
            [""; 6]
        }
        fn handle(&mut self, _: Event, _: &mut System) -> prisme_ui::AppAction {
            prisme_ui::AppAction::RestartPr1sme
        }
        fn softkey(&mut self, _: usize, _: &mut System) -> prisme_ui::AppAction {
            prisme_ui::AppAction::None
        }
        fn draw(&self, _: &mut Framebuffer, _: &System) {}
    }
    let mut h = host(LIGHT);
    h.sys.exam_cfg.data = prisme_ui::system::ExamData::Hide;
    h.sys.exam = true;
    h.tick();
    h.take_log();
    h.open_app(Box::new(Restarter));
    assert_eq!(h.handle(key(Key::D1)), HostAction::Redraw);
    assert!(!h.restart_requested());
    assert!(h.take_log().iter().any(|l| l == "restart of Pr1sme refused: exam mode is on"), "logged");
    assert!(h.sys.exam && !h.fs().borrow().exists("/home/user/notes.txt"), "the exam goes on, files stay hidden");
}

#[test]
fn run_loop_returns_restart_prisme_and_stops_reading_events() {
    let mut p = Headless::new();
    p.tap_key(Key::D8).tap_key(Key::D3).tap_key(Key::Down).tap_key(Key::Enter).tap_key(Key::Enter);
    p.tap_key(Key::D1); // never read: the loop has returned
    assert_eq!(run(&mut p, LIGHT), Ended::RestartPr1sme);
    let mut p = Headless::new();
    p.tap_key(Key::D8).tap_key(Key::D3).tap_key(Key::Down).tap_key(Key::Enter).tap_key(Key::Esc);
    assert_eq!(run(&mut p, LIGHT), Ended::Closed, "cancelled: the loop ends when the platform closes");
}

/// The files outlive the restart: the next run on the same filesystem sees what the first
/// wrote, as the device's next `pr1sme` does on `/var/lib/pr1sme`.
#[test]
fn files_survive_a_restart_of_prisme() {
    let fs = prisme_fs::shared();
    fs.borrow_mut().write("/home/user/kept.txt", "kept", false).unwrap();
    let mut p = Headless::new();
    p.tap_key(Key::D8).tap_key(Key::D3).tap_key(Key::Down).tap_key(Key::Enter).tap_key(Key::Enter);
    assert_eq!(prisme_launcher::run_with_fs(&mut p, LIGHT, fs.clone()), Ended::RestartPr1sme);
    let mut p = Headless::new();
    assert_eq!(prisme_launcher::run_with_fs(&mut p, LIGHT, fs.clone()), Ended::Closed);
    assert_eq!(fs.borrow().read("/home/user/kept.txt").unwrap(), "kept");
}

// ---- restart to HP OS ----

/// Settings > System, the selection on "Restart to HP OS" (under "Restart Pr1sme").
fn restart_row(h: &mut Host) {
    prisme_row(h);
    h.handle(key(Key::Down));
}

#[test]
fn golden_restart_to_hp_os_asks_first() {
    for (theme, name) in [(LIGHT, "light"), (DARK, "dark")] {
        let mut h = host(theme);
        restart_row(&mut h);
        golden(&h, &format!("settings-restart-{name}.png"));
        assert_eq!(h.handle(key(Key::Enter)), HostAction::Redraw, "Enter only asks");
        assert!(!h.restart_requested());
        golden(&h, &format!("settings-restart-ask-{name}.png"));
        assert_eq!(h.handle(key(Key::Esc)), HostAction::Redraw, "Esc cancels");
        assert!(!h.restart_requested());
        assert_eq!(h.app_name(), Some("Settings"), "still in Settings");
        h.handle(key(Key::Enter));
        assert_eq!(h.handle(key(Key::Enter)), HostAction::RestartToHpOs, "Enter confirms");
        assert!(h.restart_requested());
    }
}

#[test]
fn restart_soft_keys_cancel_and_ok() {
    let mut h = host(LIGHT);
    restart_row(&mut h);
    h.handle(key(Key::Enter));
    h.handle(tap(4 * 53 + 20, 235)); // "cancel"
    assert!(!h.restart_requested());
    h.handle(key(Key::Enter));
    assert_eq!(h.handle(tap(5 * 53 + 20, 235)), HostAction::RestartToHpOs, "OK");
}

#[test]
fn restart_is_not_offered_during_an_exam() {
    let mut h = host(LIGHT);
    h.sys.exam_cfg.data = prisme_ui::system::ExamData::Hide;
    h.sys.exam = true;
    h.tick(); // the exam starts: files hidden
    restart_row(&mut h);
    golden(&h, "settings-restart-exam.png");
    for k in [Key::Enter, Key::Enter, Key::Down, Key::Enter, Key::Enter] {
        assert_ne!(h.handle(key(k)), HostAction::RestartToHpOs);
    }
    assert!(!h.restart_requested(), "the row is information, not a choice");
    assert!(h.sys.exam && !h.fs().borrow().exists("/home/user/notes.txt"), "the exam goes on, files stay hidden");
}

/// An app asking anyway (not Settings) is refused during an exam, and the refusal is logged.
#[test]
fn the_host_refuses_a_restart_during_an_exam() {
    struct Restarter;
    impl prisme_ui::App for Restarter {
        fn name(&self) -> &str {
            "Restarter"
        }
        fn softkeys(&self, _: &System) -> [&str; 6] {
            [""; 6]
        }
        fn handle(&mut self, _: Event, _: &mut System) -> prisme_ui::AppAction {
            prisme_ui::AppAction::RestartToHpOs
        }
        fn softkey(&mut self, _: usize, _: &mut System) -> prisme_ui::AppAction {
            prisme_ui::AppAction::None
        }
        fn draw(&self, _: &mut Framebuffer, _: &System) {}
    }
    let mut h = host(LIGHT);
    h.sys.exam = true;
    h.tick();
    h.take_log();
    h.open_app(Box::new(Restarter));
    assert_eq!(h.handle(key(Key::D1)), HostAction::Redraw);
    assert!(!h.restart_requested());
    assert!(h.take_log().iter().any(|l| l.contains("refused")), "logged");
    h.sys.exam = false;
    h.tick();
    assert_eq!(h.handle(key(Key::D1)), HostAction::RestartToHpOs, "allowed once the exam is over");
}

/// After a NAND boot there is no HP OS: Settings says so on the row, and the host refuses an
/// app that asks anyway (logged); Restart Pr1sme still works.
#[test]
fn restart_to_hp_os_is_refused_after_a_nand_boot() {
    struct Restarter;
    impl prisme_ui::App for Restarter {
        fn name(&self) -> &str {
            "Restarter"
        }
        fn softkeys(&self, _: &System) -> [&str; 6] {
            [""; 6]
        }
        fn handle(&mut self, _: Event, _: &mut System) -> prisme_ui::AppAction {
            prisme_ui::AppAction::RestartToHpOs
        }
        fn softkey(&mut self, _: usize, _: &mut System) -> prisme_ui::AppAction {
            prisme_ui::AppAction::None
        }
        fn draw(&self, _: &mut Framebuffer, _: &System) {}
    }
    let mut h = host(LIGHT);
    h.sys.boot = BootSource::Nand;
    prisme_row(&mut h);
    golden(&h, "settings-restart-nand.png");
    h.handle(key(Key::Down)); // past the HP OS row: USB loading mode
    h.handle(key(Key::Enter));
    assert_eq!(h.handle(key(Key::Esc)), HostAction::Redraw);
    assert!(!h.restart_requested());
    let mut h = host(LIGHT);
    h.sys.boot = BootSource::Nand;
    h.take_log();
    h.open_app(Box::new(Restarter));
    assert_eq!(h.handle(key(Key::D1)), HostAction::Redraw);
    assert!(!h.restart_requested());
    assert!(h.take_log().iter().any(|l| l.contains("restart to HP OS refused") && l.contains("NAND")), "logged");
}

#[test]
fn run_loop_returns_restart_and_stops_reading_events() {
    let mut p = Headless::new();
    p.tap_key(Key::D8).tap_key(Key::D3).tap_key(Key::Down).tap_key(Key::Down);
    p.tap_key(Key::Enter).tap_key(Key::Enter);
    p.tap_key(Key::D1); // never read: the loop has returned
    assert_eq!(run(&mut p, LIGHT), Ended::RestartToHpOs);
    let mut p = Headless::new();
    p.tap_key(Key::D8).tap_key(Key::D3).tap_key(Key::Down).tap_key(Key::Down);
    p.tap_key(Key::Enter).tap_key(Key::Esc);
    assert_eq!(run(&mut p, LIGHT), Ended::Closed, "cancelled: the loop ends when the platform closes");
}

// ---- restart into USB loading mode ----

/// Settings > System, the selection on "USB loading mode" (under "Restart to HP OS").
fn usb_row(h: &mut Host) {
    restart_row(h);
    h.handle(key(Key::Down));
}

#[test]
fn golden_restart_into_usb_loading_mode_asks_first() {
    for (theme, name) in [(LIGHT, "light"), (DARK, "dark")] {
        let mut h = host(theme);
        usb_row(&mut h);
        golden(&h, &format!("settings-usb-{name}.png"));
        assert_eq!(h.handle(key(Key::Enter)), HostAction::Redraw, "Enter only asks");
        assert!(!h.restart_requested());
        golden(&h, &format!("settings-usb-ask-{name}.png"));
        assert_eq!(h.handle(key(Key::Esc)), HostAction::Redraw, "Esc cancels");
        assert!(!h.restart_requested());
        assert_eq!(h.app_name(), Some("Settings"), "still in Settings");
        h.handle(key(Key::Enter));
        assert_eq!(h.handle(key(Key::Enter)), HostAction::RestartToUsbLoading, "Enter confirms");
        assert_eq!(h.restart(), Some(Ended::RestartToUsbLoading), "not the restart to HP OS");
    }
}

#[test]
fn usb_loading_soft_keys_cancel_and_ok() {
    let mut h = host(LIGHT);
    usb_row(&mut h);
    h.handle(key(Key::Enter));
    h.handle(tap(4 * 53 + 20, 235)); // "cancel"
    assert!(!h.restart_requested());
    h.handle(key(Key::Enter));
    assert_eq!(h.handle(tap(5 * 53 + 20, 235)), HostAction::RestartToUsbLoading, "OK");
}

#[test]
fn usb_loading_is_not_offered_during_an_exam() {
    let mut h = host(LIGHT);
    h.sys.exam_cfg.data = prisme_ui::system::ExamData::Hide;
    h.sys.exam = true;
    h.tick(); // the exam starts: files hidden
    usb_row(&mut h);
    golden(&h, "settings-usb-exam.png");
    for k in [Key::Enter, Key::Enter, Key::Down, Key::Enter, Key::Enter, Key::Up, Key::Enter, Key::Enter] {
        let a = h.handle(key(k));
        assert!(!matches!(a, HostAction::RestartToUsbLoading | HostAction::RestartToHpOs));
    }
    assert!(!h.restart_requested(), "the row is information, not a choice");
    assert!(h.sys.exam && !h.fs().borrow().exists("/home/user/notes.txt"), "the exam goes on, files stay hidden");
}

/// An app asking anyway (not Settings) is refused during an exam, and the refusal is logged.
#[test]
fn the_host_refuses_usb_loading_during_an_exam() {
    struct Restarter;
    impl prisme_ui::App for Restarter {
        fn name(&self) -> &str {
            "Restarter"
        }
        fn softkeys(&self, _: &System) -> [&str; 6] {
            [""; 6]
        }
        fn handle(&mut self, _: Event, _: &mut System) -> prisme_ui::AppAction {
            prisme_ui::AppAction::RestartToUsbLoading
        }
        fn softkey(&mut self, _: usize, _: &mut System) -> prisme_ui::AppAction {
            prisme_ui::AppAction::None
        }
        fn draw(&self, _: &mut Framebuffer, _: &System) {}
    }
    let mut h = host(LIGHT);
    h.sys.exam = true;
    h.tick();
    h.take_log();
    h.open_app(Box::new(Restarter));
    assert_eq!(h.handle(key(Key::D1)), HostAction::Redraw);
    assert!(!h.restart_requested());
    assert!(h.take_log().iter().any(|l| l.contains("USB loading mode refused")), "logged");
    h.sys.exam = false;
    h.tick();
    assert_eq!(h.handle(key(Key::D1)), HostAction::RestartToUsbLoading, "allowed once the exam is over");
}

#[test]
fn run_loop_returns_usb_loading_and_stops_reading_events() {
    let mut p = Headless::new();
    p.tap_key(Key::D8).tap_key(Key::D3).tap_key(Key::Down).tap_key(Key::Down).tap_key(Key::Down);
    p.tap_key(Key::Enter).tap_key(Key::Enter);
    p.tap_key(Key::D1); // never read: the loop has returned
    assert_eq!(run(&mut p, LIGHT), Ended::RestartToUsbLoading);
    let mut p = Headless::new();
    p.tap_key(Key::D8).tap_key(Key::D3).tap_key(Key::Down).tap_key(Key::Down).tap_key(Key::Down);
    p.tap_key(Key::Enter).tap_key(Key::Esc);
    assert_eq!(run(&mut p, LIGHT), Ended::Closed, "cancelled: the loop ends when the platform closes");
}

// ---- exam settings ----

fn exam_tab(h: &mut Host) {
    pinned_settings(h);
    h.handle(key(Key::D4));
}

/// Move the Exam tab's selection to the row named `label` (rows: Exam mode, Your files,
/// Password, Time limit, then the apps).
fn select(h: &mut Host, rows_down: usize) {
    for _ in 0..rows_down {
        h.handle(key(Key::Down));
    }
}

#[test]
fn golden_exam_settings_and_password() {
    let mut h = host(LIGHT);
    exam_tab(&mut h);
    select(&mut h, 2); // Password to leave
    h.handle(key(Key::Enter));
    press(&mut h, &[Key::D1, Key::D2, Key::D3, Key::D4, Key::Enter]);
    assert_eq!(h.sys.exam_cfg.pin_len, 4);
    h.handle(key(Key::Down)); // Time limit: Enter opens the list (none, 30 min, 1 h, ...)
    h.handle(key(Key::Enter));
    golden(&h, "settings-exam-list.png");
    press(&mut h, &[Key::Down, Key::Down, Key::Enter]);
    assert_eq!(h.sys.exam_cfg.limit, 60);
    h.handle(key(Key::Down)); // CAS: blocked -> allowed
    h.handle(key(Key::Enter));
    golden(&h, "settings-exam-config.png");
    assert!(!h.sys.exam_cfg.blocks("CAS"));

    // Enter exam mode, then try to leave.
    for _ in 0..4 {
        h.handle(key(Key::Up));
    }
    press(&mut h, &[Key::Enter, Key::Enter]);
    assert!(h.sys.exam);
    golden(&h, "settings-exam-on.png");
    press(&mut h, &[Key::Enter, Key::D9, Key::D9, Key::D9, Key::D9, Key::Enter]);
    assert!(h.sys.exam, "wrong password: still in exam mode");
    press(&mut h, &[Key::Enter, Key::D1, Key::D2, Key::D3, Key::D4, Key::Enter]);
    assert!(!h.sys.exam, "right password: out");
}

#[test]
fn exam_settings_are_locked_during_the_exam() {
    let mut h = host(LIGHT);
    exam_tab(&mut h);
    h.sys.exam = true;
    let cfg = h.sys.exam_cfg;
    select(&mut h, 3);
    h.handle(key(Key::Enter));
    assert_eq!(h.sys.exam_cfg, cfg);
}

#[test]
fn hidden_files_come_back_and_exam_work_is_kept_apart() {
    let mut h = host(LIGHT);
    h.sys.exam_cfg.data = prisme_ui::system::ExamData::Hide;
    h.sys.exam = true;
    h.tick();
    let fs = h.fs();
    assert!(!fs.borrow().exists("/home/user/notes.txt"), "hidden during the exam");
    fs.borrow_mut().write("/home/user/answer.txt", "42", false).unwrap();
    h.sys.exam = false;
    h.tick();
    assert!(fs.borrow().exists("/home/user/notes.txt"), "back after the exam");
    assert_eq!(fs.borrow().read("/home/user/exam/answer.txt").unwrap(), "42");
}

#[test]
fn golden_exam_refused_when_files_cannot_be_hidden() {
    // A disk that refuses every change: hiding fails, so exam mode does not start, and says so.
    let mut disk = prisme_fs::Faulty::new(prisme_fs::MemFs::seeded());
    disk.budget = Some(0);
    let fs: prisme_fs::SharedFs = std::rc::Rc::new(std::cell::RefCell::new(disk));
    let mut h = Host::with_fs(System { clock: Some(CLOCK), battery: Some(BATTERY), ..System::default() }, fs);
    h.sys.exam_cfg.data = prisme_ui::system::ExamData::Hide;
    exam_tab(&mut h);
    press(&mut h, &[Key::Enter, Key::Enter]);
    assert!(!h.sys.exam, "not started");
    assert!(h.fs().borrow().exists("/home/user/notes.txt"), "nothing lost");
    golden(&h, "settings-exam-refused.png");
}

#[test]
fn erase_deletes_files_when_the_exam_starts() {
    let mut h = host(LIGHT);
    h.sys.exam_cfg.data = prisme_ui::system::ExamData::Erase;
    h.sys.exam = true;
    h.tick();
    let fs = h.fs();
    assert!(!fs.borrow().exists("/home/user/notes.txt"));
    assert!(fs.borrow().is_dir("/home/user/programs"), "an empty home is ready");
    h.sys.exam = false;
    h.tick();
    assert!(!fs.borrow().exists("/home/user/notes.txt"), "erased stays erased");
}

#[test]
fn exam_mode_ends_at_its_time_limit() {
    let mut h = host(LIGHT);
    h.sys.exam_cfg.limit = 30;
    h.sys.exam = true;
    h.tick();
    assert_eq!(h.sys.exam_left(), Some(30));
    h.sys.clock = Some(Clock { hour: 15, minute: 1, ..CLOCK });
    assert!(!h.tick());
    assert_eq!(h.sys.exam_left(), Some(1));
    h.sys.clock = Some(Clock { hour: 15, minute: 2, ..CLOCK });
    assert!(h.tick(), "time is up: redraw");
    assert!(!h.sys.exam);
}

#[test]
fn blocked_apps_follow_the_settings() {
    let mut h = host(LIGHT);
    h.sys.exam_cfg.toggle(1); // Calc
    h.sys.exam = true;
    h.handle(key(Key::D2)); // Calc
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    assert!(prisme_launcher::exam_blocked(AppId::Calc, &h.sys));
    assert!(!prisme_launcher::exam_blocked(AppId::Graph, &h.sys));
}

// ---- CAS drawing ----

/// Answers bounds and samples a few functions itself, as Giac would.
struct Plotter;

impl prisme_cas::Cas for Plotter {
    fn eval(&mut self, input: &str, _: prisme_cas::Settings) -> Result<String, String> {
        match input {
            "-pi" => Ok("-3.14159265359".into()),
            "pi" => Ok("3.14159265359".into()),
            s => s.parse::<f64>().map(|v| v.to_string()).map_err(|_| "not in the stand-in".into()),
        }
    }
    fn name(&self) -> String {
        "stand-in".into()
    }
    fn sample(&mut self, f: &str, _: &str, a: f64, b: f64, n: usize) -> Result<Vec<Option<f64>>, String> {
        let g: fn(f64) -> Option<f64> = match f {
            "sin(x)" => |x| Some(x.sin()),
            "x^3-3*x" => |x| Some(x * x * x - 3.0 * x),
            "1/x" => |x| (x != 0.0).then_some(1.0 / x),
            "sqrt(-1-x^2)" => |_| None,
            _ => return Err("not in the stand-in".into()),
        };
        Ok((0..=n).map(|k| g(a + (b - a) * k as f64 / n as f64)).collect())
    }
}

#[test]
fn golden_cas_plots() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::Algebraic;
    h.open_app(Box::new(prisme_cas_app::CasApp::new(Box::new(Plotter))));
    type_line(&mut h, "plot(sin(x),x=-pi..pi)");
    type_line(&mut h, "plot(1/x)");
    golden(&h, "cas-plot.png");
    type_line(&mut h, "plot(sqrt(-1-x^2))"); // nothing to draw: an error, not a blank box
    let app = h.app_name();
    assert_eq!(app, Some("CAS"));
}

#[test]
fn golden_graph_setup_forms() {
    let mut h = host(LIGHT);
    h.handle(key(Key::D3)); // Graph, Plot view
    press(&mut h, &[Key::Shift, Key::Plot]);
    assert_eq!(h.app_name(), Some("Graph"));
    // X max: type 5, Enter.
    press(&mut h, &[Key::Down, Key::D5, Key::Enter]);
    golden(&h, "graph-plot-setup.png");
    press(&mut h, &[Key::Shift, Key::Esc]); // Clear: defaults again
    press(&mut h, &[Key::Shift, Key::Symb]);
    h.handle(key(Key::Enter)); // the Angle Measure list
    golden(&h, "graph-symb-setup.png");
    press(&mut h, &[Key::Down, Key::Down, Key::Enter, Key::Esc]); // Degrees
    h.handle(key(Key::Symb));
    golden(&h, "graph-symb-help.png");
}

#[test]
fn cas_commands_one_tap_away() {
    let mut h = host(LIGHT);
    h.handle(key(Key::Cas));
    h.handle(tap(5 * 53 + 10, 232)); // the CAS soft key
    assert!(h.toolbox_open());
    h.handle(key(Key::D3)); // Calculus
    golden(&h, "cas-toolbox.png");
    h.handle(key(Key::D5)); // taylor()
    assert!(!h.toolbox_open());
    // The Toolbox key in the CAS opens on the CAS tab too: 5 Integer > 1 ifactor().
    h.handle(key(Key::Toolbox));
    press(&mut h, &[Key::D5, Key::D1]);
    assert!(!h.toolbox_open());
}

// ---- autocompletion ----

#[test]
fn completion_in_the_cas_and_calc() {
    let mut h = host(LIGHT);
    h.open_app(Box::new(prisme_cas_app::CasApp::new(Box::new(GiacLike))));
    press(&mut h, &keys_for("fa"));
    golden(&h, "complete-cas.png");
    h.handle(key(Key::Right)); // factor(|)
    press(&mut h, &keys_for("x^2-1"));
    h.handle(key(Key::Enter));
    golden(&h, "complete-cas-done.png"); // factor(x^2-1) answered: the name was completed

    // Calc offers its own functions only (no CAS commands), in textbook entry too.
    let mut h = host(LIGHT);
    h.handle(key(Key::Home));
    press(&mut h, &keys_for("si"));
    golden(&h, "complete-calc.png");
    press(&mut h, &[Key::Down, Key::Right]); // sinh(|)
    press(&mut h, &[Key::D0]);
    h.handle(key(Key::Enter));
    golden(&h, "complete-calc-done.png");
}

#[test]
fn app_keys_close_menus_and_go() {
    let mut h = host(LIGHT);
    h.handle(key(Key::Home));
    h.handle(key(Key::Toolbox));
    assert!(h.toolbox_open());
    h.handle(key(Key::Cas));
    assert!(!h.toolbox_open());
    assert_eq!(h.app_name(), Some("CAS"));
    h.handle(tap(30, 6)); // status panel
    assert!(h.panel_open());
    h.handle(key(Key::Apps));
    assert!(!h.panel_open());
    assert_eq!(h.app_name(), None);
}

#[test]
fn toolbox_in_rpn_works_on_the_stack() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::Rpn;
    h.handle(key(Key::Home));
    press(&mut h, &[Key::D0, Key::Enter]);
    h.handle(key(Key::Toolbox));
    press(&mut h, &[Key::D2, Key::D2]); // Trigonometry > Cosine: cos(0) = 1 on level 1
    assert!(!h.toolbox_open());
    h.handle(key(Key::Toolbox));
    h.handle(key(Key::Toolbox)); // Const tab
    h.handle(key(Key::D1)); // pi pushed
    golden(&h, "rpn-toolbox.png");
}

#[test]
fn golden_rpn_expressions() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::Rpn;
    h.handle(key(Key::Home));
    press(&mut h, &[Key::D3, Key::Enter, Key::D4, Key::Plus]); // 3+4
    press(&mut h, &[Key::D1, Key::Enter, Key::D3, Key::Divide, Key::Shift, Key::Square]); // sqrt(1/3)
    press(&mut h, &[Key::D2, Key::Enter, Key::D1, Key::D0, Key::Pow]); // 2^10
    press(&mut h, &[Key::Paren, Key::D1, Key::Plus, Key::D2, Key::Right]); // typing (1+2)
    golden(&h, "rpn-expressions.png");
}
/// Answers like Giac's for the display test.
struct Shapes;

impl prisme_cas::Cas for Shapes {
    fn eval(&mut self, input: &str, _: prisme_cas::Settings) -> Result<String, String> {
        Ok(match input {
            "inv([[1,2],[3,4]])" => "[[-2,1],[3/2,-1/2]]",
            "solve(x^2=2,x)" => "[x=-sqrt(2),x=sqrt(2)]",
            "evalf(pi)" => "3.14159265359",
            _ => return Err("not in the stand-in".into()),
        }
        .into())
    }
    fn name(&self) -> String {
        "stand-in".into()
    }
}

#[test]
fn golden_cas_display_types() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::Algebraic; // typed as one line here
    h.open_app(Box::new(prisme_cas_app::CasApp::new(Box::new(Shapes))));
    for l in ["inv([[1,2],[3,4]])", "solve(x^2=2,x)", "evalf(pi)"] {
        type_line(&mut h, l);
    }
    h.sys.num_format = prisme_math::NumFormat::Fixed(2);
    golden(&h, "cas-display.png"); // matrix, list of equations, 3.14 in Fixed 2
    h.sys.textbook = false;
    golden(&h, "cas-display-linear.png");
}

#[test]
fn golden_cas_textbook_entry() {
    let mut h = host(LIGHT);
    h.open_app(Box::new(prisme_cas_app::CasApp::new(Box::new(GiacLike))));
    // factor(x^2-1) typed in 2D: x, ^, 2, Right (out of the exponent), -1.
    h.handle(tap(53 + 10, 232)); // factor()
    press(&mut h, &[Key::Xttn, Key::Pow, Key::D2, Key::Right, Key::Minus, Key::D1]);
    golden(&h, "cas-2d-entry.png");
    h.handle(key(Key::Enter));
    golden(&h, "cas-2d-done.png");
}

#[test]
fn golden_home_variables() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::Algebraic;
    h.handle(key(Key::Home));
    type_line(&mut h, "A:=5");
    press(&mut h, &keys_for("2*A+1"));
    h.handle(key(Key::Enter));
    press(&mut h, &keys_for("7"));
    h.handle(tap(2 * 53 + 10, 232)); // Sto>
    press(&mut h, &keys_for("B"));
    h.handle(key(Key::Enter));
    h.handle(key(Key::Vars));
    golden(&h, "home-vars.png");
}

#[test]
fn argument_hint_inside_a_call() {
    let mut h = host(LIGHT);
    h.open_app(Box::new(prisme_cas_app::CasApp::new(Box::new(GiacLike))));
    press(&mut h, &keys_for("lim"));
    h.handle(key(Key::Right)); // limit(|)
    press(&mut h, &keys_for("sin"));
    h.handle(key(Key::Right)); // sin(|) inside limit: sin's hint
    press(&mut h, &[Key::Xttn, Key::Right, Key::Divide, Key::Xttn, Key::Right, Key::Comma]); // ... sin(x)/x,
    golden(&h, "cas-arg-hint.png"); // limit(expr, [x], a): the second argument
}

#[test]
fn browsing_the_history_copies_inputs_and_results() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::Algebraic;
    h.handle(key(Key::Home));
    type_line(&mut h, "2+3");
    type_line(&mut h, "6*7");
    h.handle(key(Key::Up)); // on 42, the last result
    h.handle(key(Key::Up)); // on 5
    golden(&h, "home-browse-result.png");
    h.handle(key(Key::Left)); // on 2+3
    golden(&h, "home-browse-input.png");
    h.handle(key(Key::Enter)); // copied to the line
    press(&mut h, &keys_for("*2"));
    h.handle(key(Key::Enter));
    // 2+3*2 = 8: the copied input went on the line, typing followed.
    golden(&h, "home-browse-done.png");
}

#[test]
fn browsing_the_cas_history() {
    let mut h = host(LIGHT);
    h.sys.entry = Entry::Algebraic;
    h.open_app(Box::new(prisme_cas_app::CasApp::new(Box::new(GiacLike))));
    type_line(&mut h, "factor(x^2-1)");
    type_line(&mut h, "solve(x^2=2)");
    press(&mut h, &[Key::Up, Key::Up]); // the factored answer
    golden(&h, "cas-browse.png");
}

#[test]
fn golden_shell_python() {
    let mut h = host(LIGHT);
    h.open_app(Box::new(prisme_shell::Shell::new().with_python(Box::new(PyLike), Box::new(prisme_cas::Unavailable))));
    type_line(&mut h, "python");
    type_line(&mut h, "2^100");
    type_line(&mut h, "sqrt(2)");
    type_line(&mut h, "1/0");
    golden(&h, "shell-python.png");
}

#[test]
fn an_exam_that_hides_files_hides_the_home_variables() {
    use prisme_ui::system::ExamData;
    for (data, during, after) in
        [(ExamData::Keep, Some(5.0), Some(5.0)), (ExamData::Hide, None, Some(5.0)), (ExamData::Erase, None, None)]
    {
        let mut h = host(LIGHT);
        h.sys.exam_cfg.data = data;
        h.sys.vars[0] = Some(5.0);
        h.sys.exam = true;
        h.handle(key(Key::Down));
        assert_eq!(h.sys.var("A"), during, "{data:?}");
        h.sys.exam = false;
        h.handle(key(Key::Down));
        assert_eq!(h.sys.var("A"), after, "{data:?}");
    }
}

#[test]
fn golden_python_modules_in_the_toolbox() {
    // In the Python app and at the Shell's >>> prompt alike.
    let mut shell = host(LIGHT);
    let sh = prisme_shell::Shell::new().with_python(Box::new(PyLike), Box::new(prisme_cas::Unavailable));
    shell.open_app(Box::new(sh));
    shell.handle(key(Key::Toolbox));
    golden(&shell, "shell-toolbox.png");
    shell.handle(key(Key::Esc));
    type_line(&mut shell, "python");
    for (mut h, name) in [(python_host(), "python"), (shell, "shell-python")] {
        h.handle(key(Key::Toolbox));
        h.handle(tap(53 * 3 + 10, 230)); // Import
        press(&mut h, &[Key::Down, Key::Down, Key::Down]);
        golden(&h, &format!("{name}-import.png"));
        h.handle(key(Key::Enter)); // import random
        h.handle(key(Key::Enter));
        h.handle(key(Key::Toolbox));
        h.handle(tap(53 * 4 + 10, 230)); // Module
        press(&mut h, &[Key::D2, Key::Down, Key::Down]); // random > randint
        golden(&h, &format!("{name}-module.png"));
        h.handle(key(Key::Enter));
        assert!(!h.toolbox_open());
        press(&mut h, &[Key::D1]); // inside the brackets
        golden(&h, &format!("{name}-module-inserted.png"));
    }
}

// ---- Python scripts in the background: real interpreter (none under qemu-arm) ----

/// The Python app with the real interpreter, and `files` in its programs folder.
#[cfg(not(target_arch = "arm"))]
fn live_python(files: &[(&str, &str)]) -> Host {
    let mut h = host(LIGHT);
    let fs = prisme_fs::shared();
    for (name, code) in files {
        fs.borrow_mut().write(&format!("/home/user/programs/{name}"), code, false).unwrap();
    }
    h.open_app(Box::new(prisme_python_app::PythonApp::new(prisme_python::engine(), fs)));
    // Clear the console: its first line names the host's Python, which differs between machines.
    press(&mut h, &[Key::Shift, Key::Esc]);
    h
}

/// Tick for a while, as the run loop does, until `done`.
#[cfg(not(target_arch = "arm"))]
fn tick_until(h: &mut Host, done: impl Fn(&Host) -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !done(h) {
        assert!(std::time::Instant::now() < end, "timed out");
        h.tick();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    h.tick();
}

/// Let the script work until it has been quiet for a moment (nothing to redraw).
#[cfg(not(target_arch = "arm"))]
fn settle(h: &mut Host) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut quiet = 0;
    while quiet < 40 && std::time::Instant::now() < end {
        quiet = if h.tick() { 0 } else { quiet + 1 };
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
}

/// The run soft key, then the `n`th file (alphabetical; hello.py is there from the start).
#[cfg(not(target_arch = "arm"))]
fn run_file(h: &mut Host, n: usize) {
    h.handle(tap(10, 230));
    for _ in 0..n {
        h.handle(key(Key::Down));
    }
    h.handle(key(Key::Enter));
}

const DRAW: &str = "from prisme import *

def frame(x):
    clear((250, 248, 240))
    rect(10, 10, 300, 200, 'black')
    line(10, 110, 310, 110, 'gray')
    circle(x, 60, 20, 'red', fill=True)
    circle(x, 60, 20, 'black')
    text('x = %d  (arrows; Enter ends)' % x, 16, 180, 'blue')

x = 100
while True:
    frame(x)
    k = wait_key()
    if k == 'enter':
        break
    x += 20 if k == 'right' else -20
";

#[cfg(not(target_arch = "arm"))]
#[test]
fn golden_a_script_draws_and_reads_keys() {
    let mut h = live_python(&[("draw.py", DRAW)]);
    run_file(&mut h, 0);
    tick_until(&mut h, |h| h.busy());
    h.handle(key(Key::Right));
    h.handle(key(Key::Right));
    settle(&mut h);
    golden(&h, "python-draw.png");
    h.handle(key(Key::Enter));
    tick_until(&mut h, |h| !h.busy());
    golden(&h, "python-draw.png"); // the drawing stays until a key
    h.handle(key(Key::Esc));
    assert_eq!(h.app_name(), Some("Python"), "that key only went back to the console");
}

#[cfg(not(target_arch = "arm"))]
#[test]
fn on_stops_a_script_and_input_asks_on_the_entry_line() {
    let mut h = live_python(&[
        ("ask.py", "n = int(input('n? '))\nprint('twice', n * 2)\n"),
        ("loop.py", "while True:\n    pass\n"),
    ]);
    run_file(&mut h, 2); // loop.py
    tick_until(&mut h, |h| h.busy());
    settle(&mut h);
    assert!(h.busy());
    golden(&h, "python-running.png");
    h.handle(key(Key::On));
    assert!(!h.busy(), "On stopped it rather than turning the calculator off");
    run_file(&mut h, 0); // ask.py
    settle(&mut h);
    assert!(h.busy(), "waits for the line");
    press(&mut h, &[Key::D2, Key::D1]);
    golden(&h, "python-input.png");
    h.handle(key(Key::Enter));
    tick_until(&mut h, |h| !h.busy());
    golden(&h, "python-input-done.png");
    // Exam mode ends a script running when it starts.
    run_file(&mut h, 2);
    tick_until(&mut h, |h| h.busy());
    h.sys.exam = true;
    tick_until(&mut h, |h| !h.busy());
}

const ASK_OVER_DRAWING: &str = "from prisme import *
clear((250, 248, 240))
rect(10, 10, 300, 200, 'black')
circle(220, 110, 50, 'blue', fill=True)
text('a drawing under the menu', 16, 190, 'gray')
i = menu('Shape', ['circle', 'square', 'triangle'])
r = form('Shape setup', [('Size', 40), ('Scale', 1.5), ('Filled', True), ('Colour', ['red', 'green', 'blue']), ('Name', 'disc')])
vars['A'] = i
vars['B'] = r['Size']
vars['C'] = r['Scale']
vars['D'] = 1 if r['Filled'] else 0
clear()
text('%s %s %s' % (r['Colour'], r['Name'], type(r['Size']).__name__), 10, 10)
message('Saved.\\nAny key goes on.')
";

#[cfg(not(target_arch = "arm"))]
#[test]
fn a_script_asks_with_a_menu_a_form_and_a_message_over_its_drawing() {
    let mut h = live_python(&[("a.py", ASK_OVER_DRAWING)]);
    run_file(&mut h, 0);
    tick_until(&mut h, |h| h.busy());
    settle(&mut h);
    assert!(h.busy(), "waits for the menu");
    golden(&h, "python-menu-drawing.png");
    h.handle(key(Key::Down));
    h.handle(key(Key::Enter)); // square
    settle(&mut h);
    // Size: typed; Scale stays; Filled: toggled; Colour: green; Name: edited in letters.
    press(&mut h, &[Key::D6, Key::D4, Key::Enter, Key::Down, Key::Down, Key::Enter, Key::Down, Key::Enter, Key::Down]);
    press(&mut h, &[Key::Enter, Key::Down]);
    h.handle(key(Key::Enter));
    press(&mut h, &[Key::Backspace, Key::Backspace, Key::Backspace, Key::Backspace, Key::Pow, Key::Tan, Key::Sin]);
    golden(&h, "python-form-drawing.png");
    h.handle(key(Key::Enter));
    h.handle(tap(300, 230)); // OK
    settle(&mut h);
    golden(&h, "python-message.png");
    h.handle(key(Key::D1));
    tick_until(&mut h, |h| !h.busy());
    let v: Vec<(String, f64)> = h.sys.vars_set().into_iter().filter(|(n, _)| "ABCD".contains(n.as_str())).collect();
    assert_eq!(v, [("A".into(), 1.0), ("B".into(), 64.0), ("C".into(), 1.5), ("D".into(), 0.0)]);
}

#[cfg(not(target_arch = "arm"))]
#[test]
fn a_script_asks_over_the_console_and_esc_answers_none() {
    // The form's values one by one: MicroPython prints a dict in its own order.
    let code = "from prisme import *\nprint('pick a mode')\nm = menu('Mode', ['deg', 'rad', 'grad'])\nprint('mode', m)\nf = form('Ask', [('Name', 'ada'), ('Age', 30), ('Exact', False)])\nprint(f['Name'], f['Age'], f['Exact'])\nprint(form('Again', [('N', 1)]))\n";
    let mut h = live_python(&[("a.py", code)]);
    run_file(&mut h, 0);
    tick_until(&mut h, |h| h.busy());
    settle(&mut h);
    assert!(h.busy(), "waits for the menu");
    golden(&h, "python-menu-console.png");
    h.handle(key(Key::D3)); // grad
    settle(&mut h);
    h.handle(key(Key::Down));
    golden(&h, "python-form-console.png");
    // Shift+Esc puts the defaults back (Age 9, then 30 again); Esc answers None.
    press(&mut h, &[Key::D9, Key::Enter, Key::Shift, Key::Esc]);
    h.handle(tap(300, 230)); // OK
    settle(&mut h);
    h.handle(key(Key::Esc));
    tick_until(&mut h, |h| !h.busy());
    golden(&h, "python-asked-console.png");
}

#[test]
fn golden_program_write_run_fix() {
    let mut h = host(LIGHT);
    let fs = h.fs();
    let runner = prisme_python_app::PythonApp::new(Box::new(PyLike), fs.clone());
    h.open_app(Box::new(prisme_program::Program::new(fs.clone(), runner)));
    golden(&h, "program-catalog.png");
    h.handle(tap(53 + 10, 230)); // new
    let name: Vec<Key> = "area".chars().map(|c| Key::for_alpha(c).unwrap()).collect();
    press(&mut h, &name);
    golden(&h, "program-name.png");
    h.handle(key(Key::Enter));
    golden(&h, "program-template.png");
    h.handle(key(Key::D2)); // Function
    golden(&h, "program-edit.png");
    // A mistake on line 3, run, fix.
    fs.borrow_mut().write("/home/user/programs/area.py", "def f(x):\n    return x**2\nboom(f(2))\n", false).unwrap();
    h.handle(key(Key::Esc));
    h.handle(key(Key::Enter)); // area.py is selected: edit it
    h.handle(tap(10, 230)); // run
    golden(&h, "program-error.png");
    h.handle(tap(10, 230)); // fix
    golden(&h, "program-fix.png");
}

const DEMO: &str = "\"\"\"Bouncing ball: arrows steer,
Enter ends.\"\"\"
from prisme import *
import random as rnd

@export
def speed(v, k=2):
    # faster at the edges
    return v * k + 0.5

x, y = WIDTH // 2, 40
while True:
    clear()
    circle(x, y, 8, \"red\", fill=True)
    text('x = %d' % x, 4, 4)
    if wait_key() == \"enter\":
        break
";

/// The Program app's editor on DEMO, the cursor on the last line's end.
fn program_on_demo(theme: Theme) -> Host {
    let mut h = host(theme);
    let fs = h.fs();
    fs.borrow_mut().write("/home/user/programs/ball.py", DEMO, false).unwrap();
    let runner = prisme_python_app::PythonApp::new(Box::new(PyLike), fs.clone());
    h.open_app(Box::new(prisme_program::Program::new(fs, runner)));
    h.handle(key(Key::Enter)); // ball.py
                               // Down a line and two pages, to the line's end (Shift+arrows while selecting), Esc.
    press(
        &mut h,
        &[Key::Shift, Key::Down, Key::Shift, Key::Down, Key::Shift, Key::Down, Key::Shift, Key::Right, Key::Esc],
    );
    h
}

#[test]
fn golden_program_code_colours() {
    golden(&program_on_demo(LIGHT), "program-code-light.png");
    golden(&program_on_demo(DARK), "program-code-dark.png");
}

#[test]
fn golden_program_completion_and_call_hint() {
    let mut h = program_on_demo(LIGHT);
    h.handle(key(Key::Enter));
    press(&mut h, &keys_for("re"));
    golden(&h, "program-complete.png");
    h.handle(key(Key::Right)); // rect()
    press(&mut h, &keys_for("x, "));
    golden(&h, "program-call-hint.png");
    h.handle(key(Key::Menu));
    golden(&h, "program-more.png");
}

/// check finds a syntax error with the real interpreter and goes to its line, without running.
#[cfg(not(target_arch = "arm"))]
#[test]
fn program_check_goes_to_the_syntax_error() {
    use prisme_ui::App;
    let fs = prisme_fs::shared();
    let bad = "print(\"start\")\nfor i in range(3)\n    print(i)\n";
    fs.borrow_mut().write("/home/user/programs/bad.py", bad, false).unwrap();
    let runner = prisme_python_app::PythonApp::new(prisme_python::engine(), fs.clone());
    let mut p = prisme_program::Program::new(fs, runner);
    let mut sys = System::default();
    p.handle(key(Key::Enter), &mut sys); // bad.py
    assert_eq!(p.softkeys(&sys)[1], "check");
    p.softkey(1, &mut sys);
    assert_eq!(p.editor().cursor(), (1, 0), "on line 2");
    let m = p.editor().message().unwrap();
    assert!(m.starts_with("SyntaxError: ") && m.ends_with("(line 2)"), "{m}");
    assert!(p.runner().console().iter().all(|l| !l.1.contains("start")), "nothing ran");
    // Fixed: no error.
    for k in [Key::Shift, Key::Right, Key::Shift, Key::Right, Key::Esc] {
        p.handle(key(k), &mut sys); // the end of the line
    }
    p.insert(":");
    p.softkey(1, &mut sys);
    assert_eq!(p.editor().message(), Some("No syntax errors."));
}

/// A program's function in the CAS, with the real Giac and the real interpreter.
#[cfg(all(feature = "giac", not(target_arch = "arm")))]
#[test]
fn real_giac_calls_a_program_function() {
    use prisme_ui::App;
    let fs = prisme_fs::shared();
    fs.borrow_mut()
        .write(
            "/home/user/programs/geo.py",
            "@export\ndef area(r):\n    return 3*r**2\n\n@export\ndef tri_n(n):\n    return n*(n+1)//2\n",
            false,
        )
        .unwrap();
    let programs = prisme_python::Programs::new(prisme_python::engine(), fs.clone());
    let mut cas = prisme_cas_app::CasApp::new(prisme_cas::engine()).with_programs(programs);
    let mut sys = System::default();
    let mut run = |cas: &mut prisme_cas_app::CasApp, line: &str| {
        cas.insert(line);
        cas.handle(key(Key::Enter), &mut sys);
        cas.last().cloned().unwrap()
    };
    assert_eq!(run(&mut cas, "area(2)+x"), Ok("12+x".into()), "exact: 12, not 12.0");
    assert_eq!(run(&mut cas, "factor(x^2-1)"), Ok("(x-1)*(x+1)".into()), "Giac's own commands untouched");
    assert_eq!(run(&mut cas, "tri_n(4)"), Ok("10".into()));
    // A function defined in the CAS keeps its CAS meaning, even with a program's name.
    // (Not with `area` or `tri`: Giac has commands by those names and does not let them be redefined.)
    assert!(run(&mut cas, "tri_n(r):=r+1").is_ok());
    assert_eq!(run(&mut cas, "tri_n(5)"), Ok("6".into()), "the CAS function (the program gives 15)");
    assert_eq!(run(&mut cas, "tri_n(x)"), Ok("x+1".into()), "the CAS function, symbolic");
}

// ---- Matrices and lists ----

fn with_data(h: &mut Host) {
    h.sys.matrices[1] = prisme_ui::data::Matrix::from_rows(&[&[1.0, 2.0], &[3.0, 4.0]]);
    h.sys.lists[2] = vec![1.0, 2.5, -3.0];
}

#[test]
fn an_exam_that_hides_files_hides_the_matrices_and_lists() {
    use prisme_ui::system::ExamData;
    // (what happens to the files, Calc blocked, M1 there during the exam, after it)
    for (data, calc_blocked, during, after) in [
        (ExamData::Keep, false, true, true),
        (ExamData::Keep, true, false, true),
        (ExamData::Hide, false, false, true),
        (ExamData::Erase, false, false, false),
    ] {
        let mut h = host(LIGHT);
        with_data(&mut h);
        h.sys.exam_cfg.data = data;
        if calc_blocked {
            h.sys.exam_cfg.blocked |= 1 << 1; // Calc
        }
        h.sys.exam = true;
        h.handle(key(Key::Down));
        assert_eq!(!h.sys.matrices[1].is_empty(), during, "{data:?} {calc_blocked}");
        assert_eq!(!h.sys.lists[2].is_empty(), during, "{data:?} {calc_blocked}");
        // The Matrices app and the Vars menus see nothing hidden.
        if !during {
            assert!(h.sys.data_set().is_empty());
            assert_eq!(prisme_ui::data::cas_text("M1+L2", &h.sys), "M1+L2");
        }
        h.sys.exam = false;
        h.handle(key(Key::Down));
        assert_eq!(!h.sys.matrices[1].is_empty(), after, "{data:?} {calc_blocked}");
        assert_eq!(h.sys.lists[2].len() == 3, after, "{data:?} {calc_blocked}");
    }
}

#[test]
fn golden_matrices_app() {
    let mut h = host(LIGHT);
    with_data(&mut h);
    h.open(AppId::Matrix);
    assert_eq!(h.app_name(), Some("Matrices"));
    press(&mut h, &[Key::Down]);
    golden(&h, "matrices-catalog.png");
    h.handle(key(Key::Enter));
    press(&mut h, &keys_for("5"));
    golden(&h, "matrices-typing.png");
    h.handle(key(Key::Enter));
    assert_eq!(h.sys.matrices[1].get(0, 0), Some(5.0));
    // The values are shared: leaving and coming back keeps them, and Calc reads them.
    h.handle(key(Key::Apps));
    h.handle(key(Key::Home));
    h.sys.entry = Entry::Algebraic;
    h.handle(key(Key::Vars));
    golden(&h, "matrices-calc-vars.png");
}

/// A CAS that answers with what it was given, to see what reaches Giac.
struct Echo;

impl prisme_cas::Cas for Echo {
    fn eval(&mut self, input: &str, _: prisme_cas::Settings) -> Result<String, String> {
        Ok(input.into())
    }
    fn name(&self) -> String {
        "echo".into()
    }
}

#[test]
fn the_cas_reads_matrices_and_lists_by_name() {
    let mut h = host(LIGHT);
    with_data(&mut h);
    h.sys.entry = Entry::Algebraic;
    let cas = prisme_cas_app::CasApp::new(Box::new(Echo));
    h.open_app(Box::new(cas));
    type_line(&mut h, "M1*L2+m1");
    h.handle(key(Key::Vars));
    golden(&h, "matrices-cas.png");
}

#[test]
fn calc_works_out_numbers_from_matrices_and_lists() {
    let mut h = host(LIGHT);
    with_data(&mut h);
    let mut calc = prisme_calc::Calc::new();
    h.sys.entry = Entry::Algebraic;
    for (line, want) in [
        ("det(M1)", Ok("-2".to_string())),
        ("L2(2)*2+size(L2)", Ok("8".to_string())),
        ("M1(2,1)+A", Err("Unknown name: A".to_string())),
    ] {
        use prisme_ui::App;
        for k in keys_for(line) {
            calc.handle(key(k), &mut h.sys);
        }
        calc.handle(key(Key::Enter), &mut h.sys);
        assert_eq!(calc.last_result().cloned(), Some(want), "{line}");
    }
    use prisme_ui::App;
    for k in keys_for("M1+1") {
        calc.handle(key(k), &mut h.sys);
    }
    calc.handle(key(Key::Enter), &mut h.sys);
    assert!(calc.last_result().unwrap().as_ref().unwrap_err().contains("is a matrix"));
}

// ---- Solve ----

/// Tap soft key `i` (0..6). Shared by the Solve and Stats tests.
fn softkey(h: &mut Host, i: u16) {
    h.handle(tap(i * 53 + 10, 232));
}

#[test]
fn golden_solve_stores_answers_for_calc() {
    let mut h = host(LIGHT);
    h.open(AppId::Solve);
    assert_eq!(h.app_name(), Some("Solve"));
    type_line(&mut h, "A^2+B^2=C^2");
    golden(&h, "solve-symb.png");
    h.handle(key(Key::Num));
    type_line(&mut h, "3"); // A
    h.handle(key(Key::Down));
    type_line(&mut h, "4"); // B
    h.handle(key(Key::Down));
    type_line(&mut h, "1"); // C: the guess
    softkey(&mut h, 2); // Solve
    assert_eq!(h.sys.var("C"), Some(5.0));
    golden(&h, "solve-num.png");
    // Calc sees the answer.
    h.handle(key(Key::Home));
    type_line(&mut h, "C*2");
    golden(&h, "solve-calc-sees-c.png");
}

#[test]
fn golden_solve_linear_system_dark() {
    let mut h = host(DARK);
    h.open(AppId::Solve);
    softkey(&mut h, 4); // linear
    softkey(&mut h, 1); // 2×2
    for c in ["2", "3", "8", "1", "-1", "-1"] {
        type_line(&mut h, c);
    }
    golden(&h, "solve-linear-dark.png");
}

// ---- Stats ----

fn stats_host(theme: Theme) -> Host {
    let mut h = host(theme);
    h.open(AppId::Stats);
    assert_eq!(h.app_name(), Some("Stats"));
    h
}

#[test]
fn golden_stats_one_var() {
    let mut h = stats_host(LIGHT);
    for v in ["2", "4", "4", "4", "5", "5", "7", "9", "3*2"] {
        type_line(&mut h, v);
    }
    press(&mut h, &[Key::Up, Key::Up]);
    golden(&h, "stats-num.png");
    press(&mut h, &keys_for("2+1/4"));
    golden(&h, "stats-entry.png");
    h.handle(key(Key::Esc));
    softkey(&mut h, 3); // stats
    golden(&h, "stats-results.png");
    h.handle(key(Key::Enter));
    // H2: the same column (D1) as a box plot, on.
    h.handle(key(Key::Symb));
    press(&mut h, &[Key::Down, Key::Enter, Key::Enter, Key::Up, Key::Enter]);
    press(&mut h, &[Key::Down, Key::Down, Key::Enter, Key::Down, Key::Enter, Key::Esc]);
    softkey(&mut h, 1); // on/off
    golden(&h, "stats-symb.png");
    h.handle(key(Key::Plot));
    press(&mut h, &[Key::Enter, Key::Right, Key::Right]);
    golden(&h, "stats-plot.png");
    press(&mut h, &[Key::Shift, Key::Plot]);
    golden(&h, "stats-plot-setup.png");
}

#[test]
fn golden_stats_two_var() {
    let mut h = stats_host(DARK);
    softkey(&mut h, 5); // 2Var
    for v in ["1", "2", "3", "4", "5", "6"] {
        type_line(&mut h, v);
    }
    h.handle(key(Key::Right));
    for v in ["1.2", "3.9", "9.1", "15.8", "26", "35.5"] {
        type_line(&mut h, v);
    }
    golden(&h, "stats-2var-num.png");
    // S1: quadratic fit.
    h.handle(key(Key::Symb));
    press(&mut h, &[Key::Enter, Key::Down, Key::Down, Key::Enter]);
    press(&mut h, &[Key::Down; 6]);
    golden(&h, "stats-2var-fits.png");
    press(&mut h, &[Key::Enter, Key::Esc]);
    golden(&h, "stats-2var-symb.png");
    h.handle(key(Key::Plot));
    press(&mut h, &[Key::Enter, Key::Right, Key::Right, Key::Right]);
    golden(&h, "stats-2var-plot.png");
    h.handle(key(Key::Num));
    softkey(&mut h, 3);
    golden(&h, "stats-2var-results.png");
}

#[test]
fn stats_keeps_its_data_in_the_background() {
    let mut h = stats_host(LIGHT);
    type_line(&mut h, "42");
    h.handle(key(Key::Apps));
    h.open(AppId::Stats);
    golden(&h, "stats-kept.png");
}

#[test]
fn a_flood_of_moves_is_drawn_once() {
    // A finger dragging the Graph plot: 100 moves already waiting are handled before the next
    // frame (one present, not 100), and that frame shows them all.
    let touch = |x: u16, phase| Event::Touch { x, y: 100, phase };
    let mut p = Headless::new();
    p.tap_key(Key::D3).tap_key(Key::Plot).script([touch(100, TouchPhase::Down)]);
    p.script((1..=100).map(|i| touch(100 + i, TouchPhase::Move)));
    p.script([Event::Key { key: Key::Shift, pressed: false }]);
    run(&mut p, LIGHT);
    assert!(p.presents <= 6, "{} presents", p.presents);

    let mut h = Host::new(System { theme: LIGHT, ..System::default() }); // as `run` makes it
    for ev in [key(Key::D3), key(Key::Plot), touch(100, TouchPhase::Down)] {
        h.handle(ev);
    }
    for i in 1..=100 {
        h.handle(touch(100 + i, TouchPhase::Move));
    }
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    assert_eq!(p.shown().unwrap().pixels(), fb.pixels(), "the frame after the flood shows every move");
}

/// Swallowed input, ruled out in the run loop: keys that come while a flood of moves is being
/// drained (each key ends the drain and is handled after the frame), two keys in a row in the
/// middle of the drain, and a key right after the most moves handled in one frame: every one
/// reaches the app, in order. The screen at the end is the one the same events give one by one.
#[test]
fn keys_amid_a_flood_of_moves_are_all_handled() {
    let mv = |x: u16| Event::Touch { x, y: 120, phase: TouchPhase::Move };
    let mut events = vec![key(Key::Home)];
    let typed = [Key::D1, Key::Plus, Key::D2, Key::D3, Key::Multiply, Key::D4, Key::D5];
    for (i, &k) in typed.iter().enumerate() {
        let n = if i == 3 { prisme_launcher::MAX_EVENTS_PER_FRAME + 1 } else { 5 };
        events.extend((0..n).map(|j| mv(100 + j as u16 % 50)));
        events.extend([key(k), Event::Key { key: k, pressed: false }]);
        if i == 4 {
            events.extend([key(Key::D6), Event::Key { key: Key::D6, pressed: false }]);
            // two in a row
        }
    }
    events.push(mv(10));
    let mut p = Headless::new();
    p.script(events.clone());
    run(&mut p, LIGHT);

    let mut h = Host::new(System { theme: LIGHT, ..System::default() });
    for ev in events {
        h.handle(ev);
    }
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    assert_eq!(p.shown().unwrap().pixels(), fb.pixels(), "every key typed shows");
    let mut empty = Host::new(System { theme: LIGHT, ..System::default() });
    empty.handle(key(Key::Home));
    let mut blank = Framebuffer::new();
    empty.draw(&mut blank);
    assert_ne!(fb.pixels(), blank.pixels(), "the keys typed something");
}

// ---- Sheet ----

/// Numbers typed in the Sheet go to a list that Calc and Stats read, and the sheet is there
/// as it was when you come back to it.
#[test]
fn golden_sheet_shares_a_column_with_calc_and_stats() {
    let mut h = host(LIGHT);
    press(&mut h, &[Key::Xttn]); // D: the 14th cell
    assert_eq!(h.app_name(), Some("Sheet"));
    for v in ["3", "4", "5"] {
        type_line(&mut h, v);
    }
    // One cell chosen: its column's numbers. data, to a list, L1.
    press(&mut h, &[Key::Up]);
    softkey(&mut h, 3);
    press(&mut h, &[Key::D1, Key::D2]);
    assert_eq!(h.sys.lists[1], vec![3.0, 4.0, 5.0]);
    // Calc reads it.
    h.handle(key(Key::Home));
    type_line(&mut h, "sum(L1)/size(L1)");
    golden(&h, "sheet-list-in-calc.png");
    // The sheet waited in the background, cursor and all.
    assert!(h.kept() >= 1);
    press(&mut h, &[Key::Apps, Key::Xttn]);
    assert_eq!(h.app_name(), Some("Sheet"));
    golden(&h, "sheet-kept.png");
    // Stats: >Data, the first list after the five commands.
    h.open(AppId::Stats);
    softkey(&mut h, 4);
    press(&mut h, &[Key::D6]);
    golden(&h, "sheet-list-in-stats.png");
}
