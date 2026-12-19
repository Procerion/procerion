---
title: SFC i tekst
category: pou
keys: INITIAL_STEP, STEP, END_STEP, TRANSITION, END_TRANSITION, ACTION, END_ACTION, FROM
---
Et sekvensielt funksjonskart kan skrives som tekst i et PROGRAM eller en FUNCTION_BLOCK: trinn med aksjoner, overganger med betingelser og aksjonenes setninger. Kartet starter i INITIAL_STEP.

## Syntaks

```
INITIAL_STEP Name : Action(N); Variable(S); END_STEP
STEP Name : Action(L, T#5s); END_STEP
TRANSITION [(PRIORITY := n)] FROM Step TO Step := Condition; END_TRANSITION
TRANSITION FROM (A, B) TO (C, D) := Condition; END_TRANSITION
ACTION Name :
    Statements
END_ACTION
```

## Eksempel

{{example SFC_TEXT}}

## Merknader

- Kvalifikatorer: N (eller ingen) mens trinnet er aktivt, S satt til en R, R nullstill, P eller P1 én gang ved inngang, P0 én gang ved utgang, og med tid L (høyst), D (etter), SD, DS og SL.
- En kobling med et navn som ikke er en ACTION, styrer den BOOL-variabelen: `Pump(N)`.
- `Trinn.X` er TRUE mens trinnet er aktivt, og `Trinn.T` er hvor lenge det har vært aktivt. `Aksjon.Q` er TRUE mens aksjonen er aktiv.
- Når en aksjon har vært aktiv, kjører den én gang til med `Aksjon.Q` FALSE (siste kjøring), slik standarden sier. En pulsaksjon (P, P1, P0) kjører derfor to ganger: sjekk `Aksjon.Q` for det som bare skal skje én gang.
- Flere overganger fra ett trinn: den med lavest PRIORITY, ellers den som står først, går. `FROM (A, B) TO (C, D)` deler og samler parallelle grener.
- Krever Procerion-runtimen. Studio har også en grafisk SFC-editor; begge blir ST på samme måte.
- I den grafiske editoren kan et diagram ha en tilbakestilling (Reset, når ingenting er valgt): et BOOL-uttrykk som holder diagrammet i initialtrinnet mens det er TRUE, som SFCInit i CODESYS. Malen Home brewery (SFC) bruker den til Abort.
