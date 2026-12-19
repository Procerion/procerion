---
title: Types de données élémentaires
category: declarations
keys: BOOL, BYTE, WORD, DWORD, LWORD, SINT, INT, DINT, LINT, USINT, UINT, UDINT, ULINT, REAL, LREAL, TIME, DATE, TIME_OF_DAY, TOD, DATE_AND_TIME, DT, STRING, WSTRING, TRUE, FALSE
---
Les types élémentaires sont les briques de toute déclaration : valeurs booléennes, entiers, nombres décimaux, durées et texte.

## Types

- `BOOL` : `TRUE` ou `FALSE`.
- `BYTE`, `WORD`, `DWORD`, `LWORD` : motifs de 8, 16, 32 et 64 bits, par exemple `16#00FF`.
- `SINT`, `INT`, `DINT`, `LINT` : entiers signés de 8, 16, 32 et 64 bits (`INT` va de -32768 à 32767).
- `USINT`, `UINT`, `UDINT`, `ULINT` : entiers non signés.
- `REAL`, `LREAL` : nombres décimaux de 32 et 64 bits, par exemple `21.5`.
- `TIME` : une durée, par exemple `T#500MS`, `T#2S`, `T#1H30M`.
- `DATE`, `TIME_OF_DAY`, `DATE_AND_TIME` : valeurs calendaires, par exemple `D#2026-11-23`.
- `STRING` : texte entre apostrophes, par exemple `'Pump 1'`.

## Exemple

{{example DATATYPES}}

## Remarques

- Les types ne se mélangent pas automatiquement. Convertissez avec des fonctions comme `INT_TO_REAL`, `REAL_TO_INT` et `INT_TO_DINT`.
- Les types pris en charge par une cible sont indiqués lors de la compilation.
