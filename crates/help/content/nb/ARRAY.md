---
title: ARRAY
category: declarations
keys: ARRAY
---
En array (tabell) holder flere verdier av samme type under ett navn. Hvert element nås med en indeks i hakeparentes.

## Syntaks

```
Navn : ARRAY[Nedre..Øvre] OF Type;
Navn : ARRAY[Nedre..Øvre] OF Type := [Verdi, Verdi, ...];
```

## Eksempel

{{example ARRAY}}

## Merknader

- Indeksen må holde seg innenfor grensene. En indeks utenfor er en feil under kjøring: på Procerion-runtimen stopper programmet med utgangene av og tilstanden ERROR, og meldingen sier hvilken task.
- En [[LOOPS|FOR-løkke]] er den vanlige måten å gå gjennom alle elementene på.
