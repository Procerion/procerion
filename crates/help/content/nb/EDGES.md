---
title: R_TRIG og F_TRIG (flanker)
category: blocks
keys: R_TRIG, F_TRIG
---
Flankedeteksjon gir en puls på én skanning når et signal endrer seg. `R_TRIG` reagerer når signalet går fra FALSE til TRUE (stigende flanke), `F_TRIG` når det går fra TRUE til FALSE (fallende flanke).

## Innganger og utganger

- `CLK : BOOL`: signalet som overvåkes.
- `Q : BOOL`: TRUE i nøyaktig én skanning etter flanken.

## R_TRIG – stigende flanke

{{example R_TRIG}}

## F_TRIG – fallende flanke

{{example F_TRIG}}

## Merknader

- Bruk en flanke når noe skal skje én gang per trykk, ikke hver skanning mens knappen holdes inne.
