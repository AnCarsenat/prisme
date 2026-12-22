# The apps

What the calculator apps do and how to drive them. Each app keeps its data while it sits in the
background (`ps` and `kill` in the Shell show and free them).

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
  between analyses); arrows pan; + and − zoom; a finger drags. The plot fits itself to the data
  whenever the data changes; **Shift+Plot** sets the window and the histogram's bar width and
  start by hand, `auto` fits again.

Methods: Q1 and Q3 are the medians of the lower and upper halves, the median left out of both
when the count is odd — the HP Prime's (and TI-84's) method. R² is r² of the transformed data for
the fits made linear by a change of variable and 1 − SSres/SStot for the polynomial ones. The
code and its tests are in `payloads/linux-calc/apps/stats/src/stats.rs`.

Not yet: the logistic and trigonometric fits, outliers on box plots, and the Prime's
Make/Size column tools.
