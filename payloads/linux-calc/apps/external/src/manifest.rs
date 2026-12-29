//! A custom app's `manifest`: what the launcher shows and what it runs.
//!
//! Plain text, one `key=value` per line, `#` starts a comment line:
//!
//! ```text
//! format=1
//! name=Doom
//! about=Freedoom on doomgeneric
//! exec=pr1sme-doom
//! args=-mb 16
//! help=Esc menu  Enter fire  Space use
//! icon=............      (12 lines of 12: '.' empty, '#' ink, '*' accent)
//! ```
//!
//! `format`, `name` and `exec` are required. `exec` is a file in the bundle's folder (a name,
//! no `/`). `args` are split at spaces. `icon` is optional (a plain frame otherwise).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// The manifest format this launcher reads.
pub const FORMAT: &str = "1";
/// Icons are 12 × 12, like the built-in apps'.
pub const ICON_SIZE: usize = 12;
/// The longest name the home screen's cell shows.
pub const MAX_NAME: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub about: String,
    pub exec: String,
    pub args: Vec<String>,
    /// One line of the content area's last row (below the 200 rows of the app's frame).
    pub help: String,
    /// [`ICON_SIZE`] rows of [`ICON_SIZE`] characters.
    pub icon: Vec<String>,
}

/// The icon of an app whose manifest has none.
pub fn default_icon() -> Vec<String> {
    (0..ICON_SIZE)
        .map(|y| match y {
            2 | 9 => ".##########.".to_string(),
            3..=8 => ".#........#.".to_string(),
            _ => ".".repeat(ICON_SIZE),
        })
        .collect()
}

/// Read a manifest. `Err` says what is wrong, for the log.
pub fn parse(text: &str) -> Result<Manifest, String> {
    let (mut format, mut name, mut about, mut exec, mut args, mut help) = (None, None, None, None, None, None);
    let mut icon = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(alloc::format!("line {}: not key=value", n + 1));
        };
        let value = value.trim();
        let slot = match key.trim() {
            "format" => &mut format,
            "name" => &mut name,
            "about" => &mut about,
            "exec" => &mut exec,
            "args" => &mut args,
            "help" => &mut help,
            "icon" => {
                if value.chars().count() != ICON_SIZE || !value.chars().all(|c| matches!(c, '.' | '#' | '*')) {
                    return Err(alloc::format!("line {}: an icon row is {ICON_SIZE} of . # *", n + 1));
                }
                icon.push(value.to_string());
                continue;
            }
            // Unknown keys are for later formats' readers; this one ignores them.
            _ => continue,
        };
        if slot.is_some() {
            return Err(alloc::format!("line {}: {} given twice", n + 1, key.trim()));
        }
        *slot = Some(value.to_string());
    }
    match format.as_deref() {
        Some(FORMAT) => {}
        Some(f) => return Err(alloc::format!("format {f}: this Pr1sme reads format {FORMAT}")),
        None => return Err("no format line".into()),
    }
    let name = name.filter(|n| !n.is_empty()).ok_or("no name")?;
    if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(alloc::format!("name: at most {MAX_NAME} characters"));
    }
    let exec = exec.filter(|e| !e.is_empty()).ok_or("no exec")?;
    if !is_plain_name(&exec) {
        return Err("exec: the name of a file in the app's folder".into());
    }
    if !icon.is_empty() && icon.len() != ICON_SIZE {
        return Err(alloc::format!("icon: {ICON_SIZE} rows"));
    }
    Ok(Manifest {
        name,
        about: about.unwrap_or_default(),
        exec,
        args: args.map(|a| a.split_whitespace().map(String::from).collect()).unwrap_or_default(),
        help: help.unwrap_or_default(),
        icon: if icon.is_empty() { default_icon() } else { icon },
    })
}

/// A file or folder name: not empty, no `/`, not `.` or `..`, no control characters.
pub fn is_plain_name(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains('/') && !s.contains('\\') && !s.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOOM: &str = include_str!("../../../../../tools/image/external/package/pr1sme-doom/manifest");

    #[test]
    fn the_doom_bundle_manifest_reads() {
        let m = parse(DOOM).unwrap();
        assert_eq!(m.name, "Doom");
        assert_eq!(m.exec, "pr1sme-doom");
        assert_eq!(m.args, ["-mb", "16"]);
        assert_eq!(m.icon.len(), ICON_SIZE);
        assert!(!m.help.is_empty());
    }

    #[test]
    fn bad_manifests_are_refused() {
        let ok = "format=1\nname=App\nexec=run\n";
        assert!(parse(ok).is_ok());
        assert_eq!(parse(ok).unwrap().icon, default_icon());
        for bad in [
            "name=App\nexec=run\n",
            "format=2\nname=App\nexec=run\n",
            "format=1\nexec=run\n",
            "format=1\nname=App\n",
            "format=1\nname=App\nexec=../../bin/sh\n",
            "format=1\nname=App\nexec=/bin/sh\n",
            "format=1\nname=App\nexec=..\n",
            "format=1\nname=A very long name\nexec=run\n",
            "format=1\nname=App\nname=Other\nexec=run\n",
            "format=1\nname=App\nexec=run\nicon=....\n",
            "format=1\nname=App\nexec=run\nicon=............\n",
            "format=1\nname=App\nexec=run\nno equals sign\n",
        ] {
            assert!(parse(bad).is_err(), "{bad:?} was accepted");
        }
    }

    #[test]
    fn default_icon_is_a_frame() {
        let i = default_icon();
        assert_eq!(i.len(), ICON_SIZE);
        assert!(i.iter().all(|r| r.len() == ICON_SIZE));
        assert_eq!(i[2], ".##########.");
        assert_eq!(i[5], ".#........#.");
        assert_eq!(i[0], "............");
    }
}
