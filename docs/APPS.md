# The apps

What the built-in apps do, one section each. For writing your own, see [SDK.md](SDK.md).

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
- **Exam mode** treats them like the Home variables: an exam that hides or erases files, or
  blocks Calc, hides them (and gives them back at the end) or erases them.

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
