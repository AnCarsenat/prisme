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
}
