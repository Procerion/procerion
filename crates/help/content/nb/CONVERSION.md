---
title: Typekonvertering (INT_TO_REAL …)
category: functions
keys: *_TO_*, TRUNC, TRUNC_*
---
Konverteringsfunksjoner gjør om en verdi fra én datatype til en annen. Navnene følger mønsteret `KILDE_TO_MÅL`, for eksempel `INT_TO_REAL` eller `REAL_TO_INT`.

## Syntaks

```
Mål := KILDE_TO_MÅL(Verdi);
```

## Eksempel

{{example CONVERSION}}

## Merknader

- Typer blandes aldri automatisk, så en `INT` og en `REAL` kan ikke legges sammen før én av dem er konvertert.
- `REAL_TO_INT` runder av til nærmeste heltall. `TRUNC` kutter desimalene i stedet.
- `TRUNC_INT(x)`, `TRUNC_DINT(x)` og de andre `TRUNC_`-funksjonene kutter desimalene og gir den heltallstypen (Procerion-runtimen v0.32.1 eller nyere).
- En verdi som ikke får plass i måltypen (for eksempel 40000 i en `INT`), gir feil resultat. Velg en større type, som `DINT`.
- Typene er beskrevet under [[DATATYPES]].
