# HP OS parity: what we copy, what we keep

Pr1sme should feel like an HP Prime to anyone who has used one. Where HP OS navigates better, we
copy its *behaviour*; where Pr1sme is better, we keep ours. We copy interaction and layout only:
never HP's code, fonts, icons or artwork, and never anything from its firmware (ADR-0003).

Sources: the *HP Prime Graphing Calculator User Guide* (2018-01, shipped with HP's Virtual
Calculator 2.4.2) and the user's G2. HP's emulator was installed in an isolated Wine prefix but
does not start under Wine 11 (it calls WinRT DNS-SD discovery, which Wine does not implement).

## HP OS does it better: copy

| # | HP OS | Pr1sme before | Status |
|---|---|---|---|
| 1 | **Home** key opens Home view (the calculator); **Apps** opens the Application Library; **CAS** key opens CAS; **Shift+Home** opens Home Settings; **Shift+CAS** CAS settings | Home and Apps both went to the launcher; Shift+Home opened the status panel | done |
| 2 | Title bar names the screen, centred: "Function Symbolic View", "Application Library" | nameless bar | done |
| 3 | **Shift+Esc** = Clear (history, or a form's fields back to defaults) | none | done |
| 4 | Application Library: **Start / Reset** soft keys; most-recently-used first; letters jump | grid only | done |
| 5 | A **help line** above the soft keys says what the selected thing does ("Enter function") | none | done |
| 6 | Symbolic view rows: check box, colour, `F1(X)=`, a field; empty slots F1…F9 always listed | variable rows, "new equation" line | done |
| 7 | Plot view is **full screen**: one **Menu** button opens the soft keys; coordinates at the bottom | six soft keys always shown | done |
| 8 | **Shift+Symb / Plot / Num** open setup input forms (angle override; X/Y range, ticks; table start/step) | no setup views | done |
| 9 | Menus pop up with **numbered** items and cascading sub-menus; digits and first letters jump; ↑ at top wraps | flat list | done |
| 10 | Toolbox tabs (**Math / CAS / App / Catlg**) are soft keys at the bottom | tabs at the top | done |
| 11 | Soft keys: **menu buttons** (open a menu) look different from **command buttons** | all the same | done |
| 12 | Settings are **input forms** with pages ("Page 1/3"): text fields, choose lists (✓ on the current value), toggles; Enter on a field opens its list | tabs of rows | done |
| 13 | Tap the right of the title bar: **Quick Settings** (angle, calendar) | taps change angle / CAS directly, panel | kept ours: one tap instead of two |
| 14 | **Matrix** and **List** catalogs and editors (M0–M9, L0–L9): sizes in the catalog, a grid that grows as you type, Go → / Go ↓, shared with the CAS | none | done (Matrices app; no Shift+4/7 shortcut, Shift+4 types `<`) |
| 15 | **Solve** app: E1..E9 with check boxes; Num view of the variables, Solve from the value as guess, answers named Zero / Sign Reversal / Extremum; **Linear Solver** grid | none | done (one Solve app, two pages; see `docs/APPS.md`) |
| 16 | **Statistics 1Var / 2Var**: Num grid of columns typed like HP (Enter stores and moves down), H1–H5 / S1–S5 analyses in Symb, histogram, box and scatter plots with fits, Stats results | no statistics app | done (one Stats app, both modes) |
| 17 | **Spreadsheet** app: a grid of cells with formulas (`=SUM(A1:A5)`, `$A$1`), fill, formats, and its values shared with the rest | none | done (Sheet app: original design, charts in the app, columns to lists L0–L9 and ranges to matrices M0–M9) |

## Pr1sme does it better: keep

- Paper look (light and dark), one accent colour, dense type from one place (`prisme_ui::font`).
- Textbook rendering everywhere, CAS answers included; inline CAS plots (`plot(f)`).
- Unlimited equations in Graph, with every kind on one Symbolic view and Fcn analysis.
- Apps keep their data (as HP does) *and* `ps` / `kill` show and free them.
- Exam settings with files hidden or erased, a password and a time limit; an honest build check.
- **Shift+Menu** presses the soft keys from the keyboard (numbers 1–6 on the labels); on HP OS
  they are touch only. See [APPS.md](APPS.md#soft-keys-from-the-keyboard-shiftmenu).
- **Cut, copy, paste** in every text entry and between apps (Shift+Help, Shift+View,
  Shift+Menu; Shift+arrows select), Textbook structure kept, emptied by exam mode. See
  [APPS.md](APPS.md#cut-copy-and-paste-shifthelp-shiftview-shiftmenu).
- Shell, Files, Editor and Python shell on a real Linux; real Giac, newer than HP's.
