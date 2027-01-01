//! State every screen shares: modes, theme, and the machine's clock and battery.

use prisme_hal::{Battery, BootSource, Clock};

use crate::theme::Theme;

/// Angle measure for trigonometry, as on the HP Prime (radians or degrees).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Angle {
    #[default]
    Rad,
    Deg,
}

impl Angle {
    pub fn toggled(self) -> Self {
        match self {
            Angle::Rad => Angle::Deg,
            Angle::Deg => Angle::Rad,
        }
    }

    /// Short label for the top bar.
    pub fn short(self) -> &'static str {
        match self {
            Angle::Rad => "RAD",
            Angle::Deg => "DEG",
        }
    }

    pub fn long(self) -> &'static str {
        match self {
            Angle::Rad => "Radians",
            Angle::Deg => "Degrees",
        }
    }
}

/// CAS results: exact (symbolic) or approximate (decimal).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CasMode {
    #[default]
    Exact,
    Approx,
}

impl CasMode {
    pub fn toggled(self) -> Self {
        match self {
            CasMode::Exact => CasMode::Approx,
            CasMode::Approx => CasMode::Exact,
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            CasMode::Exact => "EXACT",
            CasMode::Approx => "APPROX",
        }
    }

    pub fn long(self) -> &'static str {
        match self {
            CasMode::Exact => "Exact",
            CasMode::Approx => "Approximate",
        }
    }
}

/// How calculations are entered, as on the HP Prime: **textbook** (expressions shown in 2D —
/// fractions, exponents, radicals), **algebraic** (one line), or **RPN** (a stack). **RPN+** is
/// RPN where empty levels count as 0 (`55 −` gives −55) with a timeline to go back to any
/// earlier stack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Entry {
    #[default]
    Textbook,
    Algebraic,
    Rpn,
    RpnPlus,
}

impl Entry {
    /// Next mode, cycling Textbook → Algebraic → RPN → RPN+.
    pub fn toggled(self) -> Self {
        match self {
            Entry::Textbook => Entry::Algebraic,
            Entry::Algebraic => Entry::Rpn,
            Entry::Rpn => Entry::RpnPlus,
            Entry::RpnPlus => Entry::Textbook,
        }
    }

    pub fn is_rpn(self) -> bool {
        matches!(self, Entry::Rpn | Entry::RpnPlus)
    }

    pub fn short(self) -> &'static str {
        match self {
            Entry::Textbook => "TEXT",
            Entry::Algebraic => "ALG",
            Entry::Rpn => "RPN",
            Entry::RpnPlus => "RPN+",
        }
    }

    pub fn long(self) -> &'static str {
        match self {
            Entry::Textbook => "Textbook",
            Entry::Algebraic => "Algebraic",
            Entry::Rpn => "RPN",
            Entry::RpnPlus => "RPN+ (empty = 0)",
        }
    }
}

/// Apps exam mode can block, in launcher order. Settings and About are never blocked:
/// Settings is the way out of exam mode.
pub const EXAM_APPS: [&str; 7] = ["CAS", "Calc", "Graph", "Python", "Shell", "Editor", "Files"];

/// What happens to your files (`/home/user`) when exam mode starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExamData {
    /// They stay; the blocked apps cannot show them.
    #[default]
    Keep,
    /// Set aside for the exam (an empty home folder), back when it ends.
    Hide,
    /// Deleted when the exam starts.
    Erase,
}

impl ExamData {
    pub fn toggled(self) -> Self {
        match self {
            ExamData::Keep => ExamData::Hide,
            ExamData::Hide => ExamData::Erase,
            ExamData::Erase => ExamData::Keep,
        }
    }

    pub fn long(self) -> &'static str {
        match self {
            ExamData::Keep => "Keep",
            ExamData::Hide => "Hide until the end",
            ExamData::Erase => "Erase at start",
        }
    }
}

/// Time limits offered, in minutes (0: none).
pub const EXAM_LIMITS: [u16; 7] = [0, 30, 60, 90, 120, 180, 240];

/// How exam mode behaves; set before it starts, locked while it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExamConfig {
    /// Bit `i` set: `EXAM_APPS[i]` is blocked.
    pub blocked: u8,
    pub data: ExamData,
    /// Digits needed to leave early; `pin_len == 0`: no password.
    pub pin: [u8; 8],
    pub pin_len: u8,
    /// Minutes after which exam mode ends by itself (0: when you leave it).
    pub limit: u16,
}

impl Default for ExamConfig {
    fn default() -> Self {
        // CAS, Python, Shell, Editor, Files.
        ExamConfig { blocked: 0b111_1001, data: ExamData::Keep, pin: [0; 8], pin_len: 0, limit: 0 }
    }
}

impl ExamConfig {
    pub fn blocks(&self, app: &str) -> bool {
        EXAM_APPS.iter().position(|a| *a == app).is_some_and(|i| self.blocked & (1 << i) != 0)
    }

    pub fn toggle(&mut self, i: usize) {
        self.blocked ^= 1 << i;
    }

    pub fn has_pin(&self) -> bool {
        self.pin_len > 0
    }

    /// Set the password from typed digits (up to 8); empty clears it.
    pub fn set_pin(&mut self, digits: &str) {
        self.pin = [0; 8];
        self.pin_len = 0;
        for (i, c) in digits.chars().filter(char::is_ascii_digit).take(8).enumerate() {
            self.pin[i] = c as u8;
            self.pin_len = i as u8 + 1;
        }
    }

    pub fn pin_matches(&self, digits: &str) -> bool {
        digits.as_bytes() == &self.pin[..self.pin_len as usize]
    }

    pub fn next_limit(&mut self) {
        let i = EXAM_LIMITS.iter().position(|l| *l == self.limit).unwrap_or(0);
        self.limit = EXAM_LIMITS[(i + 1) % EXAM_LIMITS.len()];
    }
}

/// "none", "30 min", "1 h 30".
pub fn duration(min: u16) -> alloc::string::String {
    match (min / 60, min % 60) {
        (0, 0) => "none".into(),
        (0, m) => alloc::format!("{m} min"),
        (h, 0) => alloc::format!("{h} h"),
        (h, m) => alloc::format!("{h} h {m:02}"),
    }
}

/// Minutes since 2000-01-01 00:00, to measure how long exam mode has run.
pub fn minutes(c: &Clock) -> u32 {
    let (y, m) = (c.year as i32, c.month as i32);
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * (m - 3) + 2) / 5 + c.day as i32;
    let base = 365 * 1999 + 1999 / 4 - 1999 / 100 + 1999 / 400 + (153 * 10 + 2) / 5 + 1;
    ((days - base).max(0) as u32) * 1440 + c.hour as u32 * 60 + c.minute as u32
}

/// Shared state, owned by the launcher and lent to apps.
#[derive(Clone, Debug, PartialEq)]
pub struct System {
    pub theme: Theme,
    pub angle: Angle,
    pub cas: CasMode,
    pub entry: Entry,
    /// Screen brightness, 10..=100 (%).
    pub brightness: u8,
    /// How decimal results are shown (Standard, Fixed n, Scientific n, Engineering n).
    pub num_format: prisme_math::NumFormat,
    /// Entries and results drawn in 2D (fractions, roots, matrices); off: on one line.
    pub textbook: bool,
    /// Exam mode: some apps are blocked and the top bar shows EXAM.
    pub exam: bool,
    pub exam_cfg: ExamConfig,
    /// When exam mode started ([`minutes`]), for the time limit.
    pub exam_since: Option<u32>,
    /// What went wrong with your files when exam mode last started or ended (set by the
    /// launcher, shown in Settings > Exam): the exam refused to start, or files are kept aside.
    pub exam_note: Option<alloc::string::String>,
    pub battery: Option<Battery>,
    /// Power use ([`crate::power`]): fed by the launcher's readings, shown in Settings > Power
    /// and as the top bar's high-power mark.
    pub power: crate::power::Monitor,
    pub clock: Option<Clock>,
    /// Where Pr1sme was started from ([`prisme_hal::Platform::boot_source`], set by the
    /// launcher): what Off's question says, and whether Settings offers Restart to HP OS.
    pub boot: BootSource,
    /// The apps' files survive a power-off ([`prisme_hal::Platform::files_kept`], set by the
    /// launcher): Pr1sme's storage on the NAND is mounted. What Off's question says.
    pub files_kept: bool,
    /// Milliseconds on the machine's steady clock (from an arbitrary start; never goes back),
    /// set by the launcher before every `handle`, `tick` and `draw`. `None` without one. For
    /// animations and timers; `clock` is the time of day, to the minute.
    pub millis: Option<u64>,
    /// The Home variables A..Z (`A:=5`), shared by Calc and Python; see [`System::var`].
    pub vars: [Option<f64>; 26],
    /// The matrices M0..M9 (the Matrices app), shared like the Home variables; see [`crate::data`].
    pub matrices: [crate::data::Matrix; crate::data::COUNT],
    /// The lists L0..L9.
    pub lists: [alloc::vec::Vec<f64>; crate::data::COUNT],
    /// What was cut or copied last, in every app ([`crate::clipboard`]); empty: nothing. In RAM
    /// only; the launcher empties it when exam mode starts and when it ends.
    pub clipboard: alloc::string::String,
}

impl Default for System {
    fn default() -> Self {
        System {
            theme: Theme::default(),
            angle: Angle::default(),
            cas: CasMode::default(),
            entry: Entry::default(),
            brightness: 100,
            num_format: prisme_math::NumFormat::Standard,
            textbook: true,
            exam: false,
            exam_cfg: ExamConfig::default(),
            exam_since: None,
            exam_note: None,
            battery: None,
            power: crate::power::Monitor::default(),
            clock: None,
            boot: BootSource::Unknown,
            files_kept: false,
            millis: None,
            vars: [None; 26],
            matrices: Default::default(),
            lists: Default::default(),
            clipboard: alloc::string::String::new(),
        }
    }
}

impl System {
    pub fn is_dark(&self) -> bool {
        self.theme == crate::theme::DARK
    }

    /// A number as the Number Format setting shows it.
    pub fn number(&self, x: f64) -> alloc::string::String {
        prisme_math::format_as(x, self.num_format)
    }

    /// Back to the default settings (angle, CAS, entry, theme, brightness, number format,
    /// display). Exam mode (and its note), the clock, the steady clock, the battery and its power
    /// readings, the boot source, the Home variables, the matrices, the lists and the clipboard are not settings
    /// and stay.
    pub fn reset_settings(&mut self) {
        let d = System::default();
        *self = System {
            exam: self.exam,
            exam_cfg: self.exam_cfg,
            exam_since: self.exam_since,
            exam_note: self.exam_note.take(),
            battery: self.battery,
            power: core::mem::take(&mut self.power),
            clock: self.clock,
            boot: self.boot,
            millis: self.millis,
            vars: self.vars,
            matrices: core::mem::take(&mut self.matrices),
            lists: core::mem::take(&mut self.lists),
            clipboard: core::mem::take(&mut self.clipboard),
            ..d
        };
    }

    /// The value of Home variable `name` (A..Z except E, T, X, Y), if it is set.
    pub fn var(&self, name: &str) -> Option<f64> {
        prisme_math::var_index(name).and_then(|i| self.vars[i])
    }

    /// The Home variables that are set, as ("A", value).
    pub fn vars_set(&self) -> alloc::vec::Vec<(alloc::string::String, f64)> {
        (0..26).filter_map(|i| self.vars[i].map(|v| (((b'A' + i as u8) as char).into(), v))).collect()
    }

    /// The backlight level for the brightness setting (0..=255).
    pub fn backlight(&self) -> u8 {
        (self.brightness.clamp(10, 100) as u32 * 255 / 100) as u8
    }

    /// Minutes of exam left, when there is a time limit and a clock.
    pub fn exam_left(&self) -> Option<u16> {
        let (since, c) = (self.exam_since?, self.clock?);
        (self.exam && self.exam_cfg.limit > 0)
            .then(|| self.exam_cfg.limit.saturating_sub(minutes(&c).saturating_sub(since) as u16))
    }

    pub fn toggle_theme(&mut self) {
        self.theme = if self.is_dark() { crate::theme::LIGHT } else { crate::theme::DARK };
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONTHS_LONG: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// Day of the week, 0 = Monday (Sakamoto's method, proleptic Gregorian).
pub fn weekday(c: &Clock) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = c.month.clamp(1, 12) as usize;
    let y = c.year as i32 - i32::from(m < 3);
    let sunday0 = (y + y / 4 - y / 100 + y / 400 + T[m - 1] + c.day as i32).rem_euclid(7);
    ((sunday0 + 6) % 7) as usize
}

/// "17 Dec"
pub fn short_date(c: &Clock) -> alloc::string::String {
    alloc::format!("{} {}", c.day, MONTHS[(c.month.clamp(1, 12) - 1) as usize])
}

/// "Thursday 17 December 2026"
pub fn long_date(c: &Clock) -> alloc::string::String {
    alloc::format!("{} {} {} {}", WEEKDAYS[weekday(c)], c.day, MONTHS_LONG[(c.month.clamp(1, 12) - 1) as usize], c.year)
}

/// "14:32"
pub fn time(c: &Clock) -> alloc::string::String {
    alloc::format!("{:02}:{:02}", c.hour, c.minute)
}

/// Settings > System > Power off's question after a RAM boot: Pr1sme and its files are lost,
/// and the next power-on starts what the NAND holds: HP OS, unless Pr1sme was installed in its
/// place (docs/GUIDE.md). Off (Shift+On) is a suspend that keeps everything: no question.
pub const OFF_QUESTION_RAM: &str = "Power off? Pr1sme runs from RAM: it and its files are lost; \
     the next On starts the NAND's system (HP OS, if still there).";
/// Power off's question after a NAND boot whose storage could not be mounted (an install that did
/// not keep it, or a refused region: `/etc/init.d/S10pr1sme-storage`): the next power-on starts
/// Pr1sme again, but the files live in the RAM file system only, so they are lost.
pub const OFF_QUESTION_NAND: &str =
    "Power off? Your files are in RAM only and are lost; the next On starts Pr1sme again (about 20 s).";
/// Power off's question after a NAND boot with Pr1sme's storage mounted ([`System::files_kept`]):
/// the files stay on the NAND, the next power-on starts Pr1sme again with them.
pub const OFF_QUESTION_NAND_KEPT: &str =
    "Power off? Your files are kept; the next On starts Pr1sme again (about 20 s).";
/// Power off's question when the boot source is not known (QEMU): only what is sure.
pub const OFF_QUESTION_UNKNOWN: &str = "Power off? Your files are in RAM only and are lost.";

/// The question Settings > System > Power off asks before a real power-off, for where Pr1sme
/// was started from ([`System::boot`]) and whether its files are kept ([`System::files_kept`]:
/// only after a NAND boot, Pr1sme's storage mounted).
pub fn off_question(boot: BootSource, files_kept: bool) -> &'static str {
    match boot {
        BootSource::Ram => OFF_QUESTION_RAM,
        BootSource::Nand if files_kept => OFF_QUESTION_NAND_KEPT,
        BootSource::Nand => OFF_QUESTION_NAND,
        BootSource::Unknown => OFF_QUESTION_UNKNOWN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: u16, month: u8, day: u8) -> Clock {
        Clock { year, month, day, hour: 0, minute: 0 }
    }

    #[test]
    fn weekdays() {
        assert_eq!(WEEKDAYS[weekday(&day(2026, 12, 17))], "Thursday");
        assert_eq!(WEEKDAYS[weekday(&day(2000, 1, 1))], "Saturday");
        assert_eq!(WEEKDAYS[weekday(&day(2024, 2, 29))], "Thursday");
    }

    #[test]
    fn dates() {
        let c = Clock { year: 2026, month: 12, day: 17, hour: 9, minute: 5 };
        assert_eq!(short_date(&c), "17 Dec");
        assert_eq!(long_date(&c), "Thursday 17 December 2026");
        assert_eq!(time(&c), "09:05");
    }

    #[test]
    fn toggles() {
        assert_eq!(Angle::Rad.toggled(), Angle::Deg);
        assert_eq!(CasMode::Approx.toggled(), CasMode::Exact);
        let mut s = System::default();
        assert!(!s.is_dark());
        s.toggle_theme();
        assert!(s.is_dark());
    }
}
