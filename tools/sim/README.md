# prisme-sim — desktop simulator (ADR-0010, tier 1)

Runs Pr1sme payload code on your computer: the G2 panel (320×240) in a window, the PC keyboard
standing in for the G2 keyboard, the mouse for the finger.

```
cargo run -p prisme-sim                # light theme (default)
cargo run -p prisme-sim -- --dark      # dark theme
cargo run -p prisme-sim -- --scale 4   # bigger window (1, 2 or 4)
```

## Keys

Letters are typed the G2 way, so what you practise in the simulator works on the calculator:
a lowercase letter is sent as **Shift, Alpha, key**; with PC Shift held, as **Alpha, key**
(capital). On the home screen, Alpha + letter jumps to the app starting with it.

| PC | G2 | | PC | G2 |
|---|---|---|---|---|
| arrows, Enter, Esc | same | | F1 | Help |
| Backspace / Delete | Backspace | | F2 | Apps |
| Home | Home (Shift+Home: status panel) | | F3 / F4 / F5 / F6 | Symb / Plot / Num / View |
| **Tab** | **Shift** | | F7 | CAS |
| Alt | Alpha | | F8 / F9 / F10 / F11 | Menu / Vars / Toolbox / Template |
| a–z / A–Z | small / capital letters | | F12 or Pause | **On** (suspend; any key wakes) |
| 0–9, `.`, `,`, space | same | | `[` `]` or `(` `)` | ( ) |
| `+ - * / ^` `=` `<` `>` | operators, relations | | Ctrl+S C T L G | SIN COS TAN LN LOG |
| left mouse / wheel | finger / pinch (zoom) | | Ctrl+P Q N E X A | x^y, x², +/−, EEX, x t θ n, a b/c |

## Known differences from the real G2

The simulator is for speed, not fidelity. These are checked on the emulator (tier 2) or on hardware:

- Colours: the PC shows exact RGB565; the real panel's gamma and viewing angle differ.
- Touch: the mouse is precise and noiseless; a finger is not.
- Timing: the PC is much faster. Don't judge performance here.
- Suspend: shown as a black screen until a key; no real power state.
- Battery is fixed at 87%; the clock is the PC's local time.
