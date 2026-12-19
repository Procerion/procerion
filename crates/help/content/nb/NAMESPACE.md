---
title: NAMESPACE og USING
category: pou
keys: NAMESPACE, END_NAMESPACE, USING
---
Et navnerom gir POU-ene og typene sine et etternavn, så to biblioteker kan ha hver sin `Volume` uten at de kolliderer. Utenfor navnerommet skriver du hele navnet, `Tank.Volume`; med `USING Tank;` holder det korte navnet.

## Syntaks

```
NAMESPACE Name
    FUNCTION, FUNCTION_BLOCK, CLASS, INTERFACE, PROGRAM, TYPE …
END_NAMESPACE

USING Name;
```

## Eksempel

{{example NAMESPACE}}

## Merknader

- Inne i et navnerom nås elementene med det korte navnet. Navnerom kan nøstes (`NAMESPACE A NAMESPACE B …`, eller `NAMESPACE A.B`), og hele navnet blir da `A.B.Navn`.
- `USING` rett etter hodet til en POU gjelder den POU-en; i et navnerom resten av det; øverst i kilden resten av filen. Flere navnerom: `USING A, B.C;`.
- Typer virker på samme måte: `R : Plant.Reading;` og `Plant.Mode#Auto`.
- Navnerom krever Procerion-runtimen. Bygget gir hvert element et flatt navn med to understreker (`Tank__Volume`), og det er det Watch og symboltabellen viser for typer.
