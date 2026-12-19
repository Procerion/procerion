---
title: VAR sections
category: declarations
keys: VAR, VAR_INPUT, VAR_OUTPUT, VAR_IN_OUT, VAR_GLOBAL, VAR_EXTERNAL, VAR_TEMP, END_VAR, CONSTANT, RETAIN, PERSISTENT, AT, VAR_CONFIG, VAR_ACCESS
---
Variables are declared in sections between `VAR…` and `END_VAR`. The section decides who can read and write the variable.

## Syntax

```
VAR
    Name : Type;
    Name : Type := InitialValue;
    Input AT %IX0.0 : BOOL;
END_VAR
```

## Sections

- `VAR`: local variables. In programs and function blocks they keep their value between scans.
- `VAR_INPUT`: inputs, set by the caller.
- `VAR_OUTPUT`: outputs, read by the caller.
- `VAR_IN_OUT`: passed by reference; the block reads and changes the caller's variable.
- `VAR_TEMP`: temporary, starts again from the initial value on every call.
- `VAR_GLOBAL` / `VAR_EXTERNAL`: shared by the whole project.
- `VAR CONSTANT`: values that cannot be changed. `VAR RETAIN` and `VAR PERSISTENT`: the Procerion runtime keeps both through a restart, a download and an update, matched by path and type. Add object → Persistent Variables … gives a list `VAR_GLOBAL PERSISTENT RETAIN`. Reset RETAIN … in the Runtime card of the runtime connection gives a stopped program its initial values again, RETAIN and PERSISTENT too, and deletes the saved values (runtime v0.59.0). Such a list shows "Kept by the runtime" above the editor: every RETAIN and PERSISTENT variable the last build keeps, also in function block instances (their instance paths need not be in the list, as in CODESYS).

## Example

{{example VAR}}

## Notes

- `AT %IX`, `%QX`, `%IW`, `%QW` bind a variable to an input or output in the I/O mapping.
- `AT %I*`, `%Q*` or `%M*` leaves the address open: `VAR_CONFIG` gives it per instance, after the resource and the program instance (the resource may be left out). `VAR_CONFIG` can also give one instance its own initial value. Needs the Procerion Runtime; the initial value is set when the program runs for the first time, and `VAR_ACCESS` (`Name : MainInstance.Level : REAL READ_ONLY;` or `READ_WRITE`) goes into the PLC's Symbol Configuration at the build, so the HMI gateway on the PLC may read the path, or also write it with `READ_WRITE` (only when the PLC has a Symbol Configuration).

  ```
  Valve AT %Q* : BOOL;                       (* in the function block Pump *)
  VAR_CONFIG
      Res0.Main.P1.Valve AT %QX0.3 : BOOL;
      Res0.Main.P1.Limit : INT := 40;
  END_VAR
  ```
- Types are described under [[DATATYPES]], [[ARRAY]] and [[TYPE]].
