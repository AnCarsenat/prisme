//! Numbers as a calculator shows them: 12 significant digits, no float noise, `E` notation for
//! very large or small values (`1.5E-7`, like the HP Prime's EEX).

use alloc::format;
use alloc::string::String;

const DIGITS: i32 = 12;

fn pow10(e: i32) -> f64 {
    libm::pow(10.0, e as f64)
}

/// Round to `DIGITS` significant digits.
fn round_sig(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let mag = libm::floor(libm::log10(libm::fabs(x))) as i32;
    let scale = DIGITS - 1 - mag;
    // Divide by a power of ten rather than multiply by its inverse: 10^-n is not exact.
    if scale >= 0 {
        libm::round(x * pow10(scale)) / pow10(scale)
    } else {
        libm::round(x / pow10(-scale)) * pow10(-scale)
    }
}

/// Format a finite number for display.
pub fn format(x: f64) -> String {
    let r = round_sig(x);
    if r == 0.0 {
        return "0".into();
    }
    let a = libm::fabs(r);
    if (1e-4..1e12).contains(&a) {
        // Plain notation. `{}` prints the shortest representation that round-trips, which for
        // an already rounded value has no noise.
        return format!("{r}");
    }
    let mut exp = libm::floor(libm::log10(a)) as i32;
    let mut mant = r / pow10(exp);
    // Rounding can carry into the next power of ten (9.9999999999999 -> 10).
    let m = libm::round(mant * pow10(DIGITS - 1)) / pow10(DIGITS - 1);
    mant = m;
    if libm::fabs(mant) >= 10.0 {
        mant /= 10.0;
        exp += 1;
    }
    format!("{mant}E{exp}")
}

/// How numbers are shown, as in HP OS's Number Format setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NumFormat {
    /// Full precision, as [`format`].
    #[default]
    Standard,
    /// A fixed number of decimal places: 123.46 (Fixed 2).
    Fixed(u8),
    /// One digit before the point, `n` after, and an exponent: 1.23E2 (Scientific 2).
    Sci(u8),
    /// Like Scientific, with the exponent a multiple of 3: 123.46E0, 1.23E9 (Engineering 2).
    Eng(u8),
}

impl NumFormat {
    /// Digits for Fixed, Scientific and Engineering.
    pub fn digits(self) -> u8 {
        match self {
            NumFormat::Standard => 4,
            NumFormat::Fixed(n) | NumFormat::Sci(n) | NumFormat::Eng(n) => n,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            NumFormat::Standard => "Standard",
            NumFormat::Fixed(_) => "Fixed",
            NumFormat::Sci(_) => "Scientific",
            NumFormat::Eng(_) => "Engineering",
        }
    }
}

/// `x` rounded to `n` decimals, without "-0".
fn fixed(x: f64, n: u8) -> String {
    let s = format!("{:.*}", n as usize, x);
    if s.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') {
        s.trim_start_matches('-').into()
    } else {
        s
    }
}

/// Format a finite number in the chosen format.
pub fn format_as(x: f64, f: NumFormat) -> String {
    match f {
        NumFormat::Standard => format(x),
        NumFormat::Fixed(n) => {
            // Too big or too small to show usefully: fall back to scientific, as HP OS does.
            if x != 0.0 && (libm::fabs(x) >= 1e12 || libm::fabs(x) < pow10(-(n as i32))) {
                format_as(x, NumFormat::Sci(n))
            } else {
                fixed(x, n)
            }
        }
        NumFormat::Sci(n) | NumFormat::Eng(n) => {
            if x == 0.0 {
                return format!("{}E0", fixed(0.0, n));
            }
            let mut exp = libm::floor(libm::log10(libm::fabs(x))) as i32;
            if matches!(f, NumFormat::Eng(_)) {
                exp = exp.div_euclid(3) * 3;
            }
            let mut mant = x / pow10(exp);
            // Rounding can carry: 9.996 with 2 digits is 10.00, so 1.00E(exp+1).
            let limit = if matches!(f, NumFormat::Eng(_)) { 1000.0 } else { 10.0 };
            let rounded: f64 = fixed(mant, n).parse().unwrap_or(mant);
            if libm::fabs(rounded) >= limit {
                exp += if matches!(f, NumFormat::Eng(_)) { 3 } else { 1 };
                mant = x / pow10(exp);
            }
            format!("{}E{exp}", fixed(mant, n))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_numbers() {
        assert_eq!(format(14.0), "14");
        assert_eq!(format(2.5), "2.5");
        assert_eq!(format(-0.0), "0");
        assert_eq!(format(0.1 + 0.2), "0.3", "float noise is rounded away");
        assert_eq!(format(0.49999999999999994), "0.5");
        assert_eq!(format(core::f64::consts::PI), "3.14159265359");
        assert_eq!(format(123456789012.0), "123456789012");
    }

    #[test]
    fn e_notation() {
        assert_eq!(format(1e12), "1E12");
        assert_eq!(format(1.5e-7), "1.5E-7");
        assert_eq!(format(-6.02214076e23), "-6.02214076E23");
        assert_eq!(format(9.99999999999999e20), "1E21", "rounding carries into the exponent");
    }

    #[test]
    fn number_formats() {
        use NumFormat::*;
        assert_eq!(format_as(123.456789, Fixed(2)), "123.46");
        assert_eq!(format_as(-0.001, Fixed(2)), "-1.00E-3", "too small for 2 decimals");
        assert_eq!(format_as(0.0, Fixed(2)), "0.00");
        assert_eq!(format_as(-0.004, Fixed(2)), "-4.00E-3");
        assert_eq!(format_as(123.456789, Sci(2)), "1.23E2");
        assert_eq!(format_as(9.996, Sci(2)), "1.00E1", "rounding carries into the exponent");
        assert_eq!(format_as(1.23456e9, Eng(2)), "1.23E9");
        assert_eq!(format_as(123456.0, Eng(2)), "123.46E3");
        assert_eq!(format_as(0.00012, Eng(1)), "120.0E-6");
        assert_eq!(format_as(2.5, Standard), "2.5");
    }
}
