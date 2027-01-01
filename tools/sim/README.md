# prisme-sim — desktop simulator (ADR-0010, tier 1)

Runs Pr1sme payload code on your computer: the G2 panel (320×240) in a window, the PC keyboard
standing in for the G2 keyboard, the mouse for the finger. Without Rust, the same code runs in a
browser: <https://ancarsenat.github.io/prisme/sim/> ([`tools/websim`](../websim/README.md); no
CAS or Python there yet). Both share the key table (`src/pckeys.rs`).

```
cargo run -p prisme-sim                # light theme (default)
cargo run -p prisme-sim -- --dark      # dark theme
cargo run -p prisme-sim -- --scale 3   # bigger window (1 to 4)
cargo run -p prisme-sim -- --mem       # files in memory, lost at exit
```

Files are kept in `~/.local/share/pr1sme-sim` (`$XDG_DATA_HOME/pr1sme-sim`), as on the
calculator: `/home/user` is its `home/user`, shared by the apps and Python scripts, and kept
between runs. Delete the folder to start again from the example files.

## Keys

Keys are read as the **characters your keyboard layout types**, so AZERTY, QWERTZ and others
work; held keys repeat. Letters are typed the G2 way, so what you practise here works on the
calculator: a small letter is typed as **Alpha, key**, a capital as **Shift, Alpha, key** (in an Alpha lock, just the key: the lock stays on). On the
home screen, Alpha + letter jumps to the app starting with it.

| PC | G2 | | PC | G2 |
|---|---|---|---|---|
| arrows, Enter, Esc | same | | F1 | Help |
| Backspace / Delete | Backspace / delete after | | F2 | Apps (Application Library) |
| Home | Home view (Tab+Home: Settings) | | F3 / F4 / F5 / F6 | Symb / Plot / Num / View |
| **Tab** | **Shift** | | F7 | CAS |
| Alt | Alpha | | F8 / F9 / F10 / F11 | Menu / Vars / Toolbox / Template |
| letters, digits, `. , space` | same | | F12 or Pause | **On** (screen off; any key wakes; Shift+On: Off, the same here) |
| `+ - * / ^` `=` `<` `>` | operators, relations | | `(` / `[` / `)` `]` | ( ) / [ ] (Shift+bracket) / step over |
| left mouse / wheel | finger (a click on an entry line puts the cursor there) / pinch (zoom) | | Ctrl+S O T L G | SIN COS TAN LN LOG |
| Shift+arrows | select (Shift, arrow) | | Ctrl+P Q N E K A | x^y, x², +/−, EEX, x t θ n, a b/c |
| | | | Ctrl+X / C / V | cut / copy / paste (Shift+Help / View / Menu) |
| | | | Ctrl+1 … Ctrl+6 | soft key 1 … 6 |

The soft keys can also be clicked, or pressed the G2 way: **Tab, F8** (Shift+Menu) numbers them,
then a digit 1–6 presses one ([APPS.md](../../docs/APPS.md#soft-keys-from-the-keyboard-shiftmenu));
Tab, F8 pastes instead when there is something to paste into a text entry.
On layouts where the digits need Shift (AZERTY), Ctrl+1…6 may not reach them: use Tab, F8, digit.

## Known differences from the real G2

The simulator is for speed, not fidelity. These are checked on the emulator (tier 2) or on hardware:

- Colours: the PC shows exact RGB565; the real panel's gamma and viewing angle differ.
- Touch: the mouse is precise and noiseless; a finger is not.
- Timing: the PC is much faster. Don't judge performance here.
- Suspend: shown as a black screen until a key; no real power state.
- Settings > System > Restart Pr1sme: the launcher starts again inside the simulator (it prints
  `Simulator: restarting Pr1sme (files kept).`), on the same files; settings and apps start
  fresh, as on the device.
- Settings > System > Restart to HP OS: there is no HP OS here; the simulator prints
  `Simulator: this would restart the calculator into HP OS` and closes, as Pr1sme would.
- Settings > System > USB loading mode: no boot ROM here either; the simulator prints
  `Simulator: this would restart the calculator into USB loading mode` and closes.
- Battery is fixed at 87%; the clock is the PC's local time.
