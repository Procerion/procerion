---
title: CASE
category: statements
keys: CASE, OF, END_CASE
---
`CASE` velger setninger ut fra verdien til et heltall eller en oppramstype. Det er den vanlige måten å skrive trinnsekvenser (tilstandsmaskiner) på.

## Syntaks

```
CASE Velger OF
    1:
        Setninger;
    2, 3:
        Setninger;
    10..20:
        Setninger;
ELSE
    Setninger;
END_CASE;
```

## Eksempel

{{example CASE}}

## Merknader

- Verdier kan listes opp (`2, 3`) eller gis som områder (`10..20`).
- `ELSE` kjøres når ingen verdi passer.
- Med en oppramstype fra [[TYPE]] får trinnene navn i stedet for tall.
