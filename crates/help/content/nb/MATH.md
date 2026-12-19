---
title: Aritmetiske funksjoner (ABS, SQRT …)
category: functions
keys: ABS, SQRT, LN, LOG, EXP, EXPT, SIN, COS, TAN, ASIN, ACOS, ATAN
---
De aritmetiske funksjonene regner ut absoluttverdier, røtter, potenser, logaritmer og vinkler. I tillegg brukes operatorene `+`, `-`, `*`, `/` og `MOD` i uttrykk.

## Funksjoner

- `ABS(x)`: absoluttverdi (uten fortegn).
- `SQRT(x)`: kvadratrot.
- `EXPT(x, y)`: x opphøyd i y.
- `LN(x)`, `LOG(x)`, `EXP(x)`: naturlig logaritme, tierlogaritme og e opphøyd i x.
- `SIN`, `COS`, `TAN`, `ASIN`, `ACOS`, `ATAN`: vinkler i radianer.

## Eksempel

{{example MATH}}

## Merknader

- `SQRT`, `LN` og vinkelfunksjonene virker på `REAL`/`LREAL`. Konverter heltall først, se [[CONVERSION]].
- Heltallsdivisjon med null er en feil: på Procerion-runtimen stopper programmet med utgangene av og tilstanden ERROR. Test divisoren med [[IF]] først. En `REAL` delt på null gir uendelig eller NaN, se `IS_VALID` i [[BYTE_ORDER]].
- `MOD` gir resten ved heltallsdivisjon, se [[OPERATORS]]. `x MOD 0` er 0, slik standarden definerer det, og `MOD` virker også på `REAL`.
