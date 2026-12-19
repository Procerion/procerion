---
title: Type conversion (INT_TO_REAL …)
category: functions
keys: *_TO_*, TRUNC, TRUNC_*
---
Conversion functions change a value from one data type to another. Their names follow the pattern `SOURCE_TO_TARGET`, for example `INT_TO_REAL` or `REAL_TO_INT`.

## Syntax

```
Target := SOURCE_TO_TARGET(Value);
```

## Example

{{example CONVERSION}}

## Notes

- Types are never mixed automatically, so an `INT` and a `REAL` cannot be added before one of them is converted.
- `REAL_TO_INT` rounds to the nearest whole number. `TRUNC` cuts off the decimals instead.
- `TRUNC_INT(x)`, `TRUNC_DINT(x)` and the other `TRUNC_` functions cut off the decimals and give that integer type (Procerion Runtime v0.32.1 or later).
- A value that does not fit the target type (for example 40000 into an `INT`) gives a wrong result. Choose a larger type such as `DINT`.
- The types are described under [[DATATYPES]].
