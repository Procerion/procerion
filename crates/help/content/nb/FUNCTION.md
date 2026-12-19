---
title: FUNCTION
category: pou
keys: FUNCTION, END_FUNCTION, RETURN
---
En funksjon regner ut et resultat fra inngangene sine og har ikke hukommelse: de samme inngangene gir alltid samme resultat. Bruk den til beregninger som skalering, grenser og konverteringer.

## Syntaks

```
FUNCTION Navn : Resultattype
VAR_INPUT
    Inngang : Type;
END_VAR
    Navn := Uttrykk;
END_FUNCTION
```

Resultatet tilordnes funksjonens eget navn. `RETURN` avslutter funksjonen tidlig.

## Eksempel

{{example FUNCTION}}

Kall den i et uttrykk: `Value := Scale(Raw := Input, RawMax := 32767, Low := 0.0, High := 100.0);`

## Merknader

- En funksjon har ingen instans og kan ikke huske verdier mellom kall. Bruk en [[FUNCTION_BLOCK]] når noe må huskes (tidtakere, flanker, tilstander).
- Sett inn eksemplet som et eget objekt (eller etter `END_PROGRAM`), ikke inne i et program.
