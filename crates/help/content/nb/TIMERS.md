---
title: TON, TOF og TP (tidtakere)
category: blocks
keys: TON, TOF, TP
---
Tidtakerne måler tid med inngangene `IN` og `PT` (forhåndsinnstilt tid). `TON` forsinker innkobling, `TOF` forsinker utkobling, og `TP` gir en puls med fast lengde.

## Innganger og utganger

- `IN : BOOL`: starter tidtakeren.
- `PT : TIME`: tiden, for eksempel `T#5S`.
- `Q : BOOL`: utgangen.
- `ET : TIME`: medgått tid.

## TON – innkoblingsforsinkelse

`Q` blir TRUE når `IN` har vært TRUE i `PT`, og FALSE med en gang `IN` blir FALSE.

{{example TON}}

## TOF – utkoblingsforsinkelse

`Q` blir TRUE med en gang sammen med `IN` og forblir TRUE i `PT` etter at `IN` er blitt FALSE.

{{example TOF}}

## TP – puls

En stigende flanke på `IN` gir en puls på `Q` som varer nøyaktig `PT`, uansett hvor lenge `IN` står på.

{{example TP}}

## Merknader

- Deklarer én instans per tidtaker og kall den hver skanning; en tidtaker som ikke kalles, går ikke.
- I Ladder kan tidtakeren stå i en gren mellom kontaktene, eller etter grenene foran spolen. Dra den dit fra verktøykassen, eller bruk **+** i grenen.
