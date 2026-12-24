//! The calculator's side of the `prisme` Python module.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use prisme_cas::{Cas, Settings};
use prisme_math::{var_index, Ctx};
use prisme_ui::data::{parse_name, Matrix};
use prisme_ui::{Angle, System};

use crate::Host;

/// Answers scripts with the CAS, the numeric engine and the Home variables, under the
/// calculator's settings and its exam mode.
pub struct Services<'a> {
    pub cas: &'a mut dyn Cas,
    pub sys: &'a mut System,
}

/// The most values a list or a matrix may get from a script.
pub const MAX_VALUES: usize = 10_000;

/// `1.5,2,3`: a list's values, or a matrix row, at full precision ("" when empty).
fn numbers_text(values: &[f64]) -> String {
    // Debug: the shortest exact form, with an exponent for very big or small numbers (1e-300).
    values.iter().map(|v| format!("{v:?}")).collect::<Vec<_>>().join(",")
}

/// The values of `1.5,2,3`, finite only; "" is none.
fn parse_numbers(s: &str, name: &str) -> Result<Vec<f64>, String> {
    if s.trim().is_empty() {
        return Ok(Vec::new());
    }
    s.split(',')
        .map(|t| {
            t.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("{name}: {t:?} is not a finite number"))
        })
        .collect()
}

/// A matrix from `1,2;3,4` (rows split by `;`); "" is empty.
fn parse_matrix(s: &str, name: &str) -> Result<Matrix, String> {
    if s.trim().is_empty() {
        return Ok(Matrix::default());
    }
    // Checked before parsing, so a huge request costs little.
    if s.bytes().filter(|&b| b == b',' || b == b';').count() >= MAX_VALUES {
        return Err(format!("{name}: too many values (at most {MAX_VALUES})"));
    }
    let rows = s.split(';').map(|r| parse_numbers(r, name)).collect::<Result<Vec<_>, _>>()?;
    let cols = rows[0].len();
    if cols == 0 || rows.iter().any(|r| r.len() != cols) {
        return Err(format!("{name}: the rows must all have the same length"));
    }
    Ok(Matrix { rows: rows.len(), cols, cells: rows.concat() })
}

impl Services<'_> {
    /// The index of `name` if it is a matrix (`matrix`) or a list name: M0..M9, L0..L9.
    fn data_index(name: &str, matrix: bool) -> Result<usize, String> {
        match parse_name(name) {
            Some((m, i)) if m == matrix => Ok(i),
            _ if matrix => Err(format!("{name}: matrices are M0 to M9")),
            _ => Err(format!("{name}: lists are L0 to L9")),
        }
    }

    /// Requests on lists (`l…`) and matrices (`m…`): get, set, del, names.
    fn data(&mut self, matrix: bool, verb: &str, arg: &str) -> Result<String, String> {
        match verb {
            "names" => {
                let set: Vec<String> = if matrix {
                    self.sys
                        .matrices
                        .iter()
                        .enumerate()
                        .filter(|(_, m)| !m.is_empty())
                        .map(|(i, _)| format!("M{i}"))
                        .collect()
                } else {
                    self.sys
                        .lists
                        .iter()
                        .enumerate()
                        .filter(|(_, l)| !l.is_empty())
                        .map(|(i, _)| format!("L{i}"))
                        .collect()
                };
                Ok(set.join(","))
            }
            // Empty: not set.
            "get" => {
                let i = Self::data_index(arg, matrix)?;
                Ok(if matrix {
                    let m = &self.sys.matrices[i];
                    if m.is_empty() {
                        String::new()
                    } else {
                        m.cells.chunks(m.cols).map(numbers_text).collect::<Vec<_>>().join(";")
                    }
                } else {
                    numbers_text(&self.sys.lists[i])
                })
            }
            "set" => {
                let (name, value) = arg.split_once(' ').unwrap_or((arg, ""));
                let i = Self::data_index(name, matrix)?;
                if matrix {
                    self.sys.matrices[i] = parse_matrix(value, name)?;
                } else {
                    if value.bytes().filter(|&b| b == b',').count() >= MAX_VALUES {
                        return Err(format!("{name}: too many values (at most {MAX_VALUES})"));
                    }
                    self.sys.lists[i] = parse_numbers(value, name)?;
                }
                Ok(String::new())
            }
            "del" => {
                let i = Self::data_index(arg, matrix)?;
                if matrix {
                    self.sys.matrices[i] = Matrix::default();
                } else {
                    self.sys.lists[i].clear();
                }
                Ok(String::new())
            }
            _ => Err(format!("{verb}: unknown request")),
        }
    }

    fn cas(&mut self, expr: &str, approx: bool) -> Result<String, String> {
        // A blocked CAS is blocked from scripts too.
        if self.sys.exam && self.sys.exam_cfg.blocks("CAS") {
            return Err("the CAS is not available in exam mode".into());
        }
        self.cas.eval(expr, Settings { degrees: self.sys.angle == Angle::Deg, approx })
    }
}

impl Host for Services<'_> {
    fn call(&mut self, verb: &str, arg: &str) -> Result<String, String> {
        let index =
            |name: &str| var_index(name).ok_or_else(|| format!("{name}: Home variables are A to Z (not E, T, X, Y)"));
        match verb {
            "cas" => self.cas(arg, false),
            "approx" => self.cas(arg, true),
            "calc" => {
                let ctx = Ctx { degrees: self.sys.angle == Angle::Deg, vars: self.sys.vars, ..Ctx::default() };
                prisme_math::eval(arg, &ctx).map(|v| v.to_string()).map_err(|e| e.to_string())
            }
            // Empty: not set.
            "get" => Ok(self.sys.vars[index(arg)?].map(|v| v.to_string()).unwrap_or_default()),
            "set" => {
                let (name, value) = arg.split_once(' ').ok_or("set: no value")?;
                let i = index(name)?;
                let v = value.parse::<f64>().ok().filter(|v| v.is_finite());
                self.sys.vars[i] = Some(v.ok_or_else(|| format!("{name}: not a finite number"))?);
                Ok(String::new())
            }
            "del" => {
                self.sys.vars[index(arg)?] = None;
                Ok(String::new())
            }
            "names" => Ok(self.sys.vars_set().into_iter().map(|(n, _)| n).collect()),
            "lget" | "lset" | "ldel" | "lnames" => self.data(false, &verb[1..], arg),
            "mget" | "mset" | "mdel" | "mnames" => self.data(true, &verb[1..], arg),
            "angle" => Ok(if self.sys.angle == Angle::Deg { "deg" } else { "rad" }.into()),
            "show" | "key" | "wait_key" | "is_down" | "touch" | "input" | "menu" | "form" | "message" => {
                Err("the screen, the keys and input() work in the Python app".into())
            }
            _ => Err(format!("{verb}: unknown request")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use prisme_cas::Unavailable;

    fn ask(sys: &mut System, verb: &str, arg: &str) -> Result<String, String> {
        Services { cas: &mut Unavailable, sys }.call(verb, arg)
    }

    #[test]
    fn lists_round_trip_at_full_precision() {
        let mut sys = System::default();
        assert_eq!(ask(&mut sys, "lget", "L1"), Ok(String::new()), "empty: not set");
        assert_eq!(ask(&mut sys, "lset", "L1 0.1, -2.5,1e-300,3"), Ok(String::new()));
        assert_eq!(sys.lists[1], [0.1, -2.5, 1e-300, 3.0]);
        assert_eq!(ask(&mut sys, "lget", "L1").as_deref(), Ok("0.1,-2.5,1e-300,3.0"));
        assert_eq!(ask(&mut sys, "lset", "L0 7"), Ok(String::new()));
        assert_eq!(ask(&mut sys, "lnames", "").as_deref(), Ok("L0,L1"));
        assert_eq!(ask(&mut sys, "ldel", "L1"), Ok(String::new()));
        assert_eq!(ask(&mut sys, "lnames", "").as_deref(), Ok("L0"));
        // An empty list is no list.
        assert_eq!(ask(&mut sys, "lset", "L0 "), Ok(String::new()));
        assert!(sys.lists[0].is_empty());
    }

    #[test]
    fn matrices_round_trip_by_rows() {
        let mut sys = System::default();
        assert_eq!(ask(&mut sys, "mset", "M2 1,2,3;4,5,6.5"), Ok(String::new()));
        assert_eq!(sys.matrices[2], Matrix::from_rows(&[&[1.0, 2.0, 3.0], &[4.0, 5.0, 6.5]]));
        assert_eq!(ask(&mut sys, "mget", "M2").as_deref(), Ok("1.0,2.0,3.0;4.0,5.0,6.5"));
        assert_eq!(ask(&mut sys, "mnames", "").as_deref(), Ok("M2"));
        assert_eq!(ask(&mut sys, "mdel", "M2"), Ok(String::new()));
        assert_eq!(ask(&mut sys, "mget", "M2"), Ok(String::new()));
        assert_eq!(ask(&mut sys, "mnames", ""), Ok(String::new()));
    }

    #[test]
    fn bad_names_values_and_sizes_are_refused() {
        let mut sys = System::default();
        for (verb, arg) in [
            ("lget", "M1"),
            ("lget", "L10"),
            ("lget", "l1"),
            ("mget", "L1"),
            ("mset", "M 1"),
            ("lset", "L1 1,nan"),
            ("lset", "L1 inf"),
            ("lset", "L1 1,,2"),
            ("lset", "L1 2 3"),
            ("mset", "M1 1,2;3"),
            ("mset", "M1 1,2;"),
            ("mset", "M1 1e999"),
        ] {
            assert!(ask(&mut sys, verb, arg).is_err(), "{verb} {arg}");
        }
        assert_eq!(sys.data_set(), [], "nothing was changed");
        let ones = |n: usize| vec!["1"; n].join(",");
        assert_eq!(ask(&mut sys, "lset", &format!("L1 {}", ones(MAX_VALUES))), Ok(String::new()));
        assert_eq!(ask(&mut sys, "mset", &format!("M1 {}", ones(MAX_VALUES))), Ok(String::new()));
        assert_eq!(
            ask(&mut sys, "lset", &format!("L2 {}", ones(MAX_VALUES + 1))),
            Err(format!("L2: too many values (at most {MAX_VALUES})"))
        );
        assert!(ask(&mut sys, "mset", &format!("M2 {}", ones(MAX_VALUES + 1))).is_err());
    }

    #[test]
    fn an_exam_that_hides_the_data_leaves_scripts_nothing() {
        let mut sys = System::default();
        sys.lists[1] = vec![1.0, 2.0];
        sys.matrices[1] = Matrix::from_rows(&[&[1.0]]);
        // What the launcher does when an exam hides the data.
        sys.exam = true;
        let hidden = (core::mem::take(&mut sys.matrices), core::mem::take(&mut sys.lists));
        assert_eq!(ask(&mut sys, "lget", "L1"), Ok(String::new()));
        assert_eq!(ask(&mut sys, "mget", "M1"), Ok(String::new()));
        assert_eq!(ask(&mut sys, "lnames", ""), Ok(String::new()));
        assert_eq!(ask(&mut sys, "mnames", ""), Ok(String::new()));
        assert_eq!(hidden.1[1], [1.0, 2.0], "kept aside, untouched");
    }
}
