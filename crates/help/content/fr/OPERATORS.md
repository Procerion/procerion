---
title: Opérateurs (AND, OR, comparaison …)
category: functions
keys: AND, OR, XOR, NOT, MOD, ADD, SUB, MUL, DIV, EQ, NE, LT, LE, GT, GE
---
Les opérateurs combinent des valeurs dans les expressions : logique avec `AND`, `OR`, `XOR` et `NOT`, comparaison avec `=`, `<>`, `<`, `>`, `<=` et `>=`, et calcul avec `+`, `-`, `*`, `/` et `MOD`.

## Priorité (la plus haute d’abord)

- Parenthèses `( )`
- `NOT`, signe `-`
- `*`, `/`, `MOD`
- `+`, `-`
- `<`, `>`, `<=`, `>=`
- `=`, `<>`
- `AND` (aussi écrit `&`)
- `XOR`
- `OR`

En FBD et Ladder, les opérateurs sont des blocs : `ADD`, `SUB`, `MUL`, `DIV`, `MOD` et, pour la comparaison, `EQ` (=), `NE` (<>), `LT` (<), `LE` (<=), `GT` (>) et `GE` (>=).

## Exemple

{{example OPERATORS}}

## Remarques

- Utilisez des parenthèses quand vous mélangez `AND` et `OR` ; l’intention devient claire.
- `=` compare et `:=` affecte. `IF A = B THEN` teste, `A := B;` copie.
- Sur `WORD` et `BYTE`, les opérateurs logiques agissent bit à bit, voir [[BITS]].
