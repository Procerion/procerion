---
title: PROGRAM
category: pou
keys: PROGRAM, END_PROGRAM
---
Et program er det øverste nivået i applikasjonen. En task kaller det syklisk (hver skanning), og variablene beholder verdiene sine mellom skanningene.

## Syntaks

```
PROGRAM Navn
VAR
    Variabel : Type;
END_VAR
    Setninger;
END_PROGRAM
```

## Eksempel

{{example PROGRAM}}

## Merknader

- Et Studio-prosjekt har et program som heter `Main`, og det er dette tasken kjører. Legg logikken der, eller kall funksjonsblokker derfra.
- Innganger og utganger kobles med `AT %IX…`/`%QX…`-adresser, se [[VAR]].
- Gjenbrukbar logikk hører hjemme i en [[FUNCTION_BLOCK]] eller en [[FUNCTION]], ikke i ekstra programmer.
