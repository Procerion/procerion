---
title: Décalage de bits (SHL, SHR, ROL, ROR)
category: functions
keys: SHL, SHR, ROL, ROR
---
Les fonctions de décalage déplacent les bits d’un `BYTE`, `WORD`, `DWORD` ou `LWORD`. `SHL` et `SHR` décalent et complètent avec des zéros, `ROL` et `ROR` font une rotation : les bits sortants reviennent de l’autre côté.

## Fonctions

- `SHL(Valeur, N)` : décale de N bits vers la gauche.
- `SHR(Valeur, N)` : décale de N bits vers la droite.
- `ROL(Valeur, N)` / `ROR(Valeur, N)` : rotation de N bits vers la gauche / la droite.

## Exemple

{{example BITS}}

## Remarques

- Avec `AND`, `OR` et `XOR` ([[OPERATORS]]), elles lisent et fixent des bits isolés dans les mots d’état des appareils.
- Utilisez `16#` pour les nombres hexadécimaux, par exemple `16#00F0`.
