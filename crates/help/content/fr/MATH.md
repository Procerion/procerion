---
title: Fonctions arithmétiques (ABS, SQRT …)
category: functions
keys: ABS, SQRT, LN, LOG, EXP, EXPT, SIN, COS, TAN, ASIN, ACOS, ATAN
---
Les fonctions arithmétiques calculent valeurs absolues, racines, puissances, logarithmes et angles. Les opérateurs `+`, `-`, `*`, `/` et `MOD` s’utilisent en plus dans les expressions.

## Fonctions

- `ABS(x)` : valeur absolue (sans signe).
- `SQRT(x)` : racine carrée.
- `EXPT(x, y)` : x puissance y.
- `LN(x)`, `LOG(x)`, `EXP(x)` : logarithme naturel, logarithme décimal et e puissance x.
- `SIN`, `COS`, `TAN`, `ASIN`, `ACOS`, `ATAN` : angles en radians.

## Exemple

{{example MATH}}

## Remarques

- `SQRT`, `LN` et les fonctions trigonométriques travaillent sur `REAL`/`LREAL`. Convertissez d’abord les entiers, voir [[CONVERSION]].
- Une division entière par zéro est une erreur : sur le runtime Procerion, le programme s’arrête avec les sorties coupées et l’état ERROR. Testez d’abord le diviseur avec [[IF]]. Un `REAL` divisé par zéro donne l’infini ou NaN, voir `IS_VALID` dans [[BYTE_ORDER]].
- `MOD` donne le reste d’une division entière, voir [[OPERATORS]]. `x MOD 0` vaut 0, comme le définit la norme, et `MOD` fonctionne aussi sur `REAL`.
