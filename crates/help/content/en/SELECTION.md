---
title: Selection and limits (LIMIT, MAX, SEL …)
category: functions
keys: SEL, MAX, MIN, LIMIT, MUX
---
The selection functions choose between values: the largest or smallest, a value held within limits, or one of several values picked by a condition or a number.

## Functions

- `MAX(a, b, …)` / `MIN(a, b, …)`: the largest / smallest value.
- `LIMIT(Min, Value, Max)`: the value, but never below `Min` or above `Max`.
- `SEL(G, A, B)`: `A` when `G` is FALSE, `B` when `G` is TRUE.
- `MUX(K, A, B, C, …)`: value number `K`, counted from 0.

## Example

{{example SELECTION}}

## Notes

- `LIMIT` is the usual way to keep a setpoint inside a safe range.
- Note the order in `SEL`: the FALSE value comes first.
