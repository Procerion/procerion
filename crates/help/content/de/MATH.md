---
title: Arithmetische Funktionen (ABS, SQRT …)
category: functions
keys: ABS, SQRT, LN, LOG, EXP, EXPT, SIN, COS, TAN, ASIN, ACOS, ATAN
---
Die arithmetischen Funktionen berechnen Absolutwerte, Wurzeln, Potenzen, Logarithmen und Winkel. Daneben werden in Ausdrücken die Operatoren `+`, `-`, `*`, `/` und `MOD` verwendet.

## Funktionen

- `ABS(x)`: Absolutwert (ohne Vorzeichen).
- `SQRT(x)`: Quadratwurzel.
- `EXPT(x, y)`: x hoch y.
- `LN(x)`, `LOG(x)`, `EXP(x)`: natürlicher Logarithmus, Zehnerlogarithmus und e hoch x.
- `SIN`, `COS`, `TAN`, `ASIN`, `ACOS`, `ATAN`: Winkel im Bogenmaß.

## Beispiel

{{example MATH}}

## Hinweise

- `SQRT`, `LN` und die Winkelfunktionen arbeiten mit `REAL`/`LREAL`. Wandeln Sie Ganzzahlen zuerst um, siehe [[CONVERSION]].
- Eine ganzzahlige Division durch null ist ein Fehler: Auf der Procerion-Runtime stoppt das Programm mit abgeschalteten Ausgängen im Zustand ERROR. Prüfen Sie den Divisor vorher mit [[IF]]. Ein `REAL` durch null ergibt unendlich oder NaN, siehe `IS_VALID` in [[BYTE_ORDER]].
- `MOD` liefert den Rest einer Ganzzahldivision, siehe [[OPERATORS]]. `x MOD 0` ist 0, wie die Norm es festlegt, und `MOD` funktioniert auch mit `REAL`.
