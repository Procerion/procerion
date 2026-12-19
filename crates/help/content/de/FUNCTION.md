---
title: FUNCTION
category: pou
keys: FUNCTION, END_FUNCTION, RETURN
---
Eine Funktion berechnet ein Ergebnis aus ihren Eingängen und hat kein Gedächtnis: Gleiche Eingänge ergeben immer das gleiche Ergebnis. Verwenden Sie sie für Berechnungen wie Skalierung, Grenzwerte und Umrechnungen.

## Syntax

```
FUNCTION Name : Ergebnistyp
VAR_INPUT
    Eingang : Typ;
END_VAR
    Name := Ausdruck;
END_FUNCTION
```

Das Ergebnis wird dem Namen der Funktion zugewiesen. `RETURN` beendet die Funktion vorzeitig.

## Beispiel

{{example FUNCTION}}

Aufruf in einem Ausdruck: `Value := Scale(Raw := Input, RawMax := 32767, Low := 0.0, High := 100.0);`

## Hinweise

- Eine Funktion hat keine Instanz und kann sich zwischen Aufrufen keine Werte merken. Verwenden Sie einen [[FUNCTION_BLOCK]], wenn etwas gespeichert werden muss (Timer, Flanken, Zustände).
- Fügen Sie das Beispiel als eigenes Objekt ein (oder nach `END_PROGRAM`), nicht innerhalb eines Programms.
