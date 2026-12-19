---
title: Byte order and checks (TO_BIG_ENDIAN, IS_VALID, ASSERT)
category: functions
keys: TO_BIG_ENDIAN, TO_LITTLE_ENDIAN, FROM_BIG_ENDIAN, FROM_LITTLE_ENDIAN, IS_VALID, IS_VALID_BCD, ASSERT
---
Devices on a bus do not all store numbers in the same byte order, and a calculation can give a value that is not a number. These functions turn the bytes round and check values.

## Byte order

- `TO_BIG_ENDIAN(x)` gives `x` with its most significant byte first, as Modbus and most networks send it; `FROM_BIG_ENDIAN(x)` reads such a value back.
- `TO_LITTLE_ENDIAN(x)` and `FROM_LITTLE_ENDIAN(x)` do the same with the least significant byte first.
- They work on every integer, bit and floating-point type and give the same type back.

## Checks

- `IS_VALID(x)` is FALSE for a `REAL` or `LREAL` that is not a number (NaN) or is infinite, for example after a division by zero.
- `IS_VALID_BCD(x)` is FALSE when a digit of the bit string is over 9.
- `ASSERT(condition)` gives the condition. When it does not hold, the runtime writes it to its log, once for each place in the program; the program runs on.

## Example

{{example BYTE_ORDER}}

## Notes

- These functions come with the Procerion Runtime (v0.32.1 or later); a build for OpenPLC does not have them.
