//! Giac through `giac/shim.cpp` (C ABI). One Giac context for the whole program.

use alloc::string::String;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};

use crate::{Cas, Settings};

extern "C" {
    fn prisme_giac_eval(input: *const c_char, degrees: c_int, approx: c_int, is_error: *mut c_int) -> *mut c_char;
    fn prisme_giac_free(p: *mut c_char);
    fn prisme_giac_version() -> *const c_char;
}

#[derive(Debug, Default)]
pub struct Giac;

impl Giac {
    pub fn new() -> Self {
        Giac
    }
}

impl Cas for Giac {
    fn eval(&mut self, input: &str, s: Settings) -> Result<String, String> {
        let c_in = CString::new(input).map_err(|_| String::from("input contains a NUL byte"))?;
        let mut is_error: c_int = 0;
        // SAFETY: the shim returns a malloc'd NUL-terminated string (or null), freed below with
        // the matching free; `c_in` outlives the call.
        unsafe {
            let p = prisme_giac_eval(c_in.as_ptr(), s.degrees as c_int, s.approx as c_int, &mut is_error);
            if p.is_null() {
                return Err("Giac returned nothing".into());
            }
            let out = CStr::from_ptr(p).to_string_lossy().into_owned();
            prisme_giac_free(p);
            if is_error != 0 {
                Err(out)
            } else {
                // Giac 2.x prints lists as list[...]: show plain brackets.
                Ok(out.replace("list[", "["))
            }
        }
    }

    fn name(&self) -> String {
        // SAFETY: a static NUL-terminated string from the shim.
        let v = unsafe { CStr::from_ptr(prisme_giac_version()) };
        alloc::format!("Giac {}", v.to_string_lossy())
    }
}
