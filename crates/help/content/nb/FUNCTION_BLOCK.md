---
title: FUNCTION_BLOCK
category: pou
keys: FUNCTION_BLOCK, END_FUNCTION_BLOCK
---
En funksjonsblokk er gjenbrukbar logikk med hukommelse. Hver instans har sine egne variabler som beholdes mellom kallene, så én blokk kan styre mange motorer, ventiler eller lamper.

## Syntaks

```
FUNCTION_BLOCK Navn
VAR_INPUT
    Inngang : Type;
END_VAR
VAR_OUTPUT
    Utgang : Type;
END_VAR
VAR
    Intern : Type;
END_VAR
    Setninger;
END_FUNCTION_BLOCK
```

## Eksempel

{{example FUNCTION_BLOCK}}

Bruk den ved å deklarere en instans og kalle den hver skanning:

```
VAR
    Warning : FB_Blinker;
END_VAR
Warning(Enable := Alarm, Period := T#1S);
Lamp := Warning.Light;
```

## Merknader

- Kall hver instans én gang per skanning. Innganger du utelater, beholder siste verdi.
- Utganger leses med `Instans.Utgang`.
- Standardblokker som [[TIMERS|TON]] og [[EDGES|R_TRIG]] er også funksjonsblokker.
- Sett inn eksemplet som et eget objekt (eller etter `END_PROGRAM`), ikke inne i et program.
- Metoder, arv, egenskaper og grensesnitt: [[METHOD]], [[PROPERTY]], [[INTERFACE]]; en blokk uten egen kropp er en [[CLASS]].
- I Ladder kan et nettverk kalle en funksjonsblokk i prosjektet, i ST eller SFC (paletten Function blocks, eller Egenskaper → Block): nettverkets strøm går til en av BOOL-inngangene (eller EN), og en av BOOL-utgangene (eller ENO) driver spolene. De andre pinnene tar en konstant eller en variabel; utganger kopieres til variabler etter kallet.
- En funksjon (FUNCTION) i prosjektet kan også stå i en Ladder-boks, vist som (FUN): den har ingen instans, hver inngang trenger en verdi (eller strømmen, på en BOOL-inngang), og resultatet er utgangen OUT. Et BOOL-resultat kan drive spolene (Strøm ut → OUT).
- Opptil fire bokser kan følge etter hverandre i ett nettverk (+ ved Boks i Egenskaper, eller paletten en gang til): hver boks får strømmen boksen foran gir.
