---
title: PROPERTY
category: pou
keys: PROPERTY, END_PROPERTY, GET, END_GET, SET, END_SET
---
Eine Eigenschaft sieht von außen wie eine Variable aus (`Tank.Percent := 50.0;`), aber das Lesen führt ihren `GET`-Code aus und das Schreiben ihren `SET`-Code. Sie kann Einheiten umrechnen, einen Wert prüfen oder ein Ergebnis aus anderen Variablen berechnen.

## Syntax

```
PROPERTY PUBLIC Name : Typ
GET
    Name := Wert;
END_GET
SET
    Variable := Name;
END_SET
END_PROPERTY
```

## Beispiel

{{example PROPERTY}}

Der Tank hält seinen Füllstand in Millimetern; `Percent` zeigt und nimmt ihn in Prozent von 2000 mm, und `Full` kann nur gelesen werden.

## Hinweise

- In `GET` ist der Name der Eigenschaft der zurückgegebene Wert; in `SET` ist er der geschriebene Wert.
- Eine Eigenschaft nur mit `GET` kann gelesen, aber nicht geschrieben werden; eine nur mit `SET` kann nur geschrieben werden.
- Auch eine Schnittstelle kann Eigenschaften auflisten; ein Baustein, der sie implementiert, muss sie mit demselben Typ haben.
- In Studio ist eine Eigenschaft ein eigenes Objekt unter ihrem Baustein (Rechtsklick auf den Baustein: Add property…).
- Siehe [[METHOD]] und [[CLASS]].
