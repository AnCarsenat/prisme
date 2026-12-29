# prisme-external — custom apps

Apps the owner installs, run as confined child processes that draw through a pipe
(ADR-0019). The Doom bundle (`tools/image/external/package/pr1sme-doom`) is one.

## A bundle

A folder `NAME.p1app` (NAME: 1–16 of `a-z 0-9 -`), installed as `/home/user/apps/NAME` by
`pr1sme --install-app PATH` (hard-linked when on the same file system, else copied; symbolic links refused; put in place with one rename; a reinstall
keeps the installed app's `data` folder; refused while an exam keeps files aside):

```text
doom.p1app/
  manifest        what the launcher shows and runs (below)
  pr1sme-doom     the program (a static ARM Linux executable is simplest: nothing else is readable)
  ...             its files (read-only for it)
  data/           made at the first start: its only writable folder, and its current folder
```

`manifest`, format 1 (`src/manifest.rs`), `key=value` lines, `#` comments:

```text
format=1
name=Doom                     # at most 10 characters
about=Freedoom on doomgeneric # the home screen's bottom line
exec=pr1sme-doom              # a file in the bundle (no /)
args=-mb 16                   # split at spaces
help=Esc menu  Enter fire     # the line under the app's picture
icon=............             # 12 rows of 12: . empty, # ink, * accent (optional)
```

## Running

- The program starts in `data/`, with only `PATH`, `HOME` (= `data/`) and `LANG` set, as a
  child of `pr1sme` that dies with it (`PR_SET_PDEATHSIG`).
- Confinement (`src/process.rs`, the Landlock code of `crates/python/src/sandbox.rs`): no new
  privileges, no capabilities (pr1sme is root), Landlock: read and run the bundle, read and
  write `data/`, nothing else (no `/dev`, no `/proc`, no other home file, no exam store); TCP
  bind and connect refused (Landlock 4+). **Without Landlock it does not start.**
- Files in memory (`pr1sme --mem`, the simulator): custom apps are listed but do not run.

## The protocol (version 1, `src/proto.rs`)

pr1sme owns the screen and the keyboard; the app never opens a device.

- App → pr1sme (its standard output): messages, an 8-byte header `P` `D` kind `0` length
  (u32, little-endian) and the payload: kind `P` the palette, 256 × RGB = 768 bytes, when it
  changes; kind `F` a frame, 320 × 200 palette indexes = 64000 bytes. After a frame the app
  waits for the acknowledgement. Anything else ends the app (a protocol error).
- pr1sme → app (its standard input): 2 bytes: `1 k` key `k` down, `2 k` up (HP's key numbers,
  `prisme_hal::Key`: Up 2, Esc 4, Enter 30, Alpha 36...), `3 0` the frame is on screen.
- Its standard error: kept (the last 4 KiB); the last line is shown and logged if it ends with
  a status other than 0. Status 0: back to the home screen.
- The frame is drawn at y = 14..214 (under the top bar), the manifest's help line under it, the
  soft keys (**quit**) at the bottom. While the app is not on screen pr1sme does not read it:
  it waits on its next frame (Doom's platform file does not count that time as game time).
  Keys held when it left are let go when it comes back.

## Exam mode

A custom app is never exam-safe (`App::exam_safe`): when exam mode starts it is ended (open or
kept in the background) before the home folder is hidden or erased, and with it its bundle.
During an exam the launcher lists none and opens none, whatever is on disk. Tests:
`launcher/tests/custom_apps.rs` (Hide, Erase, a disk that will not let go), `tests/process.rs`
(a fake app, confined, on Linux).
