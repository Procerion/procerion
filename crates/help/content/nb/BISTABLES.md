---
title: SR og RS (vipper)
category: blocks
keys: SR, RS
---
En vippe husker en tilstand: én inngang setter utgangen, en annen nullstiller den. Forskjellen er hvilken inngang som vinner når begge er TRUE.

## Innganger og utganger

- `SR`: `S1` setter, `R` nullstiller, sett vinner.
- `RS`: `S` setter, `R1` nullstiller, nullstill vinner.
- `Q1 : BOOL`: den lagrede tilstanden.

## SR – settdominant

{{example SR}}

## RS – nullstilldominant

{{example RS}}

## Merknader

- For start/stopp av motorer er `RS` det trygge valget: stoppknappen vinner.
