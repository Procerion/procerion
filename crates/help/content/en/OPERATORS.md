---
title: Operators (AND, OR, comparison …)
category: functions
keys: AND, OR, XOR, NOT, MOD, ADD, SUB, MUL, DIV, EQ, NE, LT, LE, GT, GE
---
Operators combine values in expressions: logic with `AND`, `OR`, `XOR` and `NOT`, comparison with `=`, `<>`, `<`, `>`, `<=` and `>=`, and calculation with `+`, `-`, `*`, `/` and `MOD`.

## Precedence (highest first)

- Parentheses `( )`
- `NOT`, sign `-`
- `*`, `/`, `MOD`
- `+`, `-`
- `<`, `>`, `<=`, `>=`
- `=`, `<>`
- `AND` (also written `&`)
- `XOR`
- `OR`

In FBD and Ladder the operators are blocks: `ADD`, `SUB`, `MUL`, `DIV`, `MOD`, and for comparison `EQ` (=), `NE` (<>), `LT` (<), `LE` (<=), `GT` (>) and `GE` (>=).

## Example

{{example OPERATORS}}

## Notes

- Use parentheses when you mix `AND` and `OR`; it makes the intention clear.
- `=` compares and `:=` assigns. `IF A = B THEN` tests, `A := B;` copies.
- On `WORD` and `BYTE` the logic operators work bit by bit, see [[BITS]].
