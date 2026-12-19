---
title: IF
category: statements
keys: IF, THEN, ELSIF, ELSE, END_IF
---
`IF` kjører setninger bare når en betingelse er sann. `ELSIF` tester flere betingelser, og `ELSE` dekker alt annet.

## Syntaks

```
IF Betingelse THEN
    Setninger;
ELSIF AnnenBetingelse THEN
    Setninger;
ELSE
    Setninger;
END_IF;
```

## Eksempel

{{example IF}}

## Merknader

- Betingelsene testes ovenfra, og bare den første sanne grenen kjøres.
- For mange faste verdier av én variabel er [[CASE]] lettere å lese.
