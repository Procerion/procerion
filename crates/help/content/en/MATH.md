---
title: Arithmetic functions (ABS, SQRT …)
category: functions
keys: ABS, SQRT, LN, LOG, EXP, EXPT, SIN, COS, TAN, ASIN, ACOS, ATAN
---
The arithmetic functions calculate absolute values, roots, powers, logarithms and angles. Besides them, the operators `+`, `-`, `*`, `/` and `MOD` are used in expressions.

## Functions

- `ABS(x)`: absolute value (without sign).
- `SQRT(x)`: square root.
- `EXPT(x, y)`: x to the power of y.
- `LN(x)`, `LOG(x)`, `EXP(x)`: natural logarithm, base-10 logarithm and e to the power of x.
- `SIN`, `COS`, `TAN`, `ASIN`, `ACOS`, `ATAN`: angles in radians.

## Example

{{example MATH}}

## Notes

- `SQRT`, `LN` and the angle functions work on `REAL`/`LREAL`. Convert integers first, see [[CONVERSION]].
- An integer division by zero is a fault: on the Procerion runtime the program stops with the outputs off and the state ERROR. Test the divisor with [[IF]] first. A `REAL` divided by zero gives infinity or NaN, see `IS_VALID` in [[BYTE_ORDER]].
- `MOD` gives the remainder of an integer division, see [[OPERATORS]]. `x MOD 0` is 0, as the standard defines it, and `MOD` also works on `REAL`.
