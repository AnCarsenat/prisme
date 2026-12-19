//! System apps: **Settings** (every system setting, explained), **About** (versions, licences,
//! credits), **Files** (browse and manage the session's files, shared with the Shell) and
//! **Editor** (notes and programs on those files).

#![no_std]

extern crate alloc;

mod about;
mod editor;
mod files;
mod settings;

pub use about::About;
pub use editor::Editor;
pub use files::Files;
pub use settings::{Settings, EXAM_BLOCKED};
