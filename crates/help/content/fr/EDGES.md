---
title: R_TRIG et F_TRIG (fronts)
category: blocks
keys: R_TRIG, F_TRIG
---
La détection de front donne une impulsion d’un cycle quand un signal change. `R_TRIG` réagit quand le signal passe de FALSE à TRUE (front montant), `F_TRIG` quand il passe de TRUE à FALSE (front descendant).

## Entrées et sorties

- `CLK : BOOL` : le signal surveillé.
- `Q : BOOL` : TRUE pendant exactement un cycle après le front.

## R_TRIG – front montant

{{example R_TRIG}}

## F_TRIG – front descendant

{{example F_TRIG}}

## Remarques

- Utilisez un front quand une action doit se produire une fois par appui, et non à chaque cycle tant que le bouton est enfoncé.
