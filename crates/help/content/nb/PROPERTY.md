---
title: PROPERTY
category: pou
keys: PROPERTY, END_PROPERTY, GET, END_GET, SET, END_SET
---
En egenskap ser ut som en variabel utenfra (`Tank.Percent := 50.0;`), men å lese den kjører `GET`-koden og å skrive den kjører `SET`-koden. Den kan regne om enheter, sjekke en verdi eller regne ut et resultat av andre variabler.

## Syntaks

```
PROPERTY PUBLIC Navn : Type
GET
    Navn := Verdi;
END_GET
SET
    Variabel := Navn;
END_SET
END_PROPERTY
```

## Eksempel

{{example PROPERTY}}

Tanken holder nivået i millimeter; `Percent` viser og tar det i prosent av 2000 mm, og `Full` kan bare leses.

## Merknader

- Inne i `GET` er egenskapens navn verdien som gis tilbake; inne i `SET` er det verdien som skrives.
- En egenskap med bare `GET` kan leses, men ikke skrives; en med bare `SET` kan bare skrives.
- Et grensesnitt kan også liste egenskaper; en blokk som implementerer det, må ha dem med samme type.
- I Studio er en egenskap et eget objekt under blokken (høyreklikk blokken: Add property…).
- Se [[METHOD]] og [[CLASS]].
