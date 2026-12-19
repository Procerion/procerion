---
title: FOR, WHILE og REPEAT
category: statements
keys: FOR, TO, BY, DO, END_FOR, WHILE, END_WHILE, REPEAT, UNTIL, END_REPEAT, EXIT, CONTINUE
---
Løkker gjentar setninger innenfor én skanning. `FOR` teller, `WHILE` tester før hver runde, og `REPEAT` tester etter hver runde.

## Syntaks

```
FOR i := Start TO Slutt BY Steg DO
    Setninger;
END_FOR;

WHILE Betingelse DO
    Setninger;
END_WHILE;

REPEAT
    Setninger;
UNTIL Betingelse
END_REPEAT;
```

## Eksempel

{{example LOOPS}}

## Merknader

- Hele løkken kjøres innenfor én skanning. En løkke som aldri slutter, stopper kontrolleren (vakthund), så sørg for at betingelsen blir usann.
- Ikke vent på en inngang inne i en løkke. Bruk heller et trinn i en [[CASE]], som testes på nytt neste skanning.
- `EXIT` forlater løkken med en gang.
