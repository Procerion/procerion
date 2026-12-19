---
title: Operatorer (AND, OR, sammenligning …)
category: functions
keys: AND, OR, XOR, NOT, MOD, ADD, SUB, MUL, DIV, EQ, NE, LT, LE, GT, GE
---
Operatorer kombinerer verdier i uttrykk: logikk med `AND`, `OR`, `XOR` og `NOT`, sammenligning med `=`, `<>`, `<`, `>`, `<=` og `>=`, og regning med `+`, `-`, `*`, `/` og `MOD`.

## Rangering (høyest først)

- Parenteser `( )`
- `NOT`, fortegn `-`
- `*`, `/`, `MOD`
- `+`, `-`
- `<`, `>`, `<=`, `>=`
- `=`, `<>`
- `AND` (skrives også `&`)
- `XOR`
- `OR`

I FBD og Ladder er operatorene blokker: `ADD`, `SUB`, `MUL`, `DIV`, `MOD`, og for sammenligning `EQ` (=), `NE` (<>), `LT` (<), `LE` (<=), `GT` (>) og `GE` (>=).

## Eksempel

{{example OPERATORS}}

## Merknader

- Bruk parenteser når du blander `AND` og `OR`; det gjør hensikten tydelig.
- `=` sammenligner og `:=` tilordner. `IF A = B THEN` tester, `A := B;` kopierer.
- På `WORD` og `BYTE` virker de logiske operatorene bit for bit, se [[BITS]].
