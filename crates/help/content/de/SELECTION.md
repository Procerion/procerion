---
title: Auswahl und Begrenzung (LIMIT, MAX, SEL …)
category: functions
keys: SEL, MAX, MIN, LIMIT, MUX
---
Die Auswahlfunktionen wählen zwischen Werten: den größten oder kleinsten, einen innerhalb von Grenzen gehaltenen Wert oder einen von mehreren Werten, gewählt durch eine Bedingung oder eine Zahl.

## Funktionen

- `MAX(a, b, …)` / `MIN(a, b, …)`: der größte / kleinste Wert.
- `LIMIT(Min, Wert, Max)`: der Wert, aber nie unter `Min` oder über `Max`.
- `SEL(G, A, B)`: `A`, wenn `G` FALSE ist, `B`, wenn `G` TRUE ist.
- `MUX(K, A, B, C, …)`: Wert Nummer `K`, gezählt ab 0.

## Beispiel

{{example SELECTION}}

## Hinweise

- `LIMIT` ist der übliche Weg, einen Sollwert in einem sicheren Bereich zu halten.
- Beachten Sie die Reihenfolge bei `SEL`: Der FALSE-Wert kommt zuerst.
