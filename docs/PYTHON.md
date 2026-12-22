# Python on Pr1sme

Python runs in the Python app, or in the Shell with `python`, `python FILE` and `python -c CODE`.
Scripts live in `/home/user/programs`. `from math import *` is already done.

## The `prisme` module

`import prisme` (or `from prisme import *`) gives a script the rest of the calculator.

| | |
|---|---|
| `cas(expr)` | Runs a CAS command and returns its exact answer as text: `cas("factor(x^2-1)")` is `"(x-1)*(x+1)"` |
| `cas(expr, approx=True)` | The same with decimal answers: `float(cas("int(x,x,0,3)", approx=True))` is `4.5` |
| `calc(expr)` | Computes as Calc does and returns a number at full precision: `calc("2A+1")` |
| `vars["A"]` | The Home variables, shared with Calc: read, set (`vars["A"] = 5`), delete, `"A" in vars`, loop over the names |
| `angle()` | `"deg"` or `"rad"`: the setting `cas` and `calc` follow |

- What the calculator refuses (a syntax error, a division by zero) raises `ValueError`; a Home
  variable that is not set raises `KeyError`. Home variables are A to Z except E, T, X and Y.
- CAS variables are shared with the CAS app: after `cas("f(x):=x^2")`, `f(3)` works there.
- A run is stopped after 10 s. Time spent in `cas` and `calc` does not count, up to a minute in all.
- In exam mode, `cas` is refused whenever the CAS app is blocked.

```python
from prisme import *

# Solve with the CAS, keep the answer for Calc.
r = float(cas("fsolve(x^3-x-1,x,1)", approx=True))
vars["R"] = r
print("root", r)
```

## In the Toolbox

In the Python app, and in the Shell at the `>>>` prompt, the Toolbox key shows two more tabs:

- **Import**: the modules this Python has. Picking one types `import random`.
- **Module**: once something is imported, what each module holds (`random` > `randint()` types
  `random.randint()`), and under **Defined here** your own functions and variables, with what you
  imported by name.

Both are read from the running session, so they show what the interpreter really has.

## Not there yet

Drawing, reading keys, `input()` and menus. The module is tested with CPython; it is written to
run on MicroPython too, but has not been tried on it yet.
