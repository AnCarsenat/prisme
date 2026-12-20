//! The running apps, as the Shell's `ps` sees them and `kill` ends them.
//!
//! The host keeps every opened app alive until it is killed, so leaving an app keeps its data.
//! It publishes the list here after every event and carries out the `kill` requests.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

/// The launcher itself.
pub const LAUNCHER_PID: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    /// On screen now (`R`), or kept in the background (`S`).
    pub foreground: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Procs {
    pub list: Vec<Proc>,
    /// Pids to end, picked up by the host after the current event.
    pub kill: Vec<u32>,
}

pub type SharedProcs = Rc<RefCell<Procs>>;

pub fn shared() -> SharedProcs {
    Rc::new(RefCell::new(Procs::default()))
}
