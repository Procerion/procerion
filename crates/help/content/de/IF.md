---
title: IF
category: statements
keys: IF, THEN, ELSIF, ELSE, END_IF
---
`IF` führt Anweisungen nur aus, wenn eine Bedingung wahr ist. `ELSIF` prüft weitere Bedingungen, und `ELSE` deckt alles andere ab.

## Syntax

```
IF Bedingung THEN
    Anweisungen;
ELSIF AndereBedingung THEN
    Anweisungen;
ELSE
    Anweisungen;
END_IF;
```

## Beispiel

{{example IF}}

## Hinweise

- Die Bedingungen werden von oben geprüft, und nur der erste wahre Zweig wird ausgeführt.
- Für viele feste Werte einer Variablen ist [[CASE]] leichter zu lesen.
