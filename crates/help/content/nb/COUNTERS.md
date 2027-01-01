---
title: CTU, CTD og CTUD (tellere)
category: blocks
keys: CTU, CTD, CTUD
---
Tellerne teller stigende flanker. `CTU` teller opp, `CTD` teller ned, og `CTUD` gjør begge deler.

## Innganger og utganger

- `CU` / `CD : BOOL`: teller opp / ned på hver stigende flanke.
- `R : BOOL`: setter tellingen til 0 (`CTU`, `CTUD`).
- `LD : BOOL`: setter tellingen til `PV` (`CTD`, `CTUD`).
- `PV : INT`: forhåndsinnstilt verdi.
- `CV : INT`: tellingen nå.
- `Q`, `QU`, `QD : BOOL`: `CV >= PV` (`CTU`, `QU`) og `CV <= 0` (`CTD`, `QD`).

## CTU – tell opp

{{example CTU}}

## CTD – tell ned

{{example CTD}}

## CTUD – tell opp og ned

{{example CTUD}}

## Merknader

- Telleren reagerer på flanker, så et signal som står TRUE, telles én gang.
- Noen andre verktøy kaller inngangene `RESET` og `LOAD`. IEC 61131-3 og Procerion bruker `R` og `LD`.
- I Ladder kan telleren stå i en gren mellom kontaktene, eller etter grenene foran spolen. Dra den dit fra verktøykassen, eller bruk **+** i grenen.
