---
title: Utvalg og grenser (LIMIT, MAX, SEL …)
category: functions
keys: SEL, MAX, MIN, LIMIT, MUX
---
Utvalgsfunksjonene velger mellom verdier: den største eller minste, en verdi holdt innenfor grenser, eller én av flere verdier valgt med en betingelse eller et tall.

## Funksjoner

- `MAX(a, b, …)` / `MIN(a, b, …)`: den største / minste verdien.
- `LIMIT(Min, Verdi, Maks)`: verdien, men aldri under `Min` eller over `Maks`.
- `SEL(G, A, B)`: `A` når `G` er FALSE, `B` når `G` er TRUE.
- `MUX(K, A, B, C, …)`: verdi nummer `K`, regnet fra 0.

## Eksempel

{{example SELECTION}}

## Merknader

- `LIMIT` er den vanlige måten å holde et settpunkt innenfor et trygt område.
- Legg merke til rekkefølgen i `SEL`: FALSE-verdien kommer først.
