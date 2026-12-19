---
title: Elementary data types
category: declarations
keys: BOOL, BYTE, WORD, DWORD, LWORD, SINT, INT, DINT, LINT, USINT, UINT, UDINT, ULINT, REAL, LREAL, TIME, DATE, TIME_OF_DAY, TOD, DATE_AND_TIME, DT, STRING, WSTRING, TRUE, FALSE
---
The elementary types are the building blocks of every declaration: truth values, whole numbers, decimal numbers, times and text.

## Types

- `BOOL`: `TRUE` or `FALSE`.
- `BYTE`, `WORD`, `DWORD`, `LWORD`: bit patterns of 8, 16, 32 and 64 bits, for example `16#00FF`.
- `SINT`, `INT`, `DINT`, `LINT`: signed whole numbers of 8, 16, 32 and 64 bits (`INT` is -32768 to 32767).
- `USINT`, `UINT`, `UDINT`, `ULINT`: unsigned whole numbers.
- `REAL`, `LREAL`: decimal numbers, 32 and 64 bits, for example `21.5`.
- `TIME`: a duration, for example `T#500MS`, `T#2S`, `T#1H30M`.
- `DATE`, `TIME_OF_DAY`, `DATE_AND_TIME`: calendar values, for example `D#2026-11-23`.
- `STRING`: text in single quotes, for example `'Pump 1'`.

## Example

{{example DATATYPES}}

## Notes

- Types are not mixed automatically. Convert with functions such as `INT_TO_REAL`, `REAL_TO_INT` and `INT_TO_DINT`.
- Which types a target supports is shown when the program is built.
