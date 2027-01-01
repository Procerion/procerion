---
title: CLASS
category: pou
keys: CLASS, END_CLASS, PUBLIC, PRIVATE, PROTECTED, INTERNAL
---
En klasse holder variabler sammen med metodene og egenskapene som jobber med dem, men har ingen egen kropp: du kaller metodene, ikke instansen. Klasser utvider hverandre og implementerer grensesnitt som funksjonsblokker.

## Syntaks

```
CLASS C_Navn EXTENDS C_Grunn IMPLEMENTS I_Navn
VAR
    Variabel : Type;
END_VAR
METHOD PUBLIC Navn : Type
    ...
END_METHOD
END_CLASS
```

## Eksempel

{{example CLASS}}

## Merknader

- Bruk en klasse for noe som håndteres gjennom metodene sine (en teller, en kø, en resept); bruk en [[FUNCTION_BLOCK]] for logikk som kjører hver syklus med innganger og utganger.
- `VAR PUBLIC` gjør en variabel lesbar utenfra; kompilatoren sjekker ikke `PRIVATE` og de andre ordene på variabler ennå, så alle variabler kan nås.
- `ABSTRACT` og `FINAL` virker som på funksjonsblokker, se [[METHOD]]. Grensesnitt: [[INTERFACE]].
- I Studio er en klasse et eget objekt i prosjekttreet (Legg til objekt → Klasse …), med metodene og egenskapene under seg.
- Klasser krever Procerion-runtimen: bygget gjør hver klasse om til en funksjonsblokk. Et bygg for OpenPLC stopper med en melding.
