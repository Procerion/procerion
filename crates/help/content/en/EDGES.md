---
title: R_TRIG and F_TRIG (edges)
category: blocks
keys: R_TRIG, F_TRIG
---
Edge detection gives a pulse of one scan when a signal changes. `R_TRIG` reacts when the signal goes from FALSE to TRUE (rising edge), `F_TRIG` when it goes from TRUE to FALSE (falling edge).

## Inputs and outputs

- `CLK : BOOL`: the signal that is watched.
- `Q : BOOL`: TRUE for exactly one scan after the edge.

## R_TRIG – rising edge

{{example R_TRIG}}

## F_TRIG – falling edge

{{example F_TRIG}}

## Notes

- Use an edge when something should happen once per press, not on every scan while the button is held.
