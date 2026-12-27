//! A pseudo-terminal with a shell on it: what the Shell app's terminal talks to.
//!
//! Only some platforms can start one: the Linux device backend (`prisme-hal-linux`, the
//! calculator and QEMU) gives a [`PtySpawn`] through [`crate::Platform::terminal`]; the desktop
//! simulator only when asked (`--real-shell`), and the headless test backend never (tests pass a
//! scripted fake). Without one the Shell app is the built-in shell.
//!
//! Dropping a [`Pty`] must end everything that runs on it (the shell, its jobs), at once: exam
//! mode relies on it (ADR-0016: a shell can read what an exam hides).

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;

/// What [`Pty::read`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PtyRead {
    /// This many bytes were put at the start of the buffer.
    Data(usize),
    /// Nothing to read now (the shell is waiting, or still working).
    Empty,
    /// The shell has ended and everything it printed has been read.
    Closed,
}

/// The parent's side of a pseudo-terminal running a shell.
pub trait Pty {
    /// Take what the shell printed, without waiting.
    fn read(&mut self, buf: &mut [u8]) -> PtyRead;
    /// Send typed bytes to the shell (as a keyboard would). False once it has ended.
    fn write(&mut self, data: &[u8]) -> bool;
    /// The window size, in characters (`TIOCSWINSZ`: programs get `SIGWINCH`).
    fn resize(&mut self, cols: u16, rows: u16);
    /// The shell's process id (its session and process group have the same number).
    fn pid(&self) -> u32;
    /// End the shell and every process of its session now (`SIGKILL`). Also done on drop.
    fn kill(&mut self);
}

/// Starts a shell on a new pseudo-terminal of `cols` × `rows` characters.
pub type PtySpawn = Rc<dyn Fn(u16, u16) -> Result<Box<dyn Pty>, String>>;
