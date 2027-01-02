# Python on Pr1sme

Python runs in the Python app, or in the Shell with `python`, `python FILE` and `python -c CODE`.
Scripts live in `/home/user/programs`. `from math import *` is already done.

## The Program app

The easy way to write programs, as HP OS's Program Catalog:

1. **new**, type a name (letters are on, as for any name), Enter, then pick what to start from:
   Empty, Function, Ask and answer, Table of values, CAS, Drawing, Game (keys).
2. Write it. **snip** inserts `if/else`, loops, `def`, `try`, `input`...; the Toolbox has the
   language, the maths and the modules. The editor helps as an IDE does (below).
3. **run** saves and runs it in a fresh session, with the screen, the keys and `input()`. On
   stops it.
4. If it fails, **fix** opens the editor on the line of the error, marked. After a run, the
   `>>>` prompt below its output sees its variables.

Esc or **close** saves and goes back to the catalog, which also lists programs made in the Shell
or the Editor. Programs are blocked in exam mode whenever Python is.

### Writing code

- **Colours**: keywords and `@export` in the accent colour, strings and numbers in green, built-in
  functions and the names `def` and `class` define in blue, comments grey. Calm in the light and
  the dark theme alike.
- **Completion**: after two letters, the names that match pop up under the line (above it near the
  bottom of the screen): keywords, built-ins, the `math` names, what the program defines
  (functions with their arguments, variables, imports) and, after `prisme.`, `math.`, `random.`
  or `time.` (or the name you imported one as), what that module has. ↑↓ choose, → completes
  (a function gets its brackets, the cursor between them), Esc hides the list for that word.
- **Arguments**: inside a call's brackets a slim box over the line shows the function's
  arguments, the one being typed in the accent colour: `circle(x, y, r, color='black', fill=False)`.
- **Typing**: brackets and quotes close themselves, and typing the closing one steps over it.
  When a `(` is left open (`print(x` after deleting its `)`), the bracket key closes it
  ([the bracket key](APPS.md#typing-shift-and-alpha)).
  Enter keeps the indentation, one level more after a `:`, one less after `return`, `pass`,
  `break`, `continue` or `raise`. Backspace in the indentation removes a level (4 spaces), and
  between an empty pair both halves.
- **check** compiles the program without running it: a syntax error is reported with its line,
  and the editor goes there.
- **undo** takes back the last change (a word typed is one step; 100 steps are kept). **more**,
  or the Menu key, has redo, find (case does not count; Enter on the same text finds the next
  one), find next, go to line, comment or uncomment the line, duplicate it, move it up or down,
  delete it, and save.

### Calling a program from Calc and the CAS

As on HP OS, a program's exported functions work in Home and the CAS by name. Export one by
writing `@export` just above its `def` (HP's `EXPORT`); the others stay private to the program.
`export` needs no import (`@prisme.export` works too):

```python
# geo.py
@export
def area(r):
    return pi*r**2

def helper(x):      # private: only geo.py uses it
    return x + 1
```

Only top-level functions can be exported, and not names starting with `_`. Then `area(2)` in Calc gives `12.5663706144`, and so do `2area(A+1)`, `area(2)=>B`, `area(1)`
Enter in RPN, or `area(area(1))`. The Toolbox lists them under **Program**, and autocompletion
offers them as their name is typed: `ar` shows `area(r)` with `area(r)  from geo.py` on the help
line, **Right** types `area()` with the cursor inside, and the argument hint (`area(r): from
geo.py`) shows in the brackets. A built-in name comes first where the order ties.

- Calc evaluates the arguments to numbers, then Python runs the program in a fresh session (its
  top-level code too, except under `if __name__ == "__main__":`) and calls the function. Whole
  numbers go as `int`, so `range(n)` works. Inside a calculation the answer must be a number
  (`int`, `float`, `bool`); anything else is an error: `name returned str, not a number`. A
  call alone on the line may answer more ([Tools](#tools-custom-functions-in-calc-and-the-cas)).
  The 10 s limit applies.
- In the CAS the arguments are evaluated by the CAS, approximately, and must come out as numbers
  (`area(a+1)` once `a:=2`); `area(x)` is an error, the CAS cannot pass Python a symbol. The
  number then goes into the command in place of the call: `factor(x^2-area(1))`.
- Built-in names win: a program's `sin` does not replace Calc's, nor a CAS command (any in the
  catalog) or a function defined in the CAS (`f(x):=...`) the CAS's.
- Each call reads the program again, so an edit in the Program app counts at once. A function
  defined in two programs is taken from the first file, A to Z. The screen, keys and `input()` are
  for the Python app; `prisme.cas`, `prisme.calc`, the Home variables, the lists and the
  matrices work.
- Autocompletion reads the programs when a name starts being typed, when the cursor goes into
  the brackets of a name it does not know, and when the Toolbox opens: once a name, not at every
  key (a scan of 20 programs, 800 functions, takes about 2 ms on a PC). A function written
  while a name is being typed shows from the next name on.
- Exam mode: when it blocks Python, calls are refused (`programs are not available in exam
  mode`), the Program tab is hidden and autocompletion offers no program function.

### Tools: custom functions in Calc and the CAS

A **tool** is an exported function made to be used from Calc and the CAS: there is no other
convention to learn, any `@export` function in `/home/user/programs` is one. What makes it a
good tool is shown where it is used:

- **Its docstring**: the first line of a docstring on the line after the `def` shows with it,
  on the help line of autocompletion and in the Toolbox's **Program** tab (cut at 60
  characters): `area(r)  Area of a disc. (geo.py)`. Without one: `from geo.py`, as before.
- **Its answer**: called alone on the line (`squares(4)` Enter), a tool may answer more than a
  number:

| It returns | Calc shows | The CAS |
|---|---|---|
| a number (`int`, `float`, `bool`) | the number, as `Ans` | the number |
| a list or tuple of numbers | `[1, 4, 9, 16]` | a list, `[1,4,9,16]`, as the CAS shows it |
| a list of rows of numbers | `[[1, 2], [3, 4]]` | a matrix |
| a `str` | the text (new lines as spaces) | the text |
| `prisme.graph("x^2", ...)` | `→ Graph: x^2 added (F3)`, and Graph opens on its plot | the same |

  Inside a calculation Calc still needs a number (`squares(4)+1` is an error); the CAS takes
  lists and matrices inside its commands too (`mean(squares(4))`), and a text as a string.
- **`prisme.graph(eq, ...)`** gives what `graph(...)` does in Calc ([APPS.md](APPS.md#calc-and-cas-app-commands)):
  each equation a `str` as typed in Graph's Symb view. Returned by a tool, it adds them to
  Graph and opens its plot; anywhere else it is a value like any other (it prints as
  `graph('x^2')`), and does nothing. The Python app's own drawing (`clear`, `line`, `show`...)
  stays for the Python app: a tool called from Calc does not draw.
- Exam mode: tools are programs, blocked with Python (hidden from the Toolbox and
  autocompletion, refused when called).

```python
# tools.py
import prisme

@export
def tangent(a):
    """Plot x^2 and its tangent at x = a."""
    return prisme.graph("x^2", "%g*(x-%g)+%g" % (2 * a, a, a * a))

@export
def squares(n):
    """The first n squares."""
    return [k * k for k in range(1, n + 1)]
```

`tangent(1)` in Calc opens Graph with the parabola and its tangent; `squares(5)` shows
`[1, 4, 9, 16, 25]`, and `stats(squares(5))` or `sheet(squares(5))` send that list to Stats
or Sheet, in Calc and the CAS alike.

## The `prisme` module

`import prisme` (or `from prisme import *`) gives a script the rest of the calculator.

| | |
|---|---|
| `cas(expr)` | Runs a CAS command and returns its exact answer as text: `cas("factor(x^2-1)")` is `"(x-1)*(x+1)"` |
| `cas(expr, approx=True)` | The same with decimal answers: `float(cas("int(x,x,0,3)", approx=True))` is `4.5` |
| `calc(expr)` | Computes as Calc does and returns a number at full precision: `calc("2A+1")` |
| `vars["A"]` | The Home variables, shared with Calc: read, set (`vars["A"] = 5`), delete, `"A" in vars`, loop over the names |
| `lists["L1"]` | The lists L0 to L9 of the Matrices app, as Python lists of numbers: read, set from any numbers (`lists["L2"] = [1, 2.5]`, a `range`, a generator), delete, `"L1" in lists`, loop over the names |
| `matrices["M1"]` | The matrices M0 to M9, as lists of rows: `matrices["M1"] = [[1, 2], [3, 4]]`; the same as `lists` |
| `angle()` | `"deg"` or `"rad"`: the setting `cas` and `calc` follow |
| `graph(eq, ...)` | Equations for Graph, as `str`: returned by a tool called from Calc or the CAS, they go to Graph and open its plot ([Tools](#tools-custom-functions-in-calc-and-the-cas)) |


- What the calculator refuses (a syntax error, a division by zero) raises `ValueError`; a Home
  variable that is not set raises `KeyError`. Home variables are A to Z except E, T, X and Y.
- Lists and matrices: an empty one is not set (`KeyError`), and storing an empty one (`[]`)
  deletes it. Another name than L0-L9 or M0-M9, a `nan`, an infinity, a complex number, rows of
  different lengths or more than 10000 values raise `ValueError`. The values are `float`s, read
  again on each use: change a copy, then store it back (`l = lists["L1"]; l.append(5);
  lists["L1"] = l`).
- CAS variables are shared with the CAS app: after `cas("f(x):=x^2")`, `f(3)` works there.
- In the Shell a run is stopped after 10 s. Time spent in `cas` and `calc` does not count, up to a
  minute in all. In the Python app there is no limit: On stops a script.
- In exam mode, `cas` is refused whenever the CAS app is blocked. When an exam hides or
  erases the Home variables, the lists and the matrices, scripts see none of them either.

```python
from prisme import *

# Solve with the CAS, keep the answer for Calc.
r = float(cas("fsolve(x^3-x-1,x,1)", approx=True))
vars["R"] = r
print("root", r)
```

```python
from prisme import *

# L1 from the Matrices app: its mean, the gaps to it in L2, and a Vandermonde matrix in M1.
data = lists["L1"]
m = sum(data) / len(data)
print("mean", m)
lists["L2"] = [x - m for x in data]
matrices["M1"] = [[1, x, x * x] for x in data]
```

## Files

Scripts use the same files as the apps (Files, Editor, Shell, Program), with the same paths:

```python
with open("/home/user/programs/data.txt", "w") as f:   # Files and the Editor show it
    f.write("1,2,3\n")
print(open("notes.txt").read())                        # relative to /home/user
```

- A script starts in **`/home/user`** (`os.getcwd()`); relative paths are from there, and
  `os.chdir` moves around inside it.
- `open`, `io.open` and the `os` functions that take paths work: `listdir`, `ilistdir`
  (MicroPython), `stat`, `mkdir`, `rmdir`, `remove`, `rename`, `chdir`, `getcwd`, and on
  CPython also `os.path`, `os.walk`, `os.scandir`, `glob`, `shutil`, `pathlib`.
- **Only `/home/user`**: any other path (`/etc/hostname`, `/tmp`, a `..` that climbs out) is
  refused with `[Errno 13]` (`OSError` on MicroPython, `PermissionError` on CPython). So are
  symbolic and hard links, `os.system`, `mount` and `os.VfsPosix`.
- In exam mode with *Hide*, the home folder is the exam's empty one and your own files are out
  of reach until the exam ends; with *Erase* they are gone. If they cannot be set aside or
  erased (a failing disk), exam mode does not start: a script never sees them during an exam.
  When the exam blocks Python, no script runs at all.
- The simulator keeps its files in `~/.local/share/pr1sme-sim` (`--mem`: in memory, and scripts
  then see the real folder they start in, as before).

What is guaranteed: on Linux with Landlock (the calculator's kernel, and most desktop
distributions), the kernel itself refuses a script any file outside the home folder, whatever
the code does (a wrapped function, a module the driver missed, a program it starts). Without
Landlock, the refusals above come from the driver only, which a determined script can go round;
so Python is then refused whenever an exam is hiding files. The interpreter's own files
(`/usr`, `/lib`...) stay readable, not writable.

## The screen, the keys, the clock (Python app)

A script runs in the background: what it prints shows as it prints, and **On** (or the **stop**
soft key) stops it, with no time limit. Its variables go with it when it is stopped. While it draws, the
soft keys are hidden: Shift+Menu shows them numbered, then 6 (or Enter) stops it. A script
reading keys sees that Shift, but not the Menu or the number.

| | |
|---|---|
| `clear(color="white")` | Starts a new picture, all one colour |
| `pixel(x, y, color)`, `line(x0, y0, x1, y1, color)` | |
| `rect(x, y, w, h, color, fill=False)`, `circle(x, y, r, color, fill=False)` | |
| `text(s, x, y, color)` | In Prisme Sans; `(x, y)` is the top left of the text |
| `show()` | Puts what was drawn on the screen, all at once |
| `WIDTH`, `HEIGHT` | 320 × 226: the screen under the top bar, `(0, 0)` at the top left |
| `key()` | The next key pressed, or `None`: `"up"`, `"enter"`, `"esc"`, `"7"`, `"plus"`... |
| `wait_key()` | Waits for a key and returns it |
| `is_down(name)` | The key is held down now (for games) |
| `touch()` | `(x, y)` where the screen is touched, or `None` |
| `monotonic()`, `sleep(seconds)` | Seconds that only go forward (for timing), and a pause |
| `input(prompt)` | Asks on the entry line, as in any Python |

- Colours are names (`"black"`, `"white"`, `"red"`, `"green"`, `"blue"`, `"yellow"`, `"orange"`,
  `"cyan"`, `"magenta"`, `"gray"`), `(r, g, b)` tuples, or `0xRRGGBB`.
- Drawing goes on the screen at `show()`, and also by itself at `key()`, `wait_key()`, `sleep()`,
  `input()` and when the script ends; so a frame appears whole, without flicker.
- Once a script has drawn, its picture replaces the console; when it ends the picture stays
  until a key.
- The top bar stays on screen, the exam badge with it. Exam mode that blocks Python stops a
  running script.
- In the Shell, `python` runs scripts to the end (10 s at most) and prints their output; the screen,
  the keys, `input()`, menus and forms need the Python app.

```python
from prisme import *

x = 160
while True:
    clear()
    circle(x, 113, 12, "red", fill=True)
    text("arrows move, Enter ends", 8, 8)
    k = wait_key()
    if k == "enter":
        break
    if k == "left":
        x -= 10
    if k == "right":
        x += 10
```

## Menus, forms and messages (Python app)

A script asks the user as the built-in apps do. The script waits until the user answers.

| | |
|---|---|
| `menu(title, items)` | A numbered pop-up list over the screen: ↑↓ and Enter, a tap, or the number (1-9, 0, then letters) picks. Returns the index picked (from 0), or `None` for Esc |
| `form(title, fields)` | An input form, as HP's `INPUT`: the title in the top bar, a field per `(label, default)` pair. Returns `{label: value}`, or `None` for Esc or **cancel** |
| `message(text)` | A message box; any key closes it. `\n` starts a new line |

- The default decides the field, and the value comes back of the same type: a number (`int`:
  whole numbers only, or `float`) is typed, and `pi/4` or `2*3` are worked out; a `bool` is a
  check box; a `str` is typed with letters on; a list of `str` is a choice (the first is chosen),
  and the value is the chosen `str`.
- In a form, ↑↓ choose a field, Enter (or **Edit**, **Choose**, a tap) changes it, typing a number
  starts on a number field, Shift+Esc puts every field back to its default, **OK** answers.
- The drawing shows first, so a menu or a message pops up over it; a form fills the screen.

```python
from prisme import *

shapes = ["circle", "square"]
i = menu("Draw", shapes)
if i is not None:
    r = form("Setup", [("Size", 40), ("Filled", True), ("Colour", ["red", "blue"])])
    if r:
        s = r["Size"]
        clear()
        if shapes[i] == "circle":
            circle(160, 113, s, r["Colour"], fill=r["Filled"])
        else:
            rect(160 - s, 113 - s, 2 * s, 2 * s, r["Colour"], fill=r["Filled"])
        message("%s, size %d" % (shapes[i], s))
```

## In the Toolbox

In the Python app, and in the Shell at the `>>>` prompt, the Toolbox key shows two more tabs:

- **Import**: the modules this Python has. Picking one types `import random`.
- **Module**: once something is imported, what each module holds (`random` > `randint()` types
  `random.randint()`), and under **Defined here** your own functions and variables, with what you
  imported by name.

Both are read from the running session, so they show what the interpreter really has.

## MicroPython and CPython

The calculator runs **MicroPython 1.29.0** (ADR-0015); the simulator on a desktop uses
`micropython` if it is installed, else `python3` (`PRISME_PYTHON` picks another). Everything on
this page works on both, and the tests run on both: CPython in the gauntlet, MicroPython with
`tools/micropython/test.sh` (`--arm`: the calculator's own build, under `qemu-arm`). What a
student may notice on the calculator:

- **Messages** are MicroPython's: `name 'x' isn't defined`, `divide by zero`. A missing indent
  is a `SyntaxError`, not an `IndentationError`. The line number is given either way.
- **Dicts** do not keep the order things were put in: `print(form(...))` and `{"b": 1, "a": 2}`
  print in MicroPython's own order. Reading `r["Size"]` is the same everywhere. `prisme.vars`,
  `lists` and `matrices` print in name order on both.
- **Fewer modules**: `math`, `cmath`, `random`, `time`, `collections`, `heapq`, `array`,
  `struct`, `json`, `re`, `os` and `sys` are there; `statistics`, `fractions`, `decimal`,
  `datetime`, `itertools`, `functools`, `bisect` and `string` are not. The Toolbox's **Import**
  tab lists what the running interpreter has.
- `time.monotonic()` is not in MicroPython's `time`; `prisme.monotonic()` works on both.
- Floats are 64-bit doubles on both, and print the same.

To build MicroPython yourself: `tools/micropython/build.sh` (this computer) or `--arm` (the
calculator), see `tools/README.md`.
