# Writing a Pr1sme app in Rust

An app is a Rust type that implements one trait, `App`. The launcher hosts it: it draws the top
bar, the help line and the six soft keys, keeps the global keys (On, Apps, Home, CAS, Shift+Home; Shift+Menu presses your soft keys from the keyboard, calling `softkey` as a tap does),
and hands the app every other key and touch. The `prisme-sdk` crate (`crates/sdk`) gathers what an
app needs behind one import and adds the pieces every app would write again: drawing in the
theme, a list, and a test harness.

The complete example is [`templates/app`](../templates/app): a unit converter in about 150 lines,
with its tests. Copy it to start.

## 1. Make the crate

```sh
cp -r templates/app payloads/linux-calc/apps/myapp
```

In `payloads/linux-calc/apps/myapp/Cargo.toml`, rename the package (`prisme-myapp`) and fix the
description. Then add it to the root `Cargo.toml`: the folder to `[workspace] members`, and
`prisme-myapp = { path = "payloads/linux-calc/apps/myapp" }` to `[workspace.dependencies]`.

```toml
[dependencies]
prisme-sdk = { workspace = true }

[dev-dependencies]
prisme-sdk = { workspace = true, features = ["std"] }   # the test harness
```

Apps are `#![no_std]` with `extern crate alloc;`: the same code runs on the calculator, in the
desktop simulator and in tests. The prelude brings `String`, `Vec`, `format!` and `vec!`.

## 2. Implement `App`

```rust
#![no_std]
extern crate alloc;

use prisme_sdk::prelude::*;

pub struct Counter { n: i64 }

impl App for Counter {
    fn name(&self) -> &str { "Counter" }

    // Six labels, "" for an empty slot. The last one is "back" in every app.
    fn softkeys(&self, _: &System) -> [&str; 6] { ["reset", "", "", "", "", "back"] }

    fn handle(&mut self, ev: Event, _: &mut System) -> AppAction {
        match pressed(&ev) {
            Some(Key::Plus) => self.n += 1,
            Some(Key::Minus) => self.n -= 1,
            Some(Key::Esc) => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn softkey(&mut self, i: usize, _: &mut System) -> AppAction {
        match i {
            0 => { self.n = 0; AppAction::Redraw }
            5 => AppAction::Exit,
            _ => AppAction::None,
        }
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let mut s = Screen::new(fb, sys);
        s.clear();
        let y = s.title("Counter");
        s.text(LEFT, y, &format!("{}", self.n));
    }
}
```

`handle` and `softkey` return what the launcher does next: `None` (nothing changed), `Redraw`,
`Exit` (back to the Application Library), `Toolbox`, or `RestartToHpOs` (close Pr1sme and
restart the calculator into HP OS; Settings uses it after asking, and the launcher refuses it
during exam mode and after a NAND boot, when HP OS is erased: ask the user first if you use it). The optional methods have defaults:

| Method | What for |
|---|---|
| `title` | The top bar's text when it is not the name ("Graph Symbolic View") |
| `help` | A line above the soft keys ("Enter function"), as on HP OS |
| `clear` | Shift+Esc: wipe the history or the form |
| `insert` | Text chosen in the Toolbox; return `Some` if you have an entry to put it in |
| `clip` | Shift+Help / View / Menu: cut, copy, paste with `sys.clipboard`; `TextInput::clip`, `MathInput::clip` and `Form::clip` do it for an entry. Return false when there is nothing to do (Shift+Menu then arms the soft keys) |
| `tick` | Called about once a second, often while `busy` is true, sooner when `next_tick` asks |
| `next_tick` | Milliseconds until you want the next `tick` (animations, timers); see §4 |
| `busy`, `interrupt` | Something is running; On stops it |
| `softkeys_shown` | `false` for a full-screen view that takes every touch |
| `toolbox` | Your own Toolbox |
| `receive` | Another app's request ([`prisme_ui::request`]: Calc's `graph(x^2)` for Graph): do it, return a few words for its history, or why not. To send one, return `AppAction::Request` and give it in `take_request`; `answered` brings back what came of it. The harness keeps what an app sends in `h.requests` |

## 3. Draw

`Screen` wraps the framebuffer with the theme, so the app looks right in the light and dark
themes without naming a colour, and writes in Prisme Sans, the project's font.

| | |
|---|---|
| `clear()` | Paper everywhere |
| `title(s)` / `heading(y, s)` | A muted heading with a hairline under it; returns the next y |
| `text`, `muted`, `text_in(.., colour)`, `code` | Text at (x, y); returns the x after it |
| `text_right`, `text_centered`, `paragraph` | Aligned and wrapped text |
| `row(y, label, value, selected)` | A list line, inverted when selected |
| `message(s)`, `error(s)` | A line at the bottom of the content (where the help line goes: use one or the other) |
| `hline`, `fill`, `frame` | Hairlines and rectangles |

`TOP`, `BOTTOM`, `LEFT` and `RIGHT` are the content area's edges and margins (the panel is
320×240; the top bar takes 14 px, the soft keys 15). Line pitch: `ROW` for content, `LROW` for
labels. `s.t` is the theme (`paper`, `ink`, `muted`, `hair`, `sel`, `sel_ink`, `accent`) and
`s.fb` the framebuffer, for anything `embedded-graphics` draws.

Keep it dense: small text, thin lines, no boxes around everything. Look at the built-in apps.

## 4. Read keys, touch, numbers

- `pressed(&ev)` gives the key of a key press; `tapped(&ev)` the point where a finger lifted.
  Keys are named as on the G2 (`Key::Enter`, `Key::D7`, `Key::Sin`, `Key::Toolbox`...).
- `TextInput` is a one-line entry with the Prime's typing rules (Alpha, Shift, cursor keys):
  give it keys with `input.key(k)`, draw it with `draw_line(fb, &input, "Value", y, sys)`.
  A tap on the line should put the cursor where it lands: pass the tap's x to
  `tap_line(&mut input, "Value", x)` (same prefix as the drawing; `tap_line_in` and
  `tap_code_line` go with `draw_line_in` and `draw_code_line`, `MathInput::tap` with
  `MathInput::draw`). They measure the line as the drawing does, scroll included.
- `List` is a numbered list in the content area: ↑↓, Enter, a digit, or a tap pick a line;
  `list.handle(ev)` returns `Pick(i)`, `Redraw`, `Back` or `None`.
- `Form` (HP-style input forms of number, choice and toggle fields) and `Picker` (a pop-up list)
  are the same ones the built-in apps use.
- `eval(sys, "2*pi+A")` works a number out as Calc does, with the angle mode and the Home
  variables. `sys.number(x)` formats it as the Number Format setting says.
- `sys.matrices` and `sys.lists` are M0..M9 and L0..L9 (the Matrices app); `prisme_sdk::ui::data`
  has their helpers.
- `sys.var("A")` and `sys.vars` are the Home variables; `sys.clock` the time and date (minutes);
  `sys.angle`, `sys.theme`, `sys.exam` the settings.
- The CAS: `prisme_sdk::cas::engine()` gives a `Box<dyn Cas>`; `cas.eval("factor(x^2-1)", settings)`.
- Files: take a `SharedFs` in your constructor (the launcher passes the session's) and use
  `prisme_sdk::fs`.

### Time and timers

`sys.millis` is the steady clock: milliseconds from an arbitrary start, never going back
(`None` on a backend without one). The launcher sets it before every `handle`, `tick` and
`draw`. `tick` comes about once a second; to be woken sooner, return the milliseconds you want
to wait from `next_tick` (at least 10 ms: `MIN_TICK_MS`). `tick` can also come early (after a
key), so check the time rather than counting ticks. `Every` does that:

```rust
struct Blink { every: Every, on: bool }   // Every::new(500)

impl App for Blink {
    fn tick(&mut self, sys: &mut System) -> AppAction {
        if self.every.fired(sys) {          // a period ended since it last said so
            self.on = !self.on;
            return AppAction::Redraw;
        }
        AppAction::None
    }
    fn next_tick(&self, sys: &System) -> Option<u32> {
        self.every.left(sys)               // ms until it fires
    }
    // ...
}
```

The first `fired` starts it; a late tick fires once, not once per period missed; `reset`
starts it again. `elapsed(sys, since)` is the time since a `sys.millis` you kept. Python has
`prisme.monotonic()` ([PYTHON.md](PYTHON.md)).

## 5. Test it

The harness plays the launcher's part, so an app is tested on its own:

```rust
use prisme_sdk::prelude::*;
use prisme_sdk::testing::Harness;

#[test]
fn counts() {
    let mut h = Harness::new(Counter { n: 0 });
    h.keys(&[Key::Plus, Key::Plus]);
    assert_eq!(h.app.n, 2);
    h.tap_softkey("reset");
    h.golden("tests/golden/counter.png");   // the frame, compared with a PNG
    h.press(Key::Esc);
    assert!(h.exited());
}
```

`press`, `keys`, `tap(x, y)` (on the soft-key row it taps the soft key), `softkey(i)`,
`tap_softkey(label)`, `tick`, `frame()`; `h.sys` is the shared state (set `h.sys.theme = DARK`,
the angle, variables). The clock and battery are fixed so frames do not change with the time.

The steady clock starts at 0 and moves only when the test says, so timed apps test the same way
every run: `h.advance(ms)` lets `ms` pass and ticks once; `h.run_for(ms)` lets `ms` pass with the
ticks the launcher would give (`next_tick`, `busy`) and returns how many asked for a redraw;
`h.millis()` reads it.

```rust
h.tap_softkey("go");
h.advance(0);                       // starts the Every
assert_eq!(h.run_for(1000), 20);    // Every::new(50): 20 frames in a second
```

A missing golden image is written and the test fails once: look at it, then commit it. After a
deliberate change to the look, `UPDATE_GOLDEN=1 cargo test -p prisme-myapp` rewrites them; the new
images are reviewed in the PR.

Run `tools/gauntlet.sh` before pushing: it runs the tests on the host and on emulated ARM.

## 6. Put it in the Application Library

The launcher (`payloads/linux-calc/launcher`) lists the apps. Four edits:

1. `launcher/Cargo.toml`: `prisme-myapp = { workspace = true }`.
2. `src/lib.rs`, `enum AppId`: add `MyApp`.
3. `APPS`: add `AppInfo { id: AppId::MyApp, name: "My app", about: "what it does", icon: icons::... }`
   and grow the array's length. Icons are 12×12 ASCII art in `crates/ui/src/icons.rs`.
4. `fn open`: `AppId::MyApp => Box::new(prisme_myapp::MyApp::new()),` (pass `fs.clone()` if it
   uses files).

Exam mode blocks apps by name (`exam_blocked`): check whether yours should be. Then
`cargo run -p prisme-sim` shows it in the simulator, and a golden test in
`launcher/tests/launcher.rs` can open it with `Host::open_app(Box::new(...))`.
