//! System apps: **Settings** (every system setting, explained), **About** (versions, licences,
//! credits) and **Files** (browse and manage the session's files, shared with the Shell).

#![no_std]

extern crate alloc;

mod about;
mod files;
mod settings;

pub use about::About;
pub use files::Files;
pub use settings::Settings;
