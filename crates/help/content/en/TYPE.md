---
title: TYPE (structures and enumerations)
category: declarations
keys: TYPE, END_TYPE, STRUCT, END_STRUCT
---
`TYPE` defines your own data types: enumerations with named values and structures that group several variables into one.

## Syntax

```
TYPE
    E_Name : (Value1, Value2, Value3);
    ST_Name : STRUCT
        Member : Type;
    END_STRUCT;
END_TYPE
```

## Example

{{example TYPE}}

## Notes

- Members of a structure are read and written with a dot: `Pump.Speed := 50.0;`.
- Enumerations make [[CASE]] statements easy to read.
- The type definitions go before the programs that use them, or in their own object.
- A structure can give each member its place, for a telegram or a communication buffer: `Head AT %B0 : INT;`. A variable of the type at a byte address then has each member at that address plus its own (Procerion runtime; in VAR of a PROGRAM or in VAR_GLOBAL). %W, %D and %L count 2, 4 and 8 bytes, and a member must start at a whole number of its own size.

  ```
  TYPE Telegram : STRUCT
      Head AT %B0 : INT;
      Ready AT %X2.1 : BOOL;
      Value AT %D1 : DINT;
  END_STRUCT; END_TYPE

  Rx AT %IB8 : Telegram;      (* Head %IW4, Ready %IX10.1, Value %ID3 *)
  ```
