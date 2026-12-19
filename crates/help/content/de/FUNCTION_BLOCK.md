---
title: FUNCTION_BLOCK
category: pou
keys: FUNCTION_BLOCK, END_FUNCTION_BLOCK
---
Ein Funktionsbaustein ist wiederverwendbare Logik mit Gedächtnis. Jede Instanz behält ihre eigenen Variablen zwischen den Aufrufen, sodass ein Baustein viele Motoren, Ventile oder Lampen steuern kann.

## Syntax

```
FUNCTION_BLOCK Name
VAR_INPUT
    Eingang : Typ;
END_VAR
VAR_OUTPUT
    Ausgang : Typ;
END_VAR
VAR
    Intern : Typ;
END_VAR
    Anweisungen;
END_FUNCTION_BLOCK
```

## Beispiel

{{example FUNCTION_BLOCK}}

Verwendung: eine Instanz deklarieren und in jedem Zyklus aufrufen:

```
VAR
    Warning : FB_Blinker;
END_VAR
Warning(Enable := Alarm, Period := T#1S);
Lamp := Warning.Light;
```

## Hinweise

- Rufen Sie jede Instanz einmal pro Zyklus auf. Weggelassene Eingänge behalten ihren letzten Wert.
- Ausgänge werden mit `Instanz.Ausgang` gelesen.
- Standardbausteine wie [[TIMERS|TON]] und [[EDGES|R_TRIG]] sind ebenfalls Funktionsbausteine.
- Fügen Sie das Beispiel als eigenes Objekt ein (oder nach `END_PROGRAM`), nicht innerhalb eines Programms.
- Methoden, Vererbung, Eigenschaften und Schnittstellen: [[METHOD]], [[PROPERTY]], [[INTERFACE]]; ein Baustein ohne eigenen Rumpf ist eine [[CLASS]].
- In Ladder kann ein Netzwerk einen Funktionsbaustein des Projekts in ST oder SFC aufrufen (Palette Function blocks oder Eigenschaften → Block): Der Strom des Netzwerks geht an einen seiner BOOL-Eingänge (oder EN), und einer seiner BOOL-Ausgänge (oder ENO) treibt die Spulen. Die anderen Pins nehmen eine Konstante oder eine Variable; Ausgänge werden nach dem Aufruf in Variablen kopiert.
- Auch eine Funktion (FUNCTION) des Projekts kann in einer Ladder-Box stehen, angezeigt als (FUN): Sie hat keine Instanz, jeder Eingang braucht einen Wert (oder den Strom, an einem BOOL-Eingang), und ihr Ergebnis ist der Ausgang OUT. Ein BOOL-Ergebnis kann die Spulen ansteuern (Power out → OUT).
- Bis zu vier Bausteine können in einem Netzwerk aufeinander folgen (+ bei Baustein in den Eigenschaften oder erneut die Palette): Jeder Baustein erhält den Strom, den der vorige abgibt.
