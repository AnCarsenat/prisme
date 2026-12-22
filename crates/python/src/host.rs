//! The calculator's side of the `prisme` Python module.

use alloc::format;
use alloc::string::{String, ToString};

use prisme_cas::{Cas, Settings};
use prisme_math::{var_index, Ctx};
use prisme_ui::{Angle, System};

use crate::Host;

/// Answers scripts with the CAS, the numeric engine and the Home variables, under the
/// calculator's settings and its exam mode.
pub struct Services<'a> {
    pub cas: &'a mut dyn Cas,
    pub sys: &'a mut System,
}

impl Services<'_> {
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
            "angle" => Ok(if self.sys.angle == Angle::Deg { "deg" } else { "rad" }.into()),
            "show" | "key" | "wait_key" | "is_down" | "touch" | "input" | "menu" | "form" | "message" => {
                Err("the screen, the keys and input() work in the Python app".into())
            }
            _ => Err(format!("{verb}: unknown request")),
        }
    }
}
