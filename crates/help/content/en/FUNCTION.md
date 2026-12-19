---
title: FUNCTION
category: pou
keys: FUNCTION, END_FUNCTION, RETURN
---
A function calculates a result from its inputs and has no memory: the same inputs always give the same result. Use it for calculations such as scaling, limits and conversions.

## Syntax

```
FUNCTION Name : ResultType
VAR_INPUT
    Input : Type;
END_VAR
    Name := Expression;
END_FUNCTION
```

The result is assigned to the function's own name. `RETURN` ends the function early.

## Example

{{example FUNCTION}}

Call it in an expression: `Value := Scale(Raw := Input, RawMax := 32767, Low := 0.0, High := 100.0);`

## Notes

- A function has no instance and cannot keep values between calls. Use a [[FUNCTION_BLOCK]] when it must remember something (timers, edges, states).
- Insert the example as its own object (or after `END_PROGRAM`), not inside a program.
