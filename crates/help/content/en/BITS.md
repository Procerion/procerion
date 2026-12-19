---
title: Bit shift (SHL, SHR, ROL, ROR)
category: functions
keys: SHL, SHR, ROL, ROR
---
The shift functions move the bits in a `BYTE`, `WORD`, `DWORD` or `LWORD`. `SHL` and `SHR` shift and fill with zeros, `ROL` and `ROR` rotate so the bits that fall out come back on the other side.

## Functions

- `SHL(Value, N)`: shift N bits to the left.
- `SHR(Value, N)`: shift N bits to the right.
- `ROL(Value, N)` / `ROR(Value, N)`: rotate N bits to the left / right.

## Example

{{example BITS}}

## Notes

- Together with `AND`, `OR` and `XOR` ([[OPERATORS]]) they pick out and set single bits in status words from devices.
- Use `16#` for hexadecimal literals, for example `16#00F0`.
