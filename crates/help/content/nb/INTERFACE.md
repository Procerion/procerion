---
title: INTERFACE
category: pou
keys: INTERFACE, END_INTERFACE, IMPLEMENTS
---
Et grensesnitt lister metoder (og egenskaper) uten kode. En funksjonsblokk eller klasse som nevner grensesnittet etter `IMPLEMENTS`, lover å ha dem, og en variabel av grensesnittypen kan holde hvilken som helst slik blokk. Da kan én løkke starte en pumpe, en vifte og en ventil på samme måte.

## Syntaks

```
INTERFACE I_Navn
METHOD Navn : Type
VAR_INPUT
    Inngang : Type;
END_VAR
END_METHOD
END_INTERFACE

FUNCTION_BLOCK FB_Navn IMPLEMENTS I_Navn
    (* de samme metodene, med kode *)
END_FUNCTION_BLOCK
```

## Eksempel

{{example INTERFACE}}

Hvert element i `Drives` holder en ulik blokk; `Drives[I].Start()` kjører metoden til blokken det holder.

## Tilordningsforsøk ?=

`Mål ?= Kilde;` spør om blokken bak `Kilde` har typen til `Mål`. Har den det, viser `Mål` til den; ellers blir `Mål` `NULL`. `Mål` er et grensesnitt eller en `REF_TO` en blokktype, `Kilde` et grensesnitt eller en referanse. I eksemplet er den første driften en pumpe, den andre ikke.

## Merknader

- I Studio er et grensesnitt et eget objekt i prosjekttreet; legg til metodeprototyper fra menyen.
- Studio sjekker at metodene i en blokk har returtypen og inngangene grensesnittet gir dem.
- En grensesnittvariabel som ikke holder noe, er `NULL`; en metode kalt gjennom den er en feil: på Procerion-runtimen stopper programmet med utgangene av og tilstanden ERROR, så sjekk `<> NULL` når den kan være tom.
- Se [[METHOD]] for metoder og arv, [[PROPERTY]] for egenskaper og [[CLASS]] for klasser.
- Grensesnittvariabler og `?=` krever Procerion-runtimen; OpenPLC-bygg har dem ikke.
