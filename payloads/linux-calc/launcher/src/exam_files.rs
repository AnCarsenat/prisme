//! What exam mode does to your files (ADR-0016), failing closed.
//!
//! Two rules, whatever the disk does:
//! - **during an exam, none of your old files is in the home folder** (the only folder Python
//!   scripts reach, and the one apps open): if the home folder cannot be emptied, exam mode
//!   does not start, and Settings says why;
//! - **nothing is lost**: files are only ever moved (in one step when the disk can), a copy is
//!   checked before its original is removed, and what could not be put back stays in the store
//!   until it can, which is tried again when an exam ends and when Pr1sme starts.
//!
//! *Hide* renames the home folder to [`EXAM_STORE`]: one `rename(2)` on the device, all or
//! nothing. *Erase* renames it to [`EXAM_TRASH`], gives the exam a fresh home, then deletes the
//! trash; if deleting stops half-way, the rest waits there, out of reach, and goes later.

use alloc::format;
use alloc::string::String;

use prisme_fs::{move_tree, Fs, FsError};

/// The home folder, the only folder Python scripts reach.
pub const HOME: &str = "/home/user";
/// Where your files wait while an exam hides them. Outside [`HOME`], so out of scripts' reach
/// (`prisme_python::process::Files`, ADR-0016).
pub const EXAM_STORE: &str = "/var/exam-hidden";
/// Where erased files wait to be deleted, out of reach like the store.
pub const EXAM_TRASH: &str = "/var/exam-erased";
/// Every folder exam mode keeps files in: scripts must never reach them.
pub const EXAM_STORES: [&str; 2] = [EXAM_STORE, EXAM_TRASH];

/// The fresh home an exam starts with: the folder and an empty `programs`.
pub fn fresh_home(fs: &mut dyn Fs) -> Result<(), FsError> {
    for d in [HOME, &format!("{HOME}/programs")] {
        match fs.mkdir(d) {
            Ok(()) | Err(FsError::Exists) => {}
            Err(e) => return Err(e),
        }
    }
    let list = fs.list(HOME)?;
    let fresh = list.iter().all(|e| e.name == "programs" && e.dir) && fs.list(&format!("{HOME}/programs"))?.is_empty();
    if fresh {
        Ok(())
    } else {
        Err(FsError::NotEmpty)
    }
}

/// Exam start with *Hide*: your files go to the store, the exam gets a fresh home. `Err`: exam
/// mode must not start (the message says why and where the files are).
pub fn hide(fs: &mut dyn Fs) -> Result<(), String> {
    // A store left by an earlier exam goes back first: deleting it would lose files, and one
    // store holds one home.
    put_back(fs).map_err(|e| {
        format!("Exam mode not started: files from an earlier exam are still in {EXAM_STORE} and could not be put back ({e}).")
    })?;
    let _ = fs.mkdir("/var");
    if fs.exists(HOME) {
        if let Err(e) = move_tree(fs, HOME, EXAM_STORE) {
            // Half-hidden is not hidden: whatever moved comes back.
            return Err(match put_back(fs) {
                Ok(()) => format!("Exam mode not started: your files could not be hidden ({e}). They are all in {HOME}."),
                Err(e2) => format!(
                    "Exam mode not started: your files could not be hidden ({e}), and some are still in {EXAM_STORE} ({e2}). Pr1sme puts them back later."
                ),
            });
        }
    }
    if let Err(e) = fresh_home(fs) {
        let back =
            put_back(fs).map_or_else(|e2| format!(" Your files are kept in {EXAM_STORE} ({e2})."), |()| String::new());
        return Err(format!("Exam mode not started: no fresh home folder for the exam ({e}).{back}"));
    }
    Ok(())
}

/// Exam start with *Erase*: your files are deleted, the exam gets a fresh home. `Ok(Some)`:
/// started, with a note (some files still wait to be deleted). `Err`: exam mode must not start.
pub fn erase(fs: &mut dyn Fs) -> Result<Option<String>, String> {
    let _ = fs.mkdir("/var");
    if fs.exists(EXAM_TRASH) {
        let _ = fs.remove(EXAM_TRASH, true);
    }
    if fs.exists(HOME) {
        // Aside in one step; if that cannot be done (another disk), deleted in place.
        if fs.exists(EXAM_TRASH) || fs.rename(HOME, EXAM_TRASH).is_err() {
            fs.remove(HOME, true)
                .map_err(|e| format!("Exam mode not started: your files could not all be erased ({e})."))?;
        }
    }
    if let Err(e) = fresh_home(fs) {
        // Not erased after all, if they can come back.
        if !fs.exists(HOME) && fs.exists(EXAM_TRASH) {
            let _ = fs.rename(EXAM_TRASH, HOME);
        }
        return Err(format!("Exam mode not started: no fresh home folder for the exam ({e})."));
    }
    Ok(empty_trash(fs))
}

/// Delete what *Erase* set aside. `Some(note)` if some of it is still there.
fn empty_trash(fs: &mut dyn Fs) -> Option<String> {
    match fs.exists(EXAM_TRASH).then(|| fs.remove(EXAM_TRASH, true)) {
        Some(Err(e)) => Some(format!(
            "Some erased files could not be deleted yet ({e}); they wait in {EXAM_TRASH}, out of reach, and go later."
        )),
        _ => None,
    }
}

/// Exam end with *Hide*: the exam's files go to `~/exam` (or `~/exam-2`… if taken, never over
/// anything), yours come back. `Err`: something stays in the store (the message says what).
pub fn restore(fs: &mut dyn Fs) -> Result<(), String> {
    if !fs.exists(EXAM_STORE) {
        return Ok(());
    }
    if fs.exists(HOME) {
        let work = format!("{EXAM_STORE}/{}", free_name(fs, EXAM_STORE, "exam"));
        if let Err(e) = move_tree(fs, HOME, &work) {
            return Err(format!(
                "Exam ended, but your files could not be put back ({e}): they are kept in {EXAM_STORE}, the exam's files in {HOME}. Pr1sme tries again at the next start."
            ));
        }
    }
    put_back(fs).map_err(|e| {
        let _ = fresh_home(fs); // apps need a home folder meanwhile
        format!(
            "Exam ended, but some of your files could not be put back ({e}): they are kept in {EXAM_STORE}. Pr1sme tries again at the next start."
        )
    })
}

/// When Pr1sme starts and when an exam ends: put back what a failed restore kept, finish
/// deleting what *Erase* set aside. Never during an exam. `Some(note)` if something is left.
pub fn recover(fs: &mut dyn Fs) -> Option<String> {
    let kept = put_back(fs)
        .err()
        .map(|e| format!("Files from an exam are still kept in {EXAM_STORE} and could not be put back ({e})."));
    let trash = empty_trash(fs);
    match (kept, trash) {
        (Some(a), Some(b)) => Some(format!("{a} {b}")),
        (a, b) => a.or(b),
    }
}

/// The store back into the home folder: in one step if there is no home, else entry by entry,
/// never over an existing file (a different file with the same name gets a free name).
fn put_back(fs: &mut dyn Fs) -> Result<(), FsError> {
    if !fs.exists(EXAM_STORE) {
        return Ok(());
    }
    if !fs.exists(HOME) {
        let _ = fs.mkdir("/home");
        return move_tree(fs, EXAM_STORE, HOME);
    }
    merge(fs, EXAM_STORE, HOME)?;
    fs.remove(EXAM_STORE, false)
}

/// Move every entry of folder `from` into folder `to`, never replacing anything; `from` ends
/// empty. Stops at the first failure, with nothing lost.
fn merge(fs: &mut dyn Fs, from: &str, to: &str) -> Result<(), FsError> {
    for e in fs.list(from)? {
        let (a, b) = (format!("{from}/{}", e.name), format!("{to}/{}", e.name));
        if !fs.exists(&b) {
            move_tree(fs, &a, &b)?;
        } else if e.dir && fs.is_dir(&b) {
            merge(fs, &a, &b)?;
            fs.remove(&a, false)?;
        } else if !e.dir && same_file(fs, &a, &b) {
            // The same file twice: a copy left by a move that stopped half-way.
            fs.remove(&a, false)?;
        } else {
            let free = format!("{to}/{}", free_name(fs, to, &e.name));
            move_tree(fs, &a, &free)?;
        }
    }
    Ok(())
}

/// Two files certainly identical. Only text is compared (`read` may change invalid UTF-8,
/// which then counts as different).
fn same_file(fs: &dyn Fs, a: &str, b: &str) -> bool {
    match (fs.read(a), fs.read(b)) {
        (Ok(x), Ok(y)) => x == y && !x.contains('\u{fffd}'),
        _ => false,
    }
}

/// `name`, else `name-2`, `name-3`… (before the extension: `notes-2.txt`), free in `dir`.
fn free_name(fs: &dyn Fs, dir: &str, name: &str) -> String {
    if !fs.exists(&format!("{dir}/{name}")) {
        return name.into();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..).map(|n| format!("{stem}-{n}{ext}")).find(|c| !fs.exists(&format!("{dir}/{c}"))).unwrap_or_default()
}
