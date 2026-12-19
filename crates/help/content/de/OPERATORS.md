---
title: Operatoren (AND, OR, Vergleich …)
category: functions
keys: AND, OR, XOR, NOT, MOD, ADD, SUB, MUL, DIV, EQ, NE, LT, LE, GT, GE
---
Operatoren verknüpfen Werte in Ausdrücken: Logik mit `AND`, `OR`, `XOR` und `NOT`, Vergleich mit `=`, `<>`, `<`, `>`, `<=` und `>=`, und Rechnen mit `+`, `-`, `*`, `/` und `MOD`.

## Rangfolge (höchste zuerst)

- Klammern `( )`
- `NOT`, Vorzeichen `-`
- `*`, `/`, `MOD`
- `+`, `-`
- `<`, `>`, `<=`, `>=`
- `=`, `<>`
- `AND` (auch `&` geschrieben)
- `XOR`
- `OR`

In FBD und Ladder sind die Operatoren Bausteine: `ADD`, `SUB`, `MUL`, `DIV`, `MOD` und für Vergleiche `EQ` (=), `NE` (<>), `LT` (<), `LE` (<=), `GT` (>) und `GE` (>=).

## Beispiel

{{example OPERATORS}}

## Hinweise

- Verwenden Sie Klammern, wenn Sie `AND` und `OR` mischen; das macht die Absicht klar.
- `=` vergleicht, `:=` weist zu. `IF A = B THEN` prüft, `A := B;` kopiert.
- Bei `WORD` und `BYTE` arbeiten die logischen Operatoren bitweise, siehe [[BITS]].
