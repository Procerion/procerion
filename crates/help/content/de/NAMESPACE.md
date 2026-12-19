---
title: NAMESPACE und USING
category: pou
keys: NAMESPACE, END_NAMESPACE, USING
---
Ein Namensraum gibt seinen POUs und Typen einen Familiennamen, sodass zwei Bibliotheken je ein `Volume` haben können, ohne zu kollidieren. Außerhalb des Namensraums schreiben Sie den vollen Namen, `Tank.Volume`; mit `USING Tank;` genügt der kurze Name.

## Syntax

```
NAMESPACE Name
    FUNCTION, FUNCTION_BLOCK, CLASS, INTERFACE, PROGRAM, TYPE …
END_NAMESPACE

USING Name;
```

## Beispiel

{{example NAMESPACE}}

## Hinweise

- Innerhalb eines Namensraums erreicht man seine Elemente mit dem kurzen Namen. Namensräume lassen sich verschachteln (`NAMESPACE A NAMESPACE B …` oder `NAMESPACE A.B`); der volle Name ist dann `A.B.Name`.
- `USING` direkt nach dem Kopf einer POU gilt für diese POU, in einem Namensraum für dessen Rest, am Anfang des Quelltexts für den Rest der Datei. Mehrere Namensräume: `USING A, B.C;`.
- Typen funktionieren genauso: `R : Plant.Reading;` und `Plant.Mode#Auto`.
- Namensräume benötigen die Procerion-Runtime. Der Build gibt jedem Element einen flachen Namen mit zwei Unterstrichen (`Tank__Volume`), den Watch und die Symboltabelle für Typen anzeigen.
