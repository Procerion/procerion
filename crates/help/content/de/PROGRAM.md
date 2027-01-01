---
title: PROGRAM
category: pou
keys: PROGRAM, END_PROGRAM
---
Ein Programm ist die oberste Ebene der Applikation. Eine Task ruft es zyklisch auf (in jedem Zyklus), und seine Variablen behalten ihre Werte zwischen den Zyklen.

## Syntax

```
PROGRAM Name
VAR
    Variable : Typ;
END_VAR
    Anweisungen;
END_PROGRAM
```

## Beispiel

{{example PROGRAM}}

## Hinweise

- Ein Studio-Projekt hat ein Programm namens `Main`, das die Task ausführt. Schreiben Sie die Logik dort oder rufen Sie von dort Funktionsbausteine auf.
- Ein- und Ausgänge werden mit `AT %IX…`/`%QX…`-Adressen verbunden, siehe [[VAR]].
- Wiederverwendbare Logik gehört in einen [[FUNCTION_BLOCK]] oder eine [[FUNCTION]], nicht in zusätzliche Programme.
- «Objekt hinzufügen → Programm …» fragt, in welcher Task das neue Programm läuft. Ein Programm, das keine Task aufruft, läuft nur, wenn Sie es allein bauen; seine Seite hat dann einen Link, der es in eine Task aufnimmt.
