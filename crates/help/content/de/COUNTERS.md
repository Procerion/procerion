---
title: CTU, CTD und CTUD (Zähler)
category: blocks
keys: CTU, CTD, CTUD
---
Die Zähler zählen steigende Flanken. `CTU` zählt aufwärts, `CTD` abwärts, und `CTUD` beides.

## Ein- und Ausgänge

- `CU` / `CD : BOOL`: zählt bei jeder steigenden Flanke auf / ab.
- `R : BOOL`: setzt den Zählwert auf 0 (`CTU`, `CTUD`).
- `LD : BOOL`: setzt den Zählwert auf `PV` (`CTD`, `CTUD`).
- `PV : INT`: der Vorgabewert.
- `CV : INT`: der aktuelle Zählwert.
- `Q`, `QU`, `QD : BOOL`: `CV >= PV` (`CTU`, `QU`) und `CV <= 0` (`CTD`, `QD`).

## CTU – aufwärts zählen

{{example CTU}}

## CTD – abwärts zählen

{{example CTD}}

## CTUD – auf- und abwärts zählen

{{example CTUD}}

## Hinweise

- Der Zähler reagiert auf Flanken; ein Signal, das TRUE bleibt, wird einmal gezählt.
- Manche andere Werkzeuge nennen die Eingänge `RESET` und `LOAD`. IEC 61131-3 und Procerion verwenden `R` und `LD`.
- Im Kontaktplan kann der Zähler in einem Zweig zwischen den Kontakten stehen oder nach den Zweigen vor der Spule. Ziehen Sie ihn aus der Werkzeugleiste dorthin, oder nutzen Sie **+** im Zweig.
