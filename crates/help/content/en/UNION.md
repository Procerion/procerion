---
title: UNION (shared storage)
category: declarations
keys: UNION, END_UNION
---
A `UNION` is a type whose members all share the same memory. The same bit pattern can be read as different types, for example two Modbus registers as a `REAL`.

## Syntax

```
TYPE U_Name : UNION
    Member1 : Type1;
    Member2 : Type2;
END_UNION; END_TYPE
```

## Example

{{example UNION}}

## Notes

- Every member starts at byte 0, and the type is as large as its largest member. The byte order is little-endian, as on the PLC: `Words[0]` is the lowest 16 bits of `Value`.
- A member is an elementary type (BOOL, integer, bit string, REAL/LREAL) or an `ARRAY` of one with fixed bounds. Strings, structures and function blocks cannot be members.
- One member may have an initial value, for example `Bits : DWORD := 16#3F800000;`.
- Read and write one element at a time: `Register.Words[1]`, not the whole array. Bit access such as `Register.Bits.%X3` and a union as an output (`=>`) give an error with its line.
- A union can stand in a structure, an array, a function block and in VAR_GLOBAL.
- UNION needs the Procerion runtime. OpenPLC builds with STruC++ 0.7.0, and Studio stops the build with an explanation. Watch shows the union as the bytes it is made of.
- See also [[TYPE]] and [[BYTE_ORDER]].
