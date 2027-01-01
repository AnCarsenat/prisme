//! Pr1sme Python engine.
//!
//! The Python app talks to a [`Python`]: give it source code, get back what it printed and, if it
//! failed, the error. With the `std` feature (default) [`engine`] runs a real interpreter in its
//! own process ([`process::Process`]): MicroPython on the calculator, as on the HP Prime, or
//! `python3` on a desktop. A crash or an endless loop in a script cannot take the calculator
//! down with it; the engine stops it and starts a fresh interpreter.
//!
//! Scripts reach the calculator with `import prisme` (docs/PYTHON.md): while a script runs it can
//! call back into Pr1sme, which answers through a [`Host`].

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

pub mod dialog;
mod host;
mod menus;
#[cfg(feature = "std")]
pub mod process;
pub mod programs;
#[cfg(all(feature = "std", target_os = "linux"))]
pub mod sandbox;
pub mod screen;

pub use host::Services;
pub use menus::toolbox;
pub use programs::Programs;

/// What one run produced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// Everything printed, and the value of a bare expression (`>>> 1+1` prints `2`).
    pub text: String,
    /// `NameError: name 'x' is not defined` — the error's type and message, one line.
    pub error: Option<String>,
}

/// What a script running in the background ([`Python::start`]) did next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Live {
    /// Text it printed.
    Print(String),
    /// A request from the `prisme` module (verb, argument), waiting for [`Python::answer`].
    Call(String, String),
    /// It ended; with the error that ended it.
    Done(Option<String>),
}

/// What a session can use, for the Toolbox. Functions are written `name()`, the rest `name`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    /// Modules this interpreter has, ready to import.
    pub available: Vec<String>,
    /// Imported modules, under the name the session gave them, and what each holds.
    pub imported: Vec<(String, Vec<String>)>,
    /// Defined in the session, or imported by name (`from random import randint`).
    pub defined: Vec<String>,
}

/// What answers a script's calls to the `prisme` module while it runs.
pub trait Host {
    /// `verb` is the service (`cas`, `calc`, `get`...), `arg` its argument. The answer is one
    /// line of text; an error is raised in the script.
    fn call(&mut self, verb: &str, arg: &str) -> Result<String, String>;
}

pub trait Python {
    /// "MicroPython 1.24.1", "Python 3.13.1", or why there is none.
    fn name(&mut self) -> String;
    /// Run `code` in the session: variables and imports stay for the next run.
    /// Its `prisme` calls go to `host`.
    fn run(&mut self, code: &str, host: &mut dyn Host) -> Output;
    /// Start `code` in the background, for the app to follow with [`Python::next`] while the
    /// screen stays live: no time limit, the app stops it. False: this engine cannot, use `run`.
    fn start(&mut self, _code: &str) -> bool {
        false
    }
    /// What the running script did since the last call; `None`: nothing yet.
    fn next(&mut self) -> Option<Live> {
        None
    }
    /// The answer to the [`Live::Call`] just returned; an error is raised in the script.
    fn answer(&mut self, _answer: Result<String, String>) {}
    /// Stop the running script. Its variables go with it.
    fn stop(&mut self) {
        self.restart();
    }
    /// What can be imported, what is, and what the session defined.
    fn names(&mut self) -> Names {
        Names::default()
    }
    /// Forget every variable: a fresh interpreter.
    fn restart(&mut self);
}

/// No interpreter on this build.
pub struct Unavailable;

impl Python for Unavailable {
    fn name(&mut self) -> String {
        "no Python on this build".into()
    }
    fn run(&mut self, _: &str, _: &mut dyn Host) -> Output {
        let why = if cfg!(target_arch = "wasm32") {
            "Python is not available in the browser yet"
        } else {
            "Python is not available on this build"
        };
        Output { text: String::new(), error: Some(why.into()) }
    }
    fn restart(&mut self) {}
}

/// The engine of this build. None in the browser (wasm32): there is no process to start.
pub fn engine() -> Box<dyn Python> {
    #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
    {
        Box::new(process::Process::new())
    }
    #[cfg(any(not(feature = "std"), target_arch = "wasm32"))]
    {
        Box::new(Unavailable)
    }
}
