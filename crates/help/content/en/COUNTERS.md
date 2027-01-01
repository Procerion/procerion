---
title: CTU, CTD and CTUD (counters)
category: blocks
keys: CTU, CTD, CTUD
---
The counters count rising edges. `CTU` counts up, `CTD` counts down, and `CTUD` does both.

## Inputs and outputs

- `CU` / `CD : BOOL`: count up / down on each rising edge.
- `R : BOOL`: sets the count to 0 (`CTU`, `CTUD`).
- `LD : BOOL`: sets the count to `PV` (`CTD`, `CTUD`).
- `PV : INT`: the preset value.
- `CV : INT`: the current count.
- `Q`, `QU`, `QD : BOOL`: `CV >= PV` (`CTU`, `QU`) and `CV <= 0` (`CTD`, `QD`).

## CTU – count up

{{example CTU}}

## CTD – count down

{{example CTD}}

## CTUD – count up and down

{{example CTUD}}

## Notes

- The counter reacts to edges, so a signal that stays TRUE counts once.
- Some other tools call the inputs `RESET` and `LOAD`. IEC 61131-3 and Procerion use `R` and `LD`.
- In Ladder the counter can stand in a branch among the contacts, or after the branches before the coil. Drag it there from the toolbox, or use **+** in the branch.
