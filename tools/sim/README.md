# prisme-sim — desktop simulator (ADR-0010, tier 1)

Runs Pr1sme payload code on your computer: the G2 panel (320×240) in a window, the PC keyboard
standing in for the G2 keyboard, the mouse for the finger.

```
cargo run -p prisme-sim                # light theme (default)
cargo run -p prisme-sim -- --dark      # dark theme
cargo run -p prisme-sim -- --scale 4   # bigger window (1, 2 or 4)
```

## Keys

| PC | G2 | | PC | G2 |
|---|---|---|---|---|
| arrows | arrows | | F1 | Help |
| Enter | Enter | | F2 | Apps |
| Esc | Esc | | F3 / F4 / F5 / F6 | Symb / Plot / Num / View |
| Backspace | Backspace | | F7 | CAS |
| Home | Home | | F8 / F9 / F10 / F11 | Menu / Vars / Toolbox / Template |
| 0–9, `.`, `,`, space | same | | F12 or Pause | **On** (suspend; any key wakes) |
| `+ - * /` (numpad or `= -` `/`) | operators | | Shift / Alt | Shift / Alpha |
| S C T L G | SIN COS TAN LN LOG | | P Q N E | x^y, x², +/−, EEX |
| X / A / `[` `]` | x t θ n / a b/c / ( ) | | left mouse | finger |

## Known differences from the real G2

The simulator is for speed, not fidelity. These are checked on the emulator (tier 2) or on hardware:

- Colours: the PC shows exact RGB565; the real panel's gamma and viewing angle differ.
- Touch: the mouse is precise and noiseless; a finger is not.
- Timing: the PC is much faster. Don't judge performance here.
- Suspend: shown as a black screen until a key; no real power state.
- Battery is fixed at 87%; the clock is the PC's local time.
