---
title: CASE
category: statements
keys: CASE, OF, END_CASE
---
`CASE` wählt Anweisungen anhand des Werts einer Ganzzahl oder Aufzählung. So werden üblicherweise Schrittketten (Zustandsautomaten) geschrieben.

## Syntax

```
CASE Selektor OF
    1:
        Anweisungen;
    2, 3:
        Anweisungen;
    10..20:
        Anweisungen;
ELSE
    Anweisungen;
END_CASE;
```

## Beispiel

{{example CASE}}

## Hinweise

- Werte können aufgezählt (`2, 3`) oder als Bereiche (`10..20`) angegeben werden.
- `ELSE` wird ausgeführt, wenn kein Wert passt.
- Mit einer Aufzählung aus [[TYPE]] bekommen die Schritte Namen statt Nummern.
