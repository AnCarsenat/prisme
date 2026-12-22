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
