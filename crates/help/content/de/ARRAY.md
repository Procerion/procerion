---
title: ARRAY
category: declarations
keys: ARRAY
---
Ein Array (Feld) enthält mehrere Werte desselben Typs unter einem Namen. Jedes Element wird über einen Index in eckigen Klammern erreicht.

## Syntax

```
Name : ARRAY[Untergrenze..Obergrenze] OF Typ;
Name : ARRAY[Untergrenze..Obergrenze] OF Typ := [Wert, Wert, ...];
```

## Beispiel

{{example ARRAY}}

## Hinweise

- Der Index muss innerhalb der Grenzen bleiben. Ein Index außerhalb ist ein Laufzeitfehler: Auf der Procerion-Runtime stoppt das Programm mit abgeschalteten Ausgängen im Zustand ERROR, und die Meldung nennt die Task.
- Eine [[LOOPS|FOR-Schleife]] ist der übliche Weg, alle Elemente zu durchlaufen.
