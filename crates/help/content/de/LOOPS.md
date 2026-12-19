---
title: FOR, WHILE und REPEAT
category: statements
keys: FOR, TO, BY, DO, END_FOR, WHILE, END_WHILE, REPEAT, UNTIL, END_REPEAT, EXIT, CONTINUE
---
Schleifen wiederholen Anweisungen innerhalb eines Zyklus. `FOR` zählt, `WHILE` prüft vor jedem Durchlauf, und `REPEAT` prüft nach jedem Durchlauf.

## Syntax

```
FOR i := Start TO Ende BY Schritt DO
    Anweisungen;
END_FOR;

WHILE Bedingung DO
    Anweisungen;
END_WHILE;

REPEAT
    Anweisungen;
UNTIL Bedingung
END_REPEAT;
```

## Beispiel

{{example LOOPS}}

## Hinweise

- Die ganze Schleife läuft innerhalb eines Zyklus. Eine Schleife, die nie endet, stoppt die Steuerung (Watchdog); sorgen Sie dafür, dass die Bedingung falsch wird.
- Warten Sie nicht in einer Schleife auf einen Eingang. Verwenden Sie stattdessen einen Schritt in einem [[CASE]], der im nächsten Zyklus erneut geprüft wird.
- `EXIT` verlässt die Schleife sofort.
