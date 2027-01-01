---
title: TON, TOF und TP (Timer)
category: blocks
keys: TON, TOF, TP
---
Die Timer messen Zeit mit den Eingängen `IN` und `PT` (Vorgabezeit). `TON` verzögert das Einschalten, `TOF` verzögert das Ausschalten, und `TP` erzeugt einen Impuls fester Länge.

## Ein- und Ausgänge

- `IN : BOOL`: startet den Timer.
- `PT : TIME`: die Zeit, zum Beispiel `T#5S`.
- `Q : BOOL`: der Ausgang.
- `ET : TIME`: abgelaufene Zeit.

## TON – Einschaltverzögerung

`Q` wird TRUE, wenn `IN` für `PT` TRUE war, und FALSE, sobald `IN` FALSE wird.

{{example TON}}

## TOF – Ausschaltverzögerung

`Q` wird sofort mit `IN` TRUE und bleibt nach dem Abfallen von `IN` noch `PT` lang TRUE.

{{example TOF}}

## TP – Impuls

Eine steigende Flanke an `IN` erzeugt an `Q` einen Impuls von genau `PT`, egal wie lange `IN` anliegt.

{{example TP}}

## Hinweise

- Deklarieren Sie eine Instanz pro Timer und rufen Sie sie in jedem Zyklus auf; ein Timer, der nicht aufgerufen wird, läuft nicht.
- In Ladder kann der Timer in einem Zweig zwischen den Kontakten stehen oder nach den Zweigen vor der Spule. Ziehen Sie ihn aus der Werkzeugkiste dorthin, oder verwenden Sie **+** im Zweig.
