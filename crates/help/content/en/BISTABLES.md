---
title: SR and RS (flip-flops)
category: blocks
keys: SR, RS
---
A flip-flop remembers a state: one input sets the output, another resets it. The difference is which input wins when both are TRUE.

## Inputs and outputs

- `SR`: `S1` sets, `R` resets, set wins.
- `RS`: `S` sets, `R1` resets, reset wins.
- `Q1 : BOOL`: the stored state.

## SR – set dominant

{{example SR}}

## RS – reset dominant

{{example RS}}

## Notes

- For start/stop of motors, `RS` is the safe choice: the stop button wins.
