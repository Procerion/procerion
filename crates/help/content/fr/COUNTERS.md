---
title: CTU, CTD et CTUD (compteurs)
category: blocks
keys: CTU, CTD, CTUD
---
Les compteurs comptent les fronts montants. `CTU` compte, `CTD` décompte, et `CTUD` fait les deux.

## Entrées et sorties

- `CU` / `CD : BOOL` : compte / décompte à chaque front montant.
- `R : BOOL` : remet le compteur à 0 (`CTU`, `CTUD`).
- `LD : BOOL` : charge le compteur avec `PV` (`CTD`, `CTUD`).
- `PV : INT` : la valeur de consigne.
- `CV : INT` : la valeur actuelle.
- `Q`, `QU`, `QD : BOOL` : `CV >= PV` (`CTU`, `QU`) et `CV <= 0` (`CTD`, `QD`).

## CTU – comptage

{{example CTU}}

## CTD – décomptage

{{example CTD}}

## CTUD – comptage et décomptage

{{example CTUD}}

## Remarques

- Le compteur réagit aux fronts ; un signal qui reste TRUE n’est compté qu’une fois.
- Certains autres outils appellent ces entrées `RESET` et `LOAD`. La CEI 61131-3 et Procerion utilisent `R` et `LD`.
- En Ladder, le compteur peut se placer dans une branche parmi les contacts, ou après les branches devant la bobine. Faites-le glisser depuis la boîte à outils, ou utilisez **+** dans la branche.
