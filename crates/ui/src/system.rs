//! State every screen shares: modes, theme, and the machine's clock and battery.

use prisme_hal::{Battery, Clock};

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

/// Shared state, owned by the launcher and lent to apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct System {
    pub theme: Theme,
    pub angle: Angle,
    pub cas: CasMode,
    pub entry: Entry,
    /// Screen brightness, 10..=100 (%).
    pub brightness: u8,
    /// Exam mode: some apps are blocked and the top bar shows EXAM.
    pub exam: bool,
    pub battery: Option<Battery>,
    pub clock: Option<Clock>,
}

impl Default for System {
    fn default() -> Self {
        System {
            theme: Theme::default(),
            angle: Angle::default(),
            cas: CasMode::default(),
            entry: Entry::default(),
            brightness: 100,
            exam: false,
            battery: None,
            clock: None,
        }
    }
}

impl System {
    pub fn is_dark(&self) -> bool {
        self.theme == crate::theme::DARK
    }

    /// Back to the default settings (angle, CAS, entry, theme, brightness). Exam mode and the
    /// clock and battery are not settings and stay as they are.
    pub fn reset_settings(&mut self) {
        let d = System::default();
        *self = System { exam: self.exam, battery: self.battery, clock: self.clock, ..d };
    }

    /// The backlight level for the brightness setting (0..=255).
    pub fn backlight(&self) -> u8 {
        (self.brightness.clamp(10, 100) as u32 * 255 / 100) as u8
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
