---
title: SR und RS (Flipflops)
category: blocks
keys: SR, RS
---
Ein Flipflop speichert einen Zustand: Ein Eingang setzt den Ausgang, ein anderer setzt ihn zurück. Der Unterschied liegt darin, welcher Eingang gewinnt, wenn beide TRUE sind.

## Ein- und Ausgänge

- `SR`: `S1` setzt, `R` setzt zurück, Setzen gewinnt.
- `RS`: `S` setzt, `R1` setzt zurück, Rücksetzen gewinnt.
- `Q1 : BOOL`: der gespeicherte Zustand.

## SR – setzdominant

{{example SR}}

## RS – rücksetzdominant

{{example RS}}

## Hinweise

- Für Start/Stopp von Motoren ist `RS` die sichere Wahl: Der Stopptaster gewinnt.
