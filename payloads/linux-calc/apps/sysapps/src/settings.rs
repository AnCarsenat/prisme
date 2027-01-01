//! Settings, in five tabs: **Calc** (angle, CAS results, entry), **Display** (theme,
//! brightness), **System** (date, time, battery, engine, build; reset settings, restart
//! Pr1sme, restart to HP OS, restart into USB loading mode, power off), **Exam**
//! (exam mode: which apps it blocks, what happens to your files, a password to leave early, a
//! time limit; and whether this build is an official release) and **Power** (battery voltage
//! and charge, USB power, the drain awake and Off, CPU load and the busiest processes,
//! backlight, interrupts, time awake and asleep: [`prisme_ui::power`]; information only). The
//! exam settings are locked while exam mode runs.
//!
//! Keys: ←→ or 1–5 change tab, ↑↓ choose a setting, Enter changes it, + and − set brightness,
//! Esc leaves. Touch: tap a tab, tap a setting (brightness: left half darker, right half
//! brighter). Reset, restart and exam mode ask first.
//!
//! **Restart Pr1sme** closes Pr1sme and starts it again, the calculator staying on
//! ([`AppAction::RestartPr1sme`]): files are kept, settings and open apps start fresh. The same
//! exam rule as the restart to HP OS below (a restart would end the exam).
//!
//! **Restart to HP OS** closes Pr1sme and restarts the calculator into HP's own system
//! ([`AppAction::RestartToHpOs`]). Not during an exam: the row then says to leave exam mode
//! first (through its password), so hidden files are brought back the normal way and the
//! password cannot be skipped from the menu. Not after a NAND boot either ([`BootSource::Nand`]):
//! installing Pr1sme in the NAND erased HP's firmware, so the row says so instead.
//!
//! **USB loading mode** (Restart into USB loading mode, for a new kit) closes Pr1sme and resets
//! the chip into the boot ROM's Serial Download mode ([`AppAction::RestartToUsbLoading`]), so
//! the next RAM boot needs no short on BOOT_MODE1. The same exam rule as the restart to HP OS.
//!
//! **Power off** turns the calculator off for real ([`AppAction::PowerOff`]), after a question
//! that says what is lost ([`off_question`]). Off (Shift+On) is a suspend that keeps everything;
//! this is for storing the calculator for a long time. Allowed during an exam, as on HP OS's
//! Off: the power-off ends Pr1sme and the exam with it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_hal::{BootSource, Event, Framebuffer, Key, TouchPhase};
use prisme_math::NumFormat;
use prisme_ui::build::Build;
use prisme_ui::font::LABEL;
use prisme_ui::system::{duration, long_date, off_question, time, ExamData, EXAM_APPS, EXAM_LIMITS};
use prisme_ui::{fill_rect, text, text_width, Angle, App, AppAction, CasMode, Entry, System, CONTENT, WIDTH_I};

const TOP: i32 = CONTENT.top_left.y;
const ROW_H: i32 = prisme_ui::font::ROW + 3;
const ROWS_TOP: i32 = TOP + 6;
const TABS: [&str; 5] = ["Calc", "Display", "System", "Exam", "Power"];
/// The page soft key (it opens the next page), as HP OS's "Page 1/3".
const PAGES: [&str; 5] = [">Page 1/5", ">Page 2/5", ">Page 3/5", ">Page 4/5", ">Page 5/5"];
const POWER_TAB: usize = 4;
/// Right edge of the labels; fields start after it.
const LABEL_RIGHT: i32 = 128;
const PRISME_LABEL: &str = "Restart Pr1sme";
/// The question before restarting Pr1sme itself. Settings live in memory: they start fresh.
const PRISME_QUESTION: &str =
    "Restart Pr1sme? Your files are kept (saved first); settings and open apps start fresh. The calculator stays on.";
const RESTART_LABEL: &str = "Restart to HP OS";
/// The restart question: Pr1sme runs from RAM, and a BOOT_MODE1 short left in place would
/// bring the ROM's USB loading mode back instead of HP OS (docs/GUIDE.md).
const RESTART_QUESTION: &str = "Restart into HP OS? Pr1sme closes; unsaved work is lost. Remove any short on the \
     BOOT_MODE1 pad first, or the calculator restarts into USB loading mode.";
/// The Restart to HP OS row after a NAND boot: HP's firmware was erased to install Pr1sme.
const NO_HP_OS: &str = "HP OS erased";
const NO_HP_OS_MESSAGE: &str = "No HP OS: Pr1sme is installed in its place.";
const USB_LABEL: &str = "USB loading mode";
const POWER_OFF_LABEL: &str = "Power off";
/// The question before restarting into the boot ROM's USB loading mode (Serial Download).
const USB_QUESTION: &str = "Restart into USB loading mode? Pr1sme closes; the calculator waits for a computer \
     (screen dark) until you run the RAM boot again or press RESET.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Angle,
    Cas,
    Entry,
    NumFormat,
    Decimals,
    Textbook,
    Theme,
    Brightness,
    Reset,
    RestartPrisme,
    RestartHpOs,
    RestartUsb,
    PowerOff,
    Exam,
    ExamData,
    ExamPin,
    ExamLimit,
    /// Block or allow `EXAM_APPS[i]`.
    ExamApp(usize),
    /// "Charge to 90%" (Power tab).
    ChargeTo90,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    Reset,
    RestartPrisme,
    RestartHpOs,
    RestartUsb,
    PowerOff,
    EnterExam,
    LeaveExam,
    /// Typing a new password (digits).
    SetPin,
    /// Typing the password to leave exam mode early.
    LeavePin,
}

pub struct Settings {
    tab: usize,
    sel: usize,
    ask: Option<Ask>,
    cas_engine: String,
    build: Build,
    /// Digits typed for a password question.
    pin: String,
    /// One line under the rows: "Wrong password", ...
    message: Option<&'static str>,
    /// A choice list open under a field (HP OS input forms), with its highlighted option.
    pick: Option<(Action, usize)>,
    /// The power readings drawn last ([`prisme_ui::power::Monitor::samples`]): the Power tab
    /// redraws when a new one comes.
    power_seen: u32,
}

/// One line of a tab: a setting you can change, or information.
enum Row {
    Act(Action, &'static str, String),
    Info(&'static str, String),
    Note(String),
    /// A note that is a warning (accent colour, every wrapped line).
    Warn(String),
}

impl Settings {
    /// `build`: what this firmware is (pass `prisme_ui::build::this()`).
    pub fn new(cas_engine: &str, build: Build) -> Self {
        Self {
            tab: 0,
            sel: 0,
            ask: None,
            cas_engine: cas_engine.into(),
            build,
            pin: String::new(),
            message: None,
            pick: None,
            power_seen: 0,
        }
    }

    /// The Power tab: what the battery does, what uses it ([`prisme_ui::power`]).
    fn power_rows(sys: &System) -> Vec<Row> {
        use prisme_ui::power::{per_day, per_hour, span, Rate, Warning};
        let m = &sys.power;
        let mut rows = Vec::new();
        match m.warning() {
            Some(Warning::Cpu { pct, by: Some(by) }) => {
                rows.push(Row::Warn(format!("High power use: {by} keeps the CPU busy ({pct}%).")))
            }
            Some(Warning::Cpu { pct, by: None }) => rows.push(Row::Warn(format!("High power use: CPU {pct}% busy."))),
            Some(Warning::Drain { milli_per_h }) => {
                rows.push(Row::Warn(format!("High power use: the battery drains {}.", per_hour(milli_per_h))))
            }
            None => {}
        }
        let dash = || String::from("-");
        let battery = match (m.millivolts, m.charge_milli, sys.battery) {
            (Some(mv), Some(c), _) => {
                format!("{}.{:02} V, {}.{}%", mv / 1000, mv % 1000 / 10, c / 1000, c % 1000 / 100)
            }
            (None, Some(c), _) => format!("{}.{}%", c / 1000, c % 1000 / 100),
            (_, None, Some(b)) => format!("{}%", b.percent),
            _ => dash(),
        };
        rows.push(Row::Info("Battery", battery));
        let source = prisme_ui::power::power_from(m);
        rows.push(Row::Info("Power from", source.into()));
        if let Some((charger, current)) = prisme_ui::power::charger_rows(m) {
            rows.push(Row::Info("Charger", charger));
            if let Some(c) = current {
                rows.push(Row::Info("Charge current", c));
            }
        }
        if let Some(full) = prisme_ui::power::full_in(m) {
            rows.push(Row::Info("Full in", full));
        }
        rows.push(Row::Act(
            Action::ChargeTo90,
            "Charge to 90%",
            if m.charge_to_90 { "On (4.10 V)" } else { "Off (4.20 V)" }.into(),
        ));
        let gathering = |have: u64, need: u64| match have {
            0 => String::from("not enough data yet"),
            _ => format!("not enough data yet ({} of {})", span(have), span(need)),
        };
        let awake = match m.awake() {
            _ if m.samples == 0 => dash(),
            Rate::External => "- (on USB power)".into(),
            Rate::Gathering { have_ms, need_ms } => gathering(have_ms, need_ms),
            Rate::Drain { milli_per_h } => match m.hours_left() {
                Some(h) => format!("{}, ~{h} h left", per_hour(milli_per_h)),
                None => per_hour(milli_per_h),
            },
        };
        rows.push(Row::Info("Drain, awake", awake));
        let off = match m.off() {
            Rate::Gathering { have_ms, need_ms } => gathering(have_ms, need_ms),
            Rate::Drain { milli_per_h } => per_day(milli_per_h),
            Rate::External => dash(),
        };
        rows.push(Row::Info("Drain, Off", off));
        let cpu = match (m.cpu_pct, m.cpu_mhz) {
            (Some(p), Some(f)) => format!("{p}% busy, {f} MHz"),
            (Some(p), None) => format!("{p}% busy"),
            (None, Some(f)) => format!("{f} MHz"),
            (None, None) => dash(),
        };
        rows.push(Row::Info("CPU", cpu));
        if m.top.is_empty() {
            rows.push(Row::Info("Busiest", dash()));
        }
        for (i, b) in m.top.iter().enumerate() {
            rows.push(Row::Info(if i == 0 { "Busiest" } else { "" }, format!("{} {}% (pid {})", b.name, b.pct, b.pid)));
        }
        rows.push(Row::Info("Backlight", format!("{}%", sys.brightness)));
        rows.push(Row::Info("Interrupts", m.irq_per_s.map_or_else(dash, |n| format!("{n}/s"))));
        let since =
            if m.samples == 0 { dash() } else { format!("awake {}, Off {}", span(m.awake_ms), span(m.asleep_ms)) };
        rows.push(Row::Info("Since boot", since));
        let screen = if m.samples == 0 { dash() } else { span(m.awake_ms.saturating_sub(m.screen_off_ms)) };
        rows.push(Row::Info("Screen on", screen));
        rows
    }

    fn rows(&self, sys: &System) -> Vec<Row> {
        let on_off = |b: bool| String::from(if b { "On" } else { "Off" });
        match self.tab {
            0 => alloc::vec![
                Row::Act(Action::Angle, "Angle measure", sys.angle.long().into()),
                Row::Act(Action::Cas, "CAS results", sys.cas.long().into()),
                Row::Act(Action::Entry, "Entry", sys.entry.long().into()),
                Row::Act(Action::NumFormat, "Number format", sys.num_format.name().into()),
                Row::Act(Action::Decimals, "Decimals", format!("{}", sys.num_format.digits())),
                Row::Act(Action::Textbook, "Textbook display", String::from(if sys.textbook { "On" } else { "Off" })),
            ]
            .into_iter()
            // Decimals mean nothing in Standard: the field appears with the other formats.
            .filter(|r| !(matches!(r, Row::Act(Action::Decimals, ..)) && sys.num_format == NumFormat::Standard))
            .collect(),
            1 => alloc::vec![
                Row::Act(Action::Theme, "Theme", if sys.is_dark() { "Dark" } else { "Light" }.into()),
                Row::Act(Action::Brightness, "Brightness", format!("{}%", sys.brightness)),
            ],
            2 => alloc::vec![
                Row::Info("Date", sys.clock.map(|c| long_date(&c)).unwrap_or_else(|| "-".into())),
                Row::Info("Time", sys.clock.map(|c| time(&c)).unwrap_or_else(|| "-".into())),
                Row::Info(
                    "Battery",
                    sys.battery.map(|b| format!("{}%, {}", b.percent, b.state())).unwrap_or_else(|| "-".into()),
                ),
                Row::Info("CAS engine", self.cas_engine.clone()),
                Row::Info("Build", self.build.describe()),
                Row::Act(Action::Reset, "Reset settings", "Reset".into()),
                if sys.exam {
                    Row::Info(PRISME_LABEL, "leave exam mode first".into())
                } else {
                    Row::Act(Action::RestartPrisme, PRISME_LABEL, "Restart".into())
                },
                if sys.boot == BootSource::Nand {
                    Row::Info(RESTART_LABEL, NO_HP_OS.into())
                } else if sys.exam {
                    Row::Info(RESTART_LABEL, "leave exam mode first".into())
                } else {
                    Row::Act(Action::RestartHpOs, RESTART_LABEL, "Restart".into())
                },
                if sys.exam {
                    Row::Info(USB_LABEL, "leave exam mode first".into())
                } else {
                    Row::Act(Action::RestartUsb, USB_LABEL, "Restart".into())
                },
                // Last, so the restarts keep their places.
                Row::Act(Action::PowerOff, POWER_OFF_LABEL, "Power off".into()),
            ],
            POWER_TAB => Self::power_rows(sys),
            _ => {
                let verdict = if self.build.is_official() {
                    Row::Note("This build is the latest official release.".into())
                } else {
                    Row::Warn("Not the latest official release: not valid for exams.".into())
                };
                let cfg = sys.exam_cfg;
                let pin = if cfg.has_pin() { format!("{} digits", cfg.pin_len) } else { "none".into() };
                let mut rows = alloc::vec![Row::Act(Action::Exam, "Exam mode", on_off(sys.exam))];
                if let Some(note) = &sys.exam_note {
                    rows.push(Row::Warn(note.clone()));
                }
                if sys.exam {
                    // Locked while it runs: shown, not changeable.
                    if let Some(left) = sys.exam_left() {
                        rows.push(Row::Info("Time left", duration(left)));
                    }
                    rows.push(Row::Info("Your files", cfg.data.long().into()));
                    rows.push(Row::Info("Password to leave", pin));
                    let blocked: Vec<&str> = EXAM_APPS.iter().copied().filter(|a| cfg.blocks(a)).collect();
                    let list = if blocked.is_empty() { "none".into() } else { blocked.join(", ") };
                    rows.push(Row::Note(format!("Blocked: {list}.")));
                } else {
                    rows.push(Row::Act(Action::ExamData, "Your files", cfg.data.long().into()));
                    rows.push(Row::Act(Action::ExamPin, "Password to leave", pin));
                    rows.push(Row::Act(Action::ExamLimit, "Time limit", duration(cfg.limit)));
                    for (i, app) in EXAM_APPS.iter().enumerate() {
                        let v = if cfg.blocks(app) { "blocked" } else { "allowed" };
                        rows.push(Row::Act(Action::ExamApp(i), app, v.into()));
                    }
                }
                rows.push(Row::Info("Build", self.build.describe()));
                rows.push(verdict);
                rows
            }
        }
    }

    /// The rows on screen with their y: scrolled so the selected field is in view, and only
    /// the rows that fit above the help line (a long warning must not push rows under it).
    fn visible(&self, sys: &System) -> Vec<(i32, Row, Option<usize>)> {
        let bottom = CONTENT.top_left.y + CONTENT.size.height as i32 - prisme_ui::HELP_H;
        let rows = self.layout(sys);
        let sel_bottom =
            rows.iter().filter(|(_, r)| matches!(r, Row::Act(..))).nth(self.sel).map_or(0, |(y, _)| y + ROW_H);
        let shift = (sel_bottom - bottom).max(0);
        let mut n = 0;
        rows.into_iter()
            .map(|(y, r)| {
                let i = matches!(r, Row::Act(..)).then(|| {
                    n += 1;
                    n - 1
                });
                (y - shift, r, i)
            })
            .filter(|(y, r, _)| {
                let h = if matches!(r, Row::Note(_) | Row::Warn(_)) { prisme_ui::font::LROW } else { ROW_H };
                *y >= ROWS_TOP && y + h <= bottom
            })
            .collect()
    }

    /// Each row with its top y; notes wrap to the screen width (so they take more than one line).
    fn layout(&self, sys: &System) -> Vec<(i32, Row)> {
        const NOTE_LINE: i32 = prisme_ui::font::LROW;
        const PX: i32 = WIDTH_I - 20;
        let mut y = ROWS_TOP;
        let mut out = Vec::new();
        for r in self.rows(sys) {
            match r {
                Row::Note(s) => {
                    for line in prisme_ui::font::wrap(&s, PX) {
                        out.push((y, Row::Note(line)));
                        y += NOTE_LINE;
                    }
                }
                Row::Warn(s) => {
                    for line in prisme_ui::font::wrap(&s, PX) {
                        out.push((y, Row::Warn(line)));
                        y += NOTE_LINE;
                    }
                }
                other => {
                    out.push((y, other));
                    y += ROW_H;
                }
            }
        }
        out
    }

    fn actions(&self, sys: &System) -> Vec<Action> {
        self.rows(sys).into_iter().filter_map(|r| if let Row::Act(a, ..) = r { Some(a) } else { None }).collect()
    }

    /// The options of a choice field and the current one, for the list Enter opens.
    fn options(a: Action, sys: &System) -> Option<(Vec<String>, usize)> {
        let o = |v: &[&str]| v.iter().map(|s| String::from(*s)).collect::<Vec<_>>();
        Some(match a {
            Action::Angle => (o(&["Radians", "Degrees"]), (sys.angle == Angle::Deg) as usize),
            Action::Cas => (o(&["Exact", "Approximate"]), (sys.cas == CasMode::Approx) as usize),
            Action::Entry => {
                let all = [Entry::Textbook, Entry::Algebraic, Entry::Rpn, Entry::RpnPlus];
                (all.iter().map(|e| String::from(e.long())).collect(), all.iter().position(|e| *e == sys.entry)?)
            }
            Action::Theme => (o(&["Light", "Dark"]), sys.is_dark() as usize),
            Action::NumFormat => (
                o(&["Standard", "Fixed", "Scientific", "Engineering"]),
                match sys.num_format {
                    NumFormat::Standard => 0,
                    NumFormat::Fixed(_) => 1,
                    NumFormat::Sci(_) => 2,
                    NumFormat::Eng(_) => 3,
                },
            ),
            Action::Decimals => ((0..=11).map(|d| format!("{d}")).collect(), sys.num_format.digits() as usize),
            Action::Textbook => (o(&["Off", "On"]), sys.textbook as usize),
            Action::ChargeTo90 => {
                (o(&["Off (full: 4.20 V)", "On (about 90 %: 4.10 V)"]), sys.power.charge_to_90 as usize)
            }
            Action::ExamData => {
                let all = [ExamData::Keep, ExamData::Hide, ExamData::Erase];
                (
                    all.iter().map(|d| String::from(d.long())).collect(),
                    all.iter().position(|d| *d == sys.exam_cfg.data)?,
                )
            }
            Action::ExamLimit => (
                EXAM_LIMITS.iter().map(|m| duration(*m)).collect(),
                EXAM_LIMITS.iter().position(|m| *m == sys.exam_cfg.limit).unwrap_or(0),
            ),
            _ => return None,
        })
    }

    fn choose(a: Action, i: usize, sys: &mut System) {
        match a {
            Action::Angle => sys.angle = if i == 1 { Angle::Deg } else { Angle::Rad },
            Action::Cas => sys.cas = if i == 1 { CasMode::Approx } else { CasMode::Exact },
            Action::Entry => sys.entry = [Entry::Textbook, Entry::Algebraic, Entry::Rpn, Entry::RpnPlus][i.min(3)],
            Action::NumFormat => {
                let d = sys.num_format.digits();
                sys.num_format =
                    [NumFormat::Standard, NumFormat::Fixed(d), NumFormat::Sci(d), NumFormat::Eng(d)][i.min(3)];
            }
            Action::Decimals => {
                let d = i.min(11) as u8;
                sys.num_format = match sys.num_format {
                    NumFormat::Standard => NumFormat::Fixed(d),
                    NumFormat::Fixed(_) => NumFormat::Fixed(d),
                    NumFormat::Sci(_) => NumFormat::Sci(d),
                    NumFormat::Eng(_) => NumFormat::Eng(d),
                };
            }
            Action::Textbook => sys.textbook = i == 1,
            Action::ChargeTo90 => {
                if sys.power.charge_to_90 != (i == 1) {
                    sys.power.charge_to_90 = i == 1;
                    sys.power.unsaved = true;
                }
            }
            Action::Theme => {
                if (i == 1) != sys.is_dark() {
                    sys.toggle_theme();
                }
            }
            Action::ExamData if !sys.exam => {
                sys.exam_cfg.data = [ExamData::Keep, ExamData::Hide, ExamData::Erase][i.min(2)]
            }
            Action::ExamLimit if !sys.exam => sys.exam_cfg.limit = EXAM_LIMITS[i.min(EXAM_LIMITS.len() - 1)],
            _ => {}
        }
    }

    fn act(&mut self, a: Action, sys: &mut System, up: bool) {
        if let Some((_, cur)) = Self::options(a, sys) {
            if !(sys.exam && matches!(a, Action::ExamData | Action::ExamLimit)) {
                self.pick = Some((a, cur));
            }
            return;
        }
        match a {
            Action::Angle
            | Action::Cas
            | Action::Entry
            | Action::Theme
            | Action::NumFormat
            | Action::Decimals
            | Action::Textbook
            | Action::ChargeTo90 => {}
            Action::Brightness => {
                sys.brightness =
                    if up { (sys.brightness + 10).min(100) } else { sys.brightness.saturating_sub(10).max(10) };
            }
            Action::Reset => self.ask = Some(Ask::Reset),
            Action::RestartPrisme if !sys.exam => self.ask = Some(Ask::RestartPrisme),
            Action::RestartPrisme => {}
            Action::RestartHpOs if !sys.exam && sys.boot != BootSource::Nand => self.ask = Some(Ask::RestartHpOs),
            Action::RestartHpOs => {}
            Action::RestartUsb if !sys.exam => self.ask = Some(Ask::RestartUsb),
            Action::RestartUsb => {}
            Action::PowerOff => self.ask = Some(Ask::PowerOff),
            Action::Exam => {
                self.pin.clear();
                self.ask = Some(match (sys.exam, sys.exam_cfg.has_pin()) {
                    (false, _) => Ask::EnterExam,
                    (true, true) => Ask::LeavePin,
                    (true, false) => Ask::LeaveExam,
                });
            }
            // Exam settings change only outside exam mode.
            _ if sys.exam => {}
            Action::ExamData | Action::ExamLimit => {}
            Action::ExamPin => {
                self.pin.clear();
                self.ask = Some(Ask::SetPin);
            }
            Action::ExamApp(i) => sys.exam_cfg.toggle(i),
        }
    }

    /// The question was answered OK.
    fn confirm(&mut self, sys: &mut System) -> AppAction {
        match self.ask.take() {
            Some(Ask::Reset) => sys.reset_settings(),
            // Exam mode may have started since the question (a script, a timer): ask again later.
            Some(Ask::RestartPrisme) if sys.exam => self.message = Some("Leave exam mode first."),
            Some(Ask::RestartPrisme) => return AppAction::RestartPr1sme,
            Some(Ask::RestartHpOs) if sys.exam => self.message = Some("Leave exam mode first."),
            Some(Ask::RestartHpOs) if sys.boot == BootSource::Nand => self.message = Some(NO_HP_OS_MESSAGE),
            Some(Ask::RestartHpOs) => return AppAction::RestartToHpOs,
            Some(Ask::RestartUsb) if sys.exam => self.message = Some("Leave exam mode first."),
            Some(Ask::RestartUsb) => return AppAction::RestartToUsbLoading,
            Some(Ask::PowerOff) => return AppAction::PowerOff,
            Some(Ask::EnterExam) => sys.exam = true,
            Some(Ask::LeaveExam) => sys.exam = false,
            Some(Ask::SetPin) => {
                sys.exam_cfg.set_pin(&self.pin);
                self.message = Some(if sys.exam_cfg.has_pin() { "Password set." } else { "No password." });
            }
            Some(Ask::LeavePin) => {
                if sys.exam_cfg.pin_matches(&self.pin) {
                    sys.exam = false;
                } else {
                    self.message = Some("Wrong password: still in exam mode.");
                }
            }
            None => {}
        }
        AppAction::Redraw
    }

    fn set_tab(&mut self, t: usize) {
        self.tab = t % TABS.len();
        self.sel = 0;
        self.ask = None;
        self.message = None;
        self.pick = None;
    }

    /// Top of the open choice list: just under the selected field (or above it near the bottom).
    fn pick_top(&self, sys: &System) -> i32 {
        let (a, _) = self.pick.expect("a list is open");
        let n = Self::options(a, sys).map_or(0, |o| o.0.len()) as i32;
        let h = n * prisme_ui::font::ROW + 2;
        let row_y = self.visible(sys).iter().find(|(_, _, i)| *i == Some(self.sel)).map_or(ROWS_TOP, |(y, _, _)| *y);
        let below = row_y + ROW_H - 2;
        let bottom = CONTENT.top_left.y + CONTENT.size.height as i32 - prisme_ui::HELP_H;
        if below + h <= bottom {
            below
        } else {
            (row_y - 2 - h).max(CONTENT.top_left.y)
        }
    }

    /// Keys while a choice list is open.
    fn pick_key(&mut self, key: Key, sys: &mut System) -> AppAction {
        let Some((a, i)) = self.pick else { return AppAction::None };
        let n = Self::options(a, sys).map_or(1, |o| o.0.len());
        match key {
            Key::Up => self.pick = Some((a, (i + n - 1) % n)),
            Key::Down => self.pick = Some((a, (i + 1) % n)),
            Key::Enter => {
                Self::choose(a, i, sys);
                self.pick = None;
            }
            Key::Esc => self.pick = None,
            k => match prisme_ui::menu::pick(k) {
                Some(i) if i < n => {
                    Self::choose(a, i, sys);
                    self.pick = None;
                }
                _ => return AppAction::None,
            },
        }
        AppAction::Redraw
    }
}

impl App for Settings {
    fn name(&self) -> &str {
        "Settings"
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        if self.ask.is_some() || self.pick.is_some() {
            ["", "", "", "", "cancel", "OK"]
        } else {
            // Every tab has a choice (Power: Charge to 90%).
            ["Edit", "", PAGES[self.tab], "", "", "back"]
        }
    }

    fn title(&self, _: &System) -> String {
        format!("{} Settings", TABS[self.tab])
    }

    fn help(&self, sys: &System) -> Option<String> {
        if self.ask.is_some() || self.message.is_some() {
            return None; // the question or the message has the line
        }
        if self.tab == POWER_TAB {
            return Some("Every 10 s. A lightning mark in the top bar: high use".into());
        }
        let a = self.actions(sys).get(self.sel).copied()?;
        Some(String::from(match a {
            Action::Angle => "Trigonometry in radians or degrees",
            Action::Cas => "CAS results exact (sqrt(2)) or decimal (1.41421)",
            Action::Entry => "Textbook (2D), algebraic (one line), RPN or RPN+",
            Action::NumFormat => "Standard, or fixed decimals, scientific, engineering",
            Action::Decimals => "Decimals for Fixed, Scientific and Engineering",
            Action::Textbook => "Results and history in 2D, or on one line",
            Action::Theme => "Light or dark paper",
            Action::Brightness => "+ and -, or tap the left or right half",
            Action::Reset => "Angle, CAS, entry, theme, brightness to defaults",
            Action::RestartPrisme => "Close Pr1sme and start it again; files kept",
            Action::RestartHpOs => "Close Pr1sme and start HP's own system",
            Action::RestartUsb => "Restart into USB loading mode (for a new kit)",
            Action::PowerOff => "Off for real (Shift+On is a quick Off)",
            Action::Exam if sys.exam => "Leave exam mode (password if set)",
            Action::Exam => "Start exam mode with the settings below",
            Action::ExamData => "What happens to /home/user during the exam",
            Action::ExamPin => "Digits needed to leave exam mode early",
            Action::ExamLimit => "Exam mode ends by itself after this time",
            Action::ExamApp(_) => "Enter: block or allow this app in exams",
            Action::ChargeTo90 => "Stop charging at about 90 %: easier on the battery",
        }))
    }

    fn tick(&mut self, sys: &mut System) -> AppAction {
        if self.tab == POWER_TAB && self.power_seen != sys.power.samples {
            self.power_seen = sys.power.samples;
            return AppAction::Redraw;
        }
        AppAction::None
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        if let Some(ask) = self.ask {
            let typing = matches!(ask, Ask::SetPin | Ask::LeavePin);
            match ev {
                Event::Key { key: Key::Enter, pressed: true } => return self.confirm(sys),
                Event::Key { key: Key::Esc, pressed: true } => self.ask = None,
                Event::Key { key: Key::Backspace, pressed: true } if typing => {
                    self.pin.pop();
                }
                Event::Key { key, pressed: true } if typing && self.pin.len() < 8 => match key.digit() {
                    Some(d) => self.pin.push((b'0' + d) as char),
                    None => return AppAction::None,
                },
                _ => return AppAction::None,
            }
            return AppAction::Redraw;
        }
        self.message = None;
        if self.pick.is_some() {
            return match ev {
                Event::Key { key, pressed: true } => self.pick_key(key, sys),
                Event::Touch { y, phase: TouchPhase::Up, .. } => {
                    let Some((a, _)) = self.pick else { return AppAction::None };
                    let n = Self::options(a, sys).map_or(0, |o| o.0.len()) as i32;
                    let top = self.pick_top(sys);
                    let row = (y as i32 - top) / prisme_ui::font::ROW;
                    if y as i32 >= top && row < n {
                        self.pick = Some((a, row as usize));
                        self.pick_key(Key::Enter, sys)
                    } else {
                        self.pick = None;
                        AppAction::Redraw
                    }
                }
                _ => AppAction::None,
            };
        }
        let actions = self.actions(sys);
        let current = actions.get(self.sel).copied();
        match ev {
            Event::Key { key, pressed: true } => match key {
                Key::Left => self.set_tab(self.tab + TABS.len() - 1),
                Key::Right => self.set_tab(self.tab + 1),
                Key::Up if !actions.is_empty() => self.sel = (self.sel + actions.len() - 1) % actions.len(),
                Key::Down if !actions.is_empty() => self.sel = (self.sel + 1) % actions.len(),
                Key::Enter => {
                    if let Some(a) = current {
                        self.act(a, sys, true);
                    }
                }
                Key::Plus if current == Some(Action::Brightness) => self.act(Action::Brightness, sys, true),
                Key::Minus if current == Some(Action::Brightness) => self.act(Action::Brightness, sys, false),
                Key::Esc => return AppAction::Exit,
                k => match k.digit() {
                    Some(d @ 1..=5) => self.set_tab(d as usize - 1),
                    _ => return AppAction::None,
                },
            },
            Event::Touch { x, y, phase: TouchPhase::Up } => {
                let y = y as i32;
                let hit = self.visible(sys).into_iter().find_map(|(ry, r, _)| match r {
                    Row::Act(a, ..) if (ry - 2..ry - 2 + ROW_H).contains(&y) => Some(a),
                    _ => None,
                });
                let Some(a) = hit else { return AppAction::None };
                self.sel = actions.iter().position(|b| *b == a).unwrap_or(0);
                self.act(a, sys, x as i32 >= WIDTH_I / 2);
            }
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        if self.pick.is_some() {
            return self.pick_key(if index == 5 { Key::Enter } else { Key::Esc }, sys);
        }
        match (self.ask.is_some(), index) {
            (true, 4) => self.ask = None,
            (true, 5) => return self.confirm(sys),
            (false, 0) if self.tab != POWER_TAB => {
                if let Some(a) = self.actions(sys).get(self.sel).copied() {
                    self.act(a, sys, true);
                }
            }
            (false, 2) => self.set_tab(self.tab + 1),
            (false, 5) => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        // Rows as an HP OS input form: "Label:" right-aligned, the value in a field.
        let field_x = LABEL_RIGHT + 6;
        let label_st = MonoTextStyle::new(LABEL, t.muted);
        for (y, r, i) in self.visible(sys).iter() {
            let y = *y;
            match r {
                Row::Act(a, label, value) => {
                    let on = *i == Some(self.sel);
                    let l = format!("{label}:");
                    text(fb, &l, Point::new(LABEL_RIGHT - text_width(&l, label_st), y + 1), label_st);
                    let field = Rectangle::new(
                        Point::new(field_x, y - 2),
                        Size::new((WIDTH_I - 6 - field_x) as u32, ROW_H as u32 - 1),
                    );
                    if on {
                        fill_rect(fb, field, t.sel);
                    } else {
                        let _ = field.into_styled(hair).draw(fb);
                    }
                    let ink = if on { t.sel_ink } else { t.ink };
                    let st = MonoTextStyle::new(LABEL, ink);
                    if *a == Action::Brightness {
                        // A small bar after the value.
                        let (bx, bw) = (field_x + 40, 60);
                        let _ = Rectangle::new(Point::new(bx, y + 1), Size::new(bw as u32, 7))
                            .into_styled(PrimitiveStyle::with_stroke(ink, 1))
                            .draw(fb);
                        let fillw = (bw - 4) * sys.brightness as i32 / 100;
                        fill_rect(
                            fb,
                            Rectangle::new(Point::new(bx + 2, y + 3), Size::new(fillw.max(1) as u32, 3)),
                            ink,
                        );
                    }
                    text(fb, value, Point::new(field_x + 4, y + 1), st);
                }
                Row::Info(label, value) => {
                    let l = if label.is_empty() { String::new() } else { format!("{label}:") };
                    text(fb, &l, Point::new(LABEL_RIGHT - text_width(&l, label_st), y + 1), label_st);
                    text(fb, value, Point::new(field_x + 4, y + 1), MonoTextStyle::new(LABEL, t.ink));
                }
                Row::Note(s) => {
                    text(fb, s, Point::new(10, y + 1), MonoTextStyle::new(LABEL, t.muted));
                }
                Row::Warn(s) => {
                    text(fb, s, Point::new(10, y + 1), MonoTextStyle::new(LABEL, t.accent));
                }
            }
        }

        // The open choice list, under its field.
        if let Some((a, cur)) = self.pick {
            if let Some((opts, chosen)) = Self::options(a, sys) {
                let top = self.pick_top(sys);
                let row = prisme_ui::font::ROW;
                let w = opts.iter().map(|o| prisme_ui::font::width(o)).max().unwrap_or(20) + 24;
                let x = field_x.min(WIDTH_I - 4 - w);
                let r = Rectangle::new(Point::new(x, top), Size::new(w as u32, (opts.len() as i32 * row + 2) as u32));
                fill_rect(fb, r, t.paper);
                let _ = r.into_styled(PrimitiveStyle::with_stroke(t.ink, 1)).draw(fb);
                for (k, o) in opts.iter().enumerate() {
                    let y = top + 1 + k as i32 * row;
                    let hl = k == cur;
                    if hl {
                        fill_rect(fb, Rectangle::new(Point::new(x + 1, y), Size::new(w as u32 - 2, row as u32)), t.sel);
                    }
                    let st = MonoTextStyle::new(LABEL, if hl { t.sel_ink } else { t.ink });
                    if k == chosen {
                        text(fb, "*", Point::new(x + 4, y + 2), st);
                    }
                    text(fb, o, Point::new(x + 14, y + 2), st);
                }
            }
        }

        // A question or a message, at the bottom.
        let stars: String = self.pin.chars().map(|_| '*').collect();
        let line = match self.ask {
            Some(Ask::Reset) => Some(String::from("Reset all settings to their defaults?")),
            Some(Ask::RestartPrisme) => Some(String::from(PRISME_QUESTION)),
            Some(Ask::RestartHpOs) => Some(String::from(RESTART_QUESTION)),
            Some(Ask::RestartUsb) => Some(String::from(USB_QUESTION)),
            Some(Ask::PowerOff) => Some(String::from(off_question(sys.boot, sys.files_kept))),
            Some(Ask::EnterExam) => Some(String::from(match sys.exam_cfg.data {
                ExamData::Erase => "Enter exam mode? Your files will be ERASED.",
                ExamData::Hide => "Enter exam mode? Your files are hidden until it ends.",
                ExamData::Keep => "Enter exam mode? Some apps will be blocked.",
            })),
            Some(Ask::LeaveExam) => Some("Leave exam mode?".into()),
            Some(Ask::SetPin) => Some(format!("New password (digits, empty = none): {}", self.pin)),
            Some(Ask::LeavePin) => Some(format!("Password to leave exam mode: {stars}")),
            None => self.message.map(String::from),
        };
        if let Some(q) = line {
            // One line at the bottom; a long question wraps and its strip grows upwards.
            let lines = prisme_ui::font::wrap(&q, WIDTH_I - 20);
            let extra = (lines.len().max(1) as i32 - 1) * prisme_ui::font::LROW;
            let y = TOP + CONTENT.size.height as i32 - ROW_H - extra;
            let h = ROW_H + 3 + extra;
            fill_rect(fb, Rectangle::new(Point::new(0, y - 3), Size::new(WIDTH_I as u32, h as u32)), t.paper);
            let _ = Line::new(Point::new(0, y - 3), Point::new(WIDTH_I - 1, y - 3)).into_styled(hair).draw(fb);
            for (k, l) in lines.iter().enumerate() {
                text(fb, l, Point::new(10, y + k as i32 * prisme_ui::font::LROW), MonoTextStyle::new(LABEL, t.accent));
            }
        }
    }
}
