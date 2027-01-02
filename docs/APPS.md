# The apps

What the built-in apps do, one section each. For writing your own, see [SDK.md](SDK.md).
Each app keeps its data while it sits in the background (`ps` and `kill` in the built-in Shell
show and free them).

## The Application Library (home screen)

A grid of 15 cells: the built-in apps, then the custom apps that fit. Each cell is numbered as
the Toolbox numbers its lines: **1**–**9**, **0**, then **A**–**E**, and the key with that label
opens the app. As in the Toolbox, a letter needs no Alpha: A to E are the Vars, Toolbox,
Template, x t θ n and a b/c keys (on the home screen the Toolbox key is B). In the fixed order
A is Matrices, B Solve, C Stats, D Sheet and E the first custom app (D was the first custom app
before Sheet came; custom apps start one cell later); with **Sort** (A to Z, recent first) the
labels follow the cells, as the digits do. During an exam the custom apps are not listed, so no
label reaches them.

↑↓←→ move, **Enter** opens the selected app, **Alpha** then a letter selects the first app whose
name starts with it (Alpha G: Graph) without opening it. The line under the grid names the
selection and the keys there are (`1-9 0 A-D`).

## Typing: Shift and Alpha

Every text entry (Calc, CAS, Shell, Editor, Program, forms, Solve, Stats and Graph cells...)
types the same way, as on a NumWorks calculator:

| Keys | Next key types | Badge |
|------|----------------|-------|
| Shift | its second function (`asin(`, `pi`, `=`, `<`...); Shift again cancels | `S` |
| Alpha | its letter, small (`g` on sin) | `a` |
| Alpha, Alpha | small letters until Alpha again | `a*` |
| Shift, Alpha (or Alpha, Shift) | its letter, capital (`G`) | `A` |
| Shift, Alpha, Alpha | capitals until Alpha again | `A*` |
| Shift in a lock | switches the lock between small letters and capitals | `a*` ↔ `A*` |

Shift and Alpha last one key, the locks until Alpha is pressed again. The badge shows at the
right end of the entry line.

**Held down**, Shift and Alpha last for every key pressed while they are down, not only the
first:

| Held | Every key meanwhile types |
|------|---------------------------|
| Alpha | its small letter (hold Alpha, press sin, cos, tan: `ghi`) |
| Shift and Alpha (either first) | its capital |
| Shift | its second function |
| Shift, in a lock | the other case (capitals in `a*`, small letters in `A*`) |
| Alpha, in a lock | what the key prints (digits...), as a tap of Alpha would; the lock is back on release |

Letting go after using the hold leaves things as they were before it: no letter or Shift left
pending, a lock still on, none started (hold Alpha, type `abc`, let go: the next key types its
digit). A press and release with nothing between is a tap, as in the table above (Alpha twice
still locks), and the first key of a hold types exactly what it would after the same taps, so
fast typing where keys overlap is unchanged. A held letter key repeats its letter. A modifier
tapped during a hold (Alpha while Shift is held) counts for the keys after it until the hold
ends. This holds in text entries (the apps' lines, the editors, forms); elsewhere (lists, the
home screen, a script reading keys, Doom) Shift and Alpha work as taps or as the app reads them.
The rules are in `prisme_ui::held`. Lists and menus need no Alpha for their letter labels (A to E on
the home screen, the Toolbox's lines). A PC keyboard (simulator, QEMU, USB) types its characters
as they are, whatever Shift and Alpha are, and leaves a lock on: from nothing pending `a` is
Alpha, Vars and `A` is Shift, Alpha, Vars. Its own Shift works as on any PC; its Alt (Alpha) and
Tab (Shift) are taps, never held. On the browser simulator's keypad, Shift and Alpha hold while
the pointer is on them (a finger on Alpha, another on the keys).

**The bracket key**, the same in every text entry (Calc, CAS, Sheet, Graph, forms, the Python
line, the Editor and the Program app): it types `()` with the cursor between, but when a `(`
before the cursor is left open on the line it types `)` to close it (`(x+1` → `(x+1)`, and
`(` → `()`), and right after a value it steps over the `)` already there (`(1|)` → `(1)|`).
After a name (`sin`: a call), an operator or a comma it still opens a pair, and `()` then the
key again nests `(())`. Brackets in strings, and in Python comments, don't count; in code a
bracket left open on a line above (the statement goes on) counts. Shift+bracket types `[]`.

## Cut, copy and paste (Shift+Help, Shift+View, Shift+Menu)

One clipboard for every app, as text, in RAM (`crates/ui/src/clipboard.rs`). Shift first, as
for every second function:

| Keys | Does |
|---|---|
| **Shift+← →** | select a character at a time |
| **Shift+↑ ↓** | select to the start / end of the line (the Editor: a line up / down) |
| **Shift+Help** | cut |
| **Shift+View** | copy |
| **Shift+Menu** | paste, at the cursor, in place of the selection |

- **A selection grows with the arrows alone** once Shift and an arrow started it (Shift lasts
  one key on the Prime): Shift+←, ←, ← selects three characters. It ends when it is used:
  typing or pasting replaces it, Backspace deletes it, cut and copy take it. **Esc** ends it and
  leaves the cursor where the arrows put it (so Shift+↑, Esc is the start of the line; in the
  Editor, Shift+→, Shift+→, Esc the end of the line: while selecting there, Shift+← → go to the
  line's start or end and Shift+↑ ↓ a page). The selected text is shown on the selection colour.
- **Nothing selected**: cut and copy take the whole line (the Editor: the current line).
- **The history** (Calc, CAS): with an entry chosen (↑), Shift+View copies it, its input or its
  result as chosen (Shift+Help too; the history stays).
- **Textbook entry** selects in the row the cursor is in (the line, a numerator, an exponent),
  a fraction or a root counting as one; it copies the one-line form (`(1)/(3)`), and a paste
  builds the 2D form again, in Calc, the CAS or wherever, and types as is in a one-line entry.
- **Everywhere**: Calc and the CAS (every entry mode, RPN too), Graph (a Symb line: edited, or
  chosen: copy takes it, paste edits it with the clipboard), the Python shell and `input()`,
  the Program app and the Editor (several lines, line breaks and all; each cut or paste is one
  undo step), the built-in Shell's command line, Files' names, Matrices' cells, Solve, Stats,
  the input forms (a number or text field chosen: copy takes its value, paste starts typing it).
- **Sheet**: Shift+arrow starts a range of cells and the arrows alone grow it, as in a text
  entry. Copy and cut give the other apps
  the values, a tab between cells and a line per row; pasted back in the sheet they are the
  cells themselves (formulas move their references). Text from elsewhere is typed in from the
  cursor cell, a cell per tab or comma and a row per line (Calc's `6*7` becomes a formula).
  Pasted over a range, one cell or one value fills all of it. A sheet range pasted in the
  Editor keeps its lines; in a one-line entry it is one line.
- **Shell**: Shift+↑ ↓ keep scrolling back (they do not select there); Shift+← → select on the
  command line. The real shell (terminal) only pastes, on one line (a pasted line break would
  run a command): its command line is ash's own, where Shift+← → stay its start and end.
- **Shift+Menu** pastes when there is something to paste and a text entry to paste into;
  otherwise (an empty clipboard, the home screen, a plot, a running script) it presses the soft
  keys from the keyboard, as below. A PC keyboard's Ctrl+1…6 always press a soft key.
- **Exam mode** empties the clipboard when it starts (nothing copied before the exam comes in)
  and when it ends (nothing copied during it goes out). It works as usual during the exam.
- **A PC keyboard** (simulator, QEMU, USB): **Ctrl+X**, **Ctrl+C**, **Ctrl+V**, and
  **Shift+arrows**. Cos moved to Ctrl+O and x t θ n to Ctrl+K.

## Soft keys from the keyboard (Shift+Menu)

The six buttons along the bottom of the screen are touch buttons, as on HP OS. **Shift+Menu**
reaches them from the keyboard, on every screen that has some: an app, the Application
Library, the Toolbox (its tabs and OK), forms (cancel / OK), a full-screen plot (its soft keys
show while armed, as Menu shows them) and a running script (**stop**).

- Shift+Menu arms them: each label gets its number, 1 to 6, and the help line says what to do.
  In a text entry with something in the clipboard, Shift+Menu pastes instead
  ([above](#cut-copy-and-paste-shifthelp-shiftview-shiftmenu)): tap the soft keys, or paste
  nothing first (an empty clipboard: Shift+Menu numbers them).
- **1**–**6** presses that key. Or **←** **→** choose one (empty slots are skipped) and
  **Enter** presses it.
- **Esc** or **Menu** cancels. Any other key, or a touch, cancels and then does what it always
  does (armed, then `7`, types 7).

Why this combination: the soft keys need a key that no screen uses, for every screen. Digits,
Shift+digit (`<`, `>`, `pi`...) and Alpha+digit (letters) all type; Menu alone already has a
meaning in full-screen plots (show the soft keys) and in the Program editor (more). Shift+Menu
means nothing anywhere, so it can be taken by the launcher once for every app; after it, the
digits are free to number the keys, as HP's menus number their lines. A script waiting for keys
sees the Shift (it was pressed), but not the Menu or the number after it.

## Custom apps, and Doom

Apps you install yourself live in **`/home/user/apps/NAME`**, one folder each with a `manifest`
(name, 12 × 12 icon, program), the program and its files. The home screen lists them after the
built-in apps (as many as its 15 cells hold); Left from the first app reaches the last one.
Each runs as its own program, confined to its folder (it writes only its `data` folder, reads
nothing else, opens no device, no network), and Pr1sme keeps the screen: the app's picture is
drawn under the top bar, its keys line under it, and the **quit** soft key ends it. On, Shift+On,
Apps, Home and CAS work as everywhere. Left with Apps or Home, it waits, paused, until you come
back. Details: [ADR-0019](DECISIONS.md), `payloads/linux-calc/apps/external/README.md`.

**Exam mode**: custom apps are your files: when an exam starts, a running one is ended, then
they are hidden (Hide: back after the exam) or erased (Erase) with the rest of the home folder.
During an exam none is listed or opens. Without Landlock in the kernel they do not run at all.

**Install** a bundle (a folder `NAME.p1app`) from the Shell app or the console:
`pr1sme --install-app /usr/share/pr1sme/apps/doom.p1app` (in images built with
`PRISME_APPS=doom`). Reinstalling keeps its `data` folder. **Uninstall**: `rm -r
/home/user/apps/doom`. The calculator runs from RAM: like your other files, an installed app is
gone at power-off.

### Doom (Freedoom)

The Doom bundle is the doomgeneric engine (Doom's GPL source, via Chocolate Doom) with
**Freedoom: Phase 1** as its game, both free software; no id Software data is included. Doom draws
at most 35 frames a second; in QEMU a session (title, menus, a game) averaged 29 (on the G2: not
measured yet; the log says it: `app doom: ended (N frames in T s, F frames/s)`). No sound.

| Key | In the game | In Doom's menus |
|---|---|---|
| ↑ ↓ | forward, back | move |
| ← → | turn | change a setting |
| Enter | fire | choose; **yes** to a question ("quit?") |
| Space | open doors, switches (use) | |
| Alpha (held) | run | |
| `( )` and `,` | step left, step right | |
| 1–7 | weapons | digits in a saved game's name |
| Plot | the map (− and + zoom it) | |
| − + | smaller, bigger view | |
| Esc | Doom's menu (new game, save, load, quit) | back |
| Backspace | | delete (a save name) |
| Help | Doom's help screen | |

Quit with Esc, ↑ (Quit Game), Enter, Enter, or the **quit** soft key (unsaved progress lost).
Saved games are in `/home/user/apps/doom/data/.savegame`.

**Your own game**: put an IWAD you own (for example `DOOM.WAD` or `DOOM2.WAD`) in
`/home/user/apps/doom/data/`: the first `*.wad` there, by name, is played instead of Freedoom.

## Typing: tap to place the cursor

In every entry line (Calc and CAS, in Textbook and one-line entry, RPN included; the Graph and
Solve equations; Stats, Solve and Matrices cells being typed; Python and the built-in Shell;
the name and search prompts of Files, the Editor and Program), a **tap on the text puts the
cursor there**, at the nearest gap between two characters, and the next key types there. It
measures the line as it is drawn, scrolled or not: a tap at the left edge of a scrolled line
goes to the first character shown, and the line then scrolls back to show more.

- **Textbook (2D)**: a tap over a fraction goes into its numerator (above the bar) or its
  denominator (below); over an exponent, a root or a bracket, into it; on the line beside a
  raised exponent, or on the edge of a bracket or a root, just before or after it.
- **Graph and Solve, Symbolic view**: a tap on the selected equation starts editing it with the
  cursor where the tap landed; while editing, taps on its line move the cursor.
- A tap elsewhere does what it always did (choose a line, a cell, a completion); a drag on the
  entry line does nothing yet (no selection). The real Shell (a terminal on the calculator)
  keeps its own line editing.

## Calc and CAS: the history

In Textbook and Algebraic entry (RPN has a stack instead, unchanged):

- **Shift+Backspace** clears, in two steps: with something typed, it empties the entry line;
  with the line empty, or with a history entry chosen, it clears the history (what is typed
  stays). Backspace alone deletes one character of the line, or the chosen entry (below).
  Shift+Esc (Clear) and the **clear** soft key clear both, as before.
- **Backspace** with a history entry chosen (↑↓ or a tap) deletes that one entry, its input and
  its result together. The next older entry is chosen then (the newer one if it was the
  oldest), on the same side (input or result) when it has one, so Backspace again deletes the
  next; when the last one goes, the keys are the entry line's again. **Ans** is not changed: it
  keeps the last answer computed, as when the whole history is cleared; Enter on an empty line
  repeats the newest entry left. In CAS the engine's variables stay as they are (a deleted
  `a:=5` still leaves `a` set). The history lives in memory only (not saved across a reboot),
  so there is nothing on disk to update. Python and the Shell recall commands onto the line
  instead of choosing entries, so Backspace there edits the line as before.
- **Drag** up or down on the screen to scroll the history, following the finger. A finger that
  moves more than a few pixels is a drag, never a tap. Typing a key shows the newest entries
  again.
- **Tap** a past calculation to choose it: its input (upper row) or its result (lower row), on
  the same highlight as ↑↓ browsing. An error or a plot cannot be copied, so a tap on one
  chooses its input. An entry cut at the screen's edge scrolls fully into view.
- **Enter** puts the chosen input or result **at the cursor** of the entry line (it does not
  replace what is typed); the cursor goes after it. In Textbook entry it goes in as 2D maths:
  `1/4` as a fraction, `2^10` as an exponent, `sqrt(2)` as a root (in brackets when it would
  otherwise run into a number beside it). The history stays where it was scrolled, to choose
  another one.
- A tap on the entry line leaves the history and places the cursor; Esc, or any other key,
  leaves it too. ↑↓←→ browse as before, scrolling to the chosen entry.

## Calc and CAS: app commands

Three commands send what is typed to another app and open it. Each works on a line of its own
(`graph(x^2)` Enter, in Textbook or Algebraic entry, not RPN): `graph(x)+1` is no command.

| Command | What it does | History line |
|---|---|---|
| `graph(f[, g...])` | Adds each equation to Graph's Symb view, switched on, and opens the **Plot** view | `→ Graph: x^2 added (F3)` |
| `stats(list)` | 1Var: the list into **D1**, H1 on it, opens the Plot view (histogram) | `→ Stats: D1, 5 values` |
| `stats(xlist, ylist)` | 2Var: the lists into **C1** and **C2**, S1 on them, opens the Plot view (scatter and fit) | `→ Stats: C1, C2, 5 points` |
| `sheet(list or matrix)` | Puts the numbers in Sheet's first empty columns from row 1 (a list goes down one column), selects them, opens Sheet | `→ Sheet: C1:C5` |

- **Equations** are written as in Graph's Symb view, so every kind works: `graph(x^2)` or
  `graph(y=x^2)`, `graph(r=2cos(3t))` (polar), `graph((cos(t),sin(t)))` (parametric),
  `graph(x^2+y^2=16)` (implicit), `graph(y<sin(x))` (shaded). Quotes are dropped:
  `graph("x^2")`. An equation already there (spaces and `y=` aside) is switched on, not added
  twice: `→ Graph: x^2 is F3 already`. It goes in the first empty line (the one at the end if
  no other). Graph reads every equation first: if one does not read, none is added, Calc stays
  and the history shows why (`graph: x^: ...`).
- In the **CAS**, each equation is worked out by the CAS first, so `graph(diff(x^3))` plots
  `3*x^2` and `f(x):=x^2` then `graph(f(x))` plots `x^2`. Relations (`=`, `<`, `>`, except a
  leading `y=`) and parametric pairs go as typed.
- **Lists**: `L0`..`L9` and `M0`..`M9` (the Matrices app's), or written out: `{1,2,3}`,
  `[1,2,3]`, `[[1,2],[3,4]]`. Items may be calculations (`{2pi, A+1}` in Calc; in the CAS the
  CAS works them out, so `stats(seq(k^2,k,1,10))` works). `stats` replaces D1 (or C1 and C2).
- The names `graph`, `stats` and `sheet` are reserved for these commands in Calc and the CAS:
  a program's function of that name is not called, and Giac's own graph-theory `graph` is out
  of reach from the CAS line. Autocompletion offers them (`gr` shows `graph(f[, g...])` with
  its help), and the Toolbox has them under **Math > Apps** (and in **Catlg**).
- **Exam mode**: an app the exam blocks (Graph, if the exam blocks it) is not opened; the line
  says `Graph is not available in exam mode`. Stats and Sheet are never blocked.
- The app opened is the one kept in the background, with what it held: Graph keeps your other
  equations and its window; Sheet keeps its cells (and saves the file at once).
- For an app (SDK): the request is [`prisme_ui::request`]; an app returns
  `AppAction::Request` and gives it in `take_request`, the target does it in `receive` and
  the first app hears back in `answered`.

A Python tool can answer with a graph too: `return prisme.graph("x^2")` (see
[PYTHON.md](PYTHON.md#tools-custom-functions-in-calc-and-the-cas)).

## Shell (a real shell on the calculator)

On the calculator (and in QEMU) the Shell app is a **real Linux shell**: BusyBox `ash`, as
root, on a pseudo-terminal, in a terminal of 52 × 19 characters. Everything on the image works:
`ls /dev/input`, `dmesg | tail`, `micropython`, `vi`, `top`, `reboot -h` (restart into HP
OS), `reboot` (= `reboot -s`, restart into USB loading mode). It starts as a login
shell (`/etc/profile`) in the apps' home folder, which on disk is `/var/lib/pr1sme/home/user`
(`$HOME`, `~` in the prompt); there `ls` shows what Files shows.

- **Typing**: the keys type as in every text entry ([Shift and Alpha](#typing-shift-and-alpha):
  Alpha for small letters, Shift+Alpha for capitals; a key that types `()` leaves the cursor between them, → steps over `)`). Enter,
  Backspace (Shift: Delete), the arrows (history, line editing; Shift+← →: start and end of the
  line). **Esc is Ctrl-C.** Shift+Menu types the clipboard, on one line.
- **Scrolling back**: the terminal keeps the last 1000 rows that went off the top of the
  screen. **Drag** the screen (down: older lines; a finger that moves less than 6 px still
  taps) or press **Shift+↑** / **Shift+↓** (a line). While scrolled back, **↑ ↓** alone go on a
  line at a time (Shift lasts one key on the Prime), **← →** (or Shift+← →) go a page, and
  **Esc** goes back to the bottom; the top bar says how far (`Shell ↑ 120 lines`). Any other key
  goes back to the bottom and types, and so does new output, as in other terminals. At the
  bottom ↑↓ ←→ are the shell's again (history, line editing). A full-screen program (`vi`,
  `less`, `top`: the alternate screen) has no scrollback: its lines never join it, a drag does
  nothing and Shift+↑↓ are plain arrows for the program.
- **The Toolbox key** (or the **keys** soft key) gives what the keys do not type: the signs
  (`|` `&` `$` `~` `'` `\` `` ` `` `!` `?` `%` `@` `{` `}` `>>` `2>&1` `&&` `||`), the control
  keys (Ctrl-C, D, Z, L, U, W, R, Esc, Tab) and common commands.
- Soft keys: **Ctrl-C**, **Tab** (completion), **Ctrl-D**, **clear** (screen and scrollback),
  **keys**, **exit**. `exit` (or Apps) leaves the app and the shell keeps running, with
  whatever it is doing; it is there again when you come back. When the shell itself ends
  (`exit`, Ctrl-D), Enter starts a new one and Esc leaves.
- The terminal understands the VT100/ANSI subset BusyBox uses (`TERM=vt102`): cursor moves,
  erasing, scrolling regions, insert/delete, the alternate screen (`vi`, `less`), the 16
  colours (drawn in the theme's colours, light or dark). UTF-8 is decoded; a character Prisme
  Sans has no glyph for shows as a dotted box.

**Exam mode** (ADR-0016, ADR-0018): never a real shell during an exam, whatever the exam
allows. When an exam starts, a running shell is killed at once, with everything it started (its
whole session), even if the exam allows the Shell app. During an exam the Shell app is the
built-in shell below if the exam allows it, else blocked like the other apps.

**Elsewhere** (the desktop simulator, the tests, and exams that allow it) the Shell app is a
**built-in shell** that runs a few commands itself on the apps' files: `ls cd pwd cat echo mkdir
touch rm mv cp`, `> file`, `date uname uptime whoami hostname battery`, `ps kill` (the apps),
`python`, `settings`, `history clear help exit`. It keeps its last 1000 lines and scrolls back
through them the same way (drag, Shift+↑↓, then ↑↓ ←→, Esc), ↑↓ at the bottom being the command
history. `prisme-sim --real-shell` (Linux) runs your own
`$SHELL` in the terminal instead, starting in the simulator's home folder: a shell of your
computer, as you.

## Graph: zoom in the Plot view

As on the HP Prime, **+** and **−** zoom in and out around the middle of the view (or the traced
point), and the **Zoom** soft key (Menu shows the soft keys) opens the Zoom menu: 1 In, 2 Out,
3 X in, 4 X out, 5 Y in, 6 Y out, 7 Square (a unit as tall as it is wide again, keeping x),
8 the zoom axes. Each step halves or doubles a range.

The zoom axes say what + and − and the pinch scale; the soft key next to Zoom shows them and
cycles them (so does menu line 8, which stays open):

- `zoom auto` (the default) — + and − zoom both axes; a pinch zooms the axis the fingers lie
  along: side by side (the line through them within 30° of the horizontal) x only, one above the
  other (within 30° of the vertical) y only, diagonally both. The mouse wheel in the simulator
  has no direction: both.
- `zoom x&y` — both axes, whatever the fingers.
- `zoom x` — x only. `zoom y` — y only.

A pinch zooms around the point between the fingers, which stays under them. No zoom ever flips
an axis or shrinks it to nothing: a range stops at about 10⁻⁹ of its numbers (zoomed in) or
10¹² (zoomed out). The choice lasts while Graph is open. Stats' plot zooms by pinch the same way
(auto).

## Matrices (matrices M0–M9, lists L0–L9)

HP OS's Matrix and List catalogs (Shift+4, Shift+7) in one app; the **lists / matrices** soft
key switches catalog.

- **Catalog**: M0..M9 (or L0..L9) with their size (`M1  3×3`, `L2  12 items`) and first
  values; the chosen one is previewed in textbook form. ↑↓ choose, Enter or a digit (`3`: M3)
  edits, Del or **delete** clears one, Shift+Esc clears the whole catalog.
- **Editor**: a grid (a matrix) or a numbered column (a list). Type a value or an expression
  (`2pi`, `A+1`, `sqrt(2)`, `L1(2)`, worked out as Calc does, in the angle mode): Enter stores
  it and moves on, right or down (**go →** toggles). Along the first row (or down the first
  column) the matrix grows as you type past its edge; elsewhere the cursor wraps to the next
  row. Arrows move, Enter on a cell edits it, Del sets it to 0 (in a list: deletes the item),
  **ins** / **del** insert or delete a row or a column (in a list: an item), **sort** sorts a
  list, Shift+Esc clears the one edited. Taps choose a cell; a second tap edits it.

The values are shared by every app, like the Home variables A..Z:

- **CAS**: `M1` and `L2` are their values: `det(M1)`, `M1^-1`, `M1*L2`, `mean(L2)` all work.
  Only whole capitalised names that hold something are replaced (`m1`, `M10`, an empty `M3`
  stay CAS names; `M1:=...` makes a CAS variable). `L2(3)` and `M1(1,2)` give an item or a
  cell, counted from 1 as on HP OS.
- **Calc** (numbers only): `size`, `sum`, `prod`, `mean`, `max`, `min` of a list, `det`,
  `trace`, `rowDim`, `colDim` of a matrix, and items `L2(3)`, cells `M1(1,2)`, anywhere in an
  expression (`det(M1)/sum(L2)`). Anything else that names a list or a matrix says what works.
- **Vars** in Calc and the CAS lists the matrices and lists that hold something.
- **Sheet** copies a column (or any range) to a list and a range to a matrix, puts a list or
  a matrix into its cells, and its formulas read items: `=L1(2)`, `=M1(1,2)`.
- **Stats** loads a list into a data column (`>Data`, *Load L1 into D1*).
- **Python** reads them too, and stores them: `prisme.lists["L1"]` is a list of numbers,
  `prisme.matrices["M1"]` a list of rows ([PYTHON.md](PYTHON.md)); so do programs called from
  Calc and the CAS.
- **Exam mode** treats them like the Home variables: an exam that hides or erases files, or
  blocks Calc, hides them (and gives them back at the end) or erases them.

## Settings

Shift+Home, as on HP OS. Five pages (←→ or 1–5, or the **Page** soft key): **Calc** (angle,
CAS results, entry, number format, textbook display), **Display** (theme, brightness),
**System** (date, time, battery, CAS engine, build; reset settings, restart Pr1sme, restart to
HP OS, USB loading mode),
**Exam** (exam mode and its settings) and **Power** (below). ↑↓ choose a field, Enter (or
**Edit**) changes it.

**Power** says whether the calculator uses a lot of power, and what uses it. Information only
(no fields), refreshed with every reading (every 10 s):

| Row | What |
|---|---|
| Battery | cell voltage (8 ADC readings averaged) and the charge from the voltage curve, to 0.1 % |
| Power from | `battery`, `USB`, or `USB, charging` (a USB/Mains `power_supply`'s `online`, else the USB gadget's state: `not attached` is no cable); `battery (USB not sensed)` when neither is there |
| Drain, awake | %/h and the hours left at that rate; *not enough data yet (3 min of 10 min)* until 10 min of awake readings; `-` on USB power |
| Drain, Off | %/day asleep, from the charge before and after each Off of 10 min or more (the last 32, kept in `/var/power` across restarts); needs 3 h asleep in all |
| CPU | busy share of the last 10 s (`/proc/stat`) and the core clock |
| Busiest | the three processes that used the most CPU in the last 10 s (`/proc/<pid>/stat`), with their pid; a Python interpreter is named by its script (`spin.py`) |
| Backlight, Interrupts | the brightness setting; interrupts a second (`/proc/interrupts`: each wakes the core) |
| Since boot, Screen on | time awake and asleep (Off) since boot; awake time less the On key's screen-offs |

The drain is a least-squares slope through the charge readings of the last 2 h awake: the
ADC is noisy, a line through a few hundred readings is not. An Off or a time on USB power starts
a new segment (the jump across it is not drain). The charge comes from a provisional voltage
curve, so the numbers are estimates.

**High power use**: a lightning mark in the top bar, left of the battery, and a red line at the
top of the Power tab naming the cause, when

- the CPU is 50 % busy or more for 2 minutes with no key pressed meanwhile (a script or an app in
  a busy loop; the line names the busiest process). While someone types (a long computation they
  wait for) it is not raised; once raised it stays until the load drops;
- or the awake drain is 20 %/h or more (empty in under 5 h).

The thresholds are provisional, to check on a G2 (`crates/ui/src/power.rs`). Nothing is
stopped: `kill` in the Shell (or leaving the app) ends a runaway script.

**Restart Pr1sme** (System; help line *Close Pr1sme and start it again; files kept*) closes
Pr1sme and starts it again; the calculator stays on. It asks first: *Restart Pr1sme? Your files
are kept (saved first); settings and open apps start fresh. The calculator stays on.* The same
keys and the same exam rule as Restart to HP OS (a restart would end the exam). How it works:
`pr1sme` syncs its files and exits with status 12, and the session script starts it again at
once, without a reboot; the simulator starts the launcher again in its window.

**Restart to HP OS** (System) closes Pr1sme and restarts the calculator into HP's own system.
It asks first: *Restart into HP OS? Pr1sme closes; unsaved work is lost. Remove any short on the
BOOT_MODE1 pad first, or the calculator restarts into USB loading mode.* Enter or **OK**
restarts, Esc or **cancel** does nothing. Pr1sme runs from RAM for now (milestone 1), so its
files do not survive the restart. During exam mode the row reads *leave exam mode first* and
cannot be chosen: leaving early goes through Settings > Exam and its password, which brings
hidden files back; HP OS has its own exam mode. How it works: `pr1sme` exits with status 10 and
the image's session script reboots (`payloads/linux-calc/README.md`); in the simulator it
prints a line and closes.

**USB loading mode** (System; help line *Restart into USB loading mode (for a new kit)*) closes
Pr1sme and restarts the chip into its boot ROM's USB loading mode, so the next RAM boot needs no
short on BOOT_MODE1 (`docs/GUIDE.md`, step 9). It asks first: *Restart into USB loading mode?
Pr1sme closes; the calculator waits for a computer (screen dark) until you run the RAM boot
again or press RESET.* The same keys and the same exam rule as Restart to HP OS. How it works:
`pr1sme` exits with status 11 and the session script runs `reboot -s`.

## Solve

HP's **Solve** and **Linear Solver** apps in one (`payloads/linux-calc/apps/solve`), on two pages:
the "linear" and "eqns" soft keys switch them.

**Equations** (HP Solve)

- **Symb**: equations E1 to E9 with check boxes: `X^2+Y^2=25`, `V=L*W*H`, or an expression that
  equals 0. Enter or typing edits a line, "check" (or a tap on the box) chooses the equations to
  solve, Backspace or "delete" empties a line, Shift+Esc clears them all.
- **Num**: every variable of the checked equations with its value. Home variables (A, B…, but
  not E, T, X, Y) are Calc's: what Solve stores, Calc sees, and the other way round; X, Y, T and
  small letters (`k`, `a`) are kept by the app. Enter or typing sets a value (expressions are
  worked out). **Solve** solves for the selected variable, starting from its value as the guess,
  and stores the answer. The help line says what was found, in HP's words:
  - *Zero*: a root;
  - *Sign reversal*: the two sides cross without meeting (a pole or a jump, like 1/X at 0);
  - *Extremum*: the closest the sides get, not equal (X²+1 at 0);
  - *No solution found*.
- **Systems**: with several checked equations, mark as many unknowns as equations ("unknown" or
  a tap on the box; not needed when the equations use exactly that many variables) and Solve
  solves them together.

The angle mode applies. The method (`src/solver.rs`): damped Newton from the guess with a numeric
derivative; as soon as two iterates have opposite signs, bisection mixed with secant steps
finishes inside that bracket, so it cannot diverge; when Newton stalls, an outward search from
the guess (steps growing ×1.5 up to about 10¹² times its size) looks for a sign change. Answers
are rounded to fewer digits when that is at least as good (30, not 30.000000000000004). Systems
use Newton with a numeric Jacobian, damped, falling back to Levenberg-Marquardt steps where the
Jacobian is singular. Limits: one root per Solve (the guess picks which); a double root without
a sign change (X² = 0) is found only to about half the digits; a system reports only "Zero" or
"No solution found".

**Linear system** (HP Linear Solver): 2×2 or 3×3 soft keys, "size" up to 6×6. A grid of the
coefficients and the constants (`=` column); each cell takes an expression (`sqrt(2)`, `A+1`).
Enter edits a cell and moves on to the next one. The solution shows under the grid as you type
(Gaussian elimination with partial pivoting), or "No solution" / "Infinitely many solutions".

## Stats

HP's Statistics 1Var and 2Var apps in one. **Shift+Symb** (or the `2Var` / `1Var` soft key)
switches the mode; each mode keeps its own data. The three view keys work as on HP OS.

- **Num** — the data: ten columns, D1…D9, D0 in 1Var and C1…C9, C0 in 2Var. Type a number or an
  expression (`2*pi`, `A+1`, worked out with the angle mode and the Home variables): Enter stores
  it and moves down. Enter on a cell edits it, arrows move, Backspace deletes the cell, Shift+Esc
  clears the column. Soft keys: `edit`, `ins` / `del` a row (every column, so pairs stay
  together), `stats`, `>Data` (sort the column, clear, save as `/home/user/stats-1var.csv` or
  `stats-2var.csv`, load any `.csv` of `/home/user`).
- **stats** — the results, one column per analysis that is on. 1Var: n, min, Q1, median, Q3,
  max, Σx, Σx², mean, sample and population standard deviations and variances. 2Var: n, means,
  Σx, Σy, Σx², Σy², Σxy, sample standard deviations, sample and population covariance,
  correlation r, R² of the fit, and the fitted equation. ↑↓ scroll, Enter or Esc closes.
- **Symb** — five analyses. 1Var: H1…H5, a data column, an optional frequency column (whole
  numbers ≥ 0) and a histogram or a box plot. 2Var: S1…S5, an x column, a y column and a fit:
  linear, logarithmic, exponential (b·e^(m·x)), power, exponent (b·m^x), inverse, quadratic,
  cubic; the fitted equation shows once there is data. Enter edits one, `on/off` includes it in
  the results and the plot.
- **Plot** — full screen (Menu for the soft keys): histograms and box plots, or the points and
  the fitted curves. Enter traces (←→ along the bins, the box's five numbers or the points, ↑↓
  between analyses); arrows pan; + and − zoom; a finger drags; a pinch zooms x when the fingers
  are side by side, y when one is above the other, else both. The plot fits itself to the data
  whenever the data changes; **Shift+Plot** sets the window and the histogram's bar width and
  start by hand, `auto` fits again.

Methods: Q1 and Q3 are the medians of the lower and upper halves, the median left out of both
when the count is odd — the HP Prime's (and TI-84's) method. R² is r² of the transformed data for
the fits made linear by a change of variable and 1 − SSres/SStot for the polynomial ones. The
code and its tests are in `payloads/linux-calc/apps/stats/src/stats.rs`.

Not yet: the logistic and trigonometric fits, outliers on box plots, and the Prime's
Make/Size column tools.

## Sheet (a spreadsheet)

An original spreadsheet (`payloads/linux-calc/apps/sheet`), on the D cell of the home screen:
26 columns (A–Z) by 999 rows, compact cells, column letters over the grid and row numbers
beside it. The line under the grid names the cell (or the selection) and shows what it holds as
typed, with a formula's value on the right.

- **Moving and typing**: arrows move. Typing starts a new value in the cell (the keys type as
  in every text entry: Shift `=`, Alpha letters); **Enter** stores it and goes down, ↑↓ store and
  move, **Esc** cancels. Enter on a cell edits what it holds. **Backspace** empties the
  selection. A tap chooses a cell, a second tap edits it; a tap on a column letter or a row
  number selects the column or the row (as far as the sheet is filled).
- **What a cell holds**: a number (`12.5`, `1E-3`); a formula, `=` first; a calculation typed
  without `=` (`2pi`, `A1*2`, `sqrt(2)`) becomes a formula; a text (`Mass`, `Total:`, or
  anything after a `"`).
- **Formulas**: Calc's spelling and functions (`sin` in the angle mode, `2pi`, `5E-3`, implicit
  multiplication, the Home variables `A`–`Z` except E T X Y), cell references `B3`, absolute
  `$B$3` `$B3` `B$3`, ranges `A1:C5`, comparisons `= <> < > <= >=` (1 or 0), `&` joins texts.
  Functions: `SUM`, `AVERAGE` (or `MEAN`), `MIN`, `MAX`, `COUNT` (numbers), `COUNTA` (filled
  cells), `PRODUCT`, `MEDIAN`, `STDEV` and `VAR` (sample), `IF(test, then, else)`, `AND`, `OR`,
  `NOT`, `ROUND(x, decimals)`, `MOD`, `POWER`, `PI()`, and every one-argument function of Calc.
  Ranges skip texts and empty cells; an empty cell alone is 0. Items of the shared lists and
  matrices: `L1(2)`, `M1(1,2)` (a bare `L1` or `M1` is the cell).
- **Pointing**: while typing a formula, an arrow after an operator, a bracket or a comma points
  at a cell and writes its name (outlined on the grid); more arrows move it, **Shift+arrow**
  makes it a range (`A1:A5`) that the arrows alone then grow (**Esc** stops; a second Esc
  cancels the typing); the bracket key steps over the `)`, typing goes on. While typing,
  the soft keys are **fn** (the functions, and `$` `"`), **:**, **$**, **cancel** and **ok**.
- **Recalculation**: a change works out again only what depends on it, in order (each formula
  knows the cells it reads). A cell that depends on itself, directly or through others, shows
  `#CYCLE!`. Errors show in the cell, in the accent colour: `#DIV/0!`, `#REF!` (a cell deleted or
  off the sheet), `#NAME?` (unknown name, Home variable not set), `#VALUE!` (text in arithmetic,
  a range where one number goes), `#NUM!` (no real result), `#SYNTAX!`, `#N/A` (no such list
  item); the help line says what the cursor's error means. A formula that cannot be read stays
  open, the cursor where it goes wrong. Formulas that read Home variables, lists or matrices
  follow them when another app changes them; all of it follows the angle mode.
- **Selection**: **Shift+arrow** starts it from the cursor cell; then, Shift lasting one key,
  **the arrows alone grow it** (Shift+→, →, → selects four cells; `sel` shows on the line
  under the grid). **Esc** ends it back to one cell, **Enter** ends it and keeps the range;
  typing in a cell, or a command on the range (copy, cut, paste, Backspace, the menus, a
  chart), ends it too, the range staying selected for the next command. The help line sums it
  up: `n 5  sum 55  mean 11`. **Shift+View** copies it, **Shift+Help** cuts it; **Shift+Menu**
  (or **cells** > Paste) puts it at the cursor (copied formulas move their references, `$`
  parts stay; cut ones keep them). The clipboard is the system one
  ([above](#cut-copy-and-paste-shifthelp-shiftview-shiftmenu)): other apps get the values as
  text (tab-separated rows), and text copied elsewhere is typed in from the cursor.
- **Pasting over a range**: with several cells selected, one cell copied (or one value from
  another app, Calc's `6*7`) goes into **every** selected cell, worked out once. A copied
  formula moves its references for each cell as fill does (`=A1*$B$1` into C2:C4 gives
  `=A2*$B$1`, `=A3*$B$1`...); text from elsewhere is the same in each. A copied block (or
  tab-separated text) tiles a range that is a whole number of blocks (two cells into four:
  1 2 1 2), else goes once at the range's top-left. A cut is pasted once at the top-left (it
  moves).
- **cells**: fill down (the first row of the selection into the rows under it; one cell: the
  one above into it), fill right, copy, cut, paste, clear, insert rows above or columns left of
  the selection (as many as selected), delete them, select the column or the row. Inserting and
  deleting move the references of every formula; one to a deleted cell becomes `#REF!`, a range
  partly deleted shrinks.
- **format**: Auto (the Number Format setting), Fixed 0–3, Scientific 2 and 4, Percent 0 and 1,
  for the selection; wider and narrower column (22 to 140 pixels). A number that does not fit
  shows with fewer decimals (Auto) or as `###`.
- **data** (between apps): the selection (one cell: its column's numbers) to a list L0–L9,
  texts left out; a range of numbers to a matrix M0–M9; a list down from the cursor, or a
  matrix, into the cells; save the values as `/home/user/sheet.csv`; clear the whole sheet.
  Calc and the CAS then use the list (`sum(L1)`, `mean(L1)`), Stats loads it into a column, the
  Matrices app edits it.
- **chart** (or the **Plot** key): the selection, or the cursor's column, full screen. One
  column is y against 1, 2, 3...; with more, the first column is x and the others are series (up
  to six, each its colour, named by a first row of texts). Soft keys (Menu shows them):
  **points** / **lines** / **bars** (cycles), **auto** (fit the data), **trace**, the zoom axes
  (as in Graph), **hide**, **cells** (back; Esc or Num too). Enter traces (←→ along a series, ↑↓
  to the next one at the nearest x, the readout at the bottom), arrows pan, + and − zoom, a
  finger drags, a pinch zooms as in Graph.
- **The file**: the sheet is written to `/home/user/sheets/main.sheet` after every change (what
  each cell holds as typed, the formats and the widths) and read back when the app starts; it
  stays in the background with its cursor while other apps are used. **Shift+Esc** empties it.
- **Exam mode**: like Stats and Matrices, the Sheet is not blocked by an exam; its file is in
  the home folder, so an exam that hides or erases files hides or erases it, the copy kept in
  the background is dropped, and the lists and matrices it fills are hidden with the Home
  variables.

Not yet: text overflowing into empty neighbours, sorting, several sheets, a shared clipboard
with the other apps (the hooks are there: `SheetApp::selection_text`, `paste_text`, and the
`Selection` type in `cell.rs`).
