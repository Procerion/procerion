---
title: R_TRIG und F_TRIG (Flanken)
category: blocks
keys: R_TRIG, F_TRIG
---
Die Flankenerkennung liefert einen Impuls für einen Zyklus, wenn sich ein Signal ändert. `R_TRIG` reagiert, wenn das Signal von FALSE nach TRUE wechselt (steigende Flanke), `F_TRIG` beim Wechsel von TRUE nach FALSE (fallende Flanke).

## Ein- und Ausgänge

- `CLK : BOOL`: das überwachte Signal.
- `Q : BOOL`: genau einen Zyklus lang TRUE nach der Flanke.

## R_TRIG – steigende Flanke

{{example R_TRIG}}

## F_TRIG – fallende Flanke

{{example F_TRIG}}

## Hinweise

- Verwenden Sie eine Flanke, wenn etwas einmal pro Tastendruck geschehen soll, nicht in jedem Zyklus, solange die Taste gedrückt ist.
