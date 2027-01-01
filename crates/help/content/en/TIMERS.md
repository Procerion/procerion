---
title: TON, TOF and TP (timers)
category: blocks
keys: TON, TOF, TP
---
The timers measure time with the inputs `IN` and `PT` (preset time). `TON` delays switching on, `TOF` delays switching off, and `TP` gives a pulse of fixed length.

## Inputs and outputs

- `IN : BOOL`: starts the timer.
- `PT : TIME`: the time, for example `T#5S`.
- `Q : BOOL`: the output.
- `ET : TIME`: elapsed time.

## TON – on delay

`Q` becomes TRUE when `IN` has been TRUE for `PT`, and FALSE as soon as `IN` becomes FALSE.

{{example TON}}

## TOF – off delay

`Q` becomes TRUE at once with `IN` and stays TRUE for `PT` after `IN` becomes FALSE.

{{example TOF}}

## TP – pulse

A rising edge on `IN` gives a pulse on `Q` that lasts exactly `PT`, however long `IN` stays on.

{{example TP}}

## Notes

- Declare one instance per timer and call it every scan; a timer that is not called does not run.
- In Ladder the timer can stand in a branch among the contacts, or after the branches before the coil. Drag it there from the toolbox, or use **+** in the branch.
