---
title: TON, TOF et TP (temporisations)
category: blocks
keys: TON, TOF, TP
---
Les temporisations mesurent le temps avec les entrées `IN` et `PT` (durée de consigne). `TON` retarde l’enclenchement, `TOF` retarde le déclenchement, et `TP` produit une impulsion de durée fixe.

## Entrées et sorties

- `IN : BOOL` : démarre la temporisation.
- `PT : TIME` : la durée, par exemple `T#5S`.
- `Q : BOOL` : la sortie.
- `ET : TIME` : le temps écoulé.

## TON – retard à l’enclenchement

`Q` passe à TRUE quand `IN` est resté TRUE pendant `PT`, et à FALSE dès que `IN` passe à FALSE.

{{example TON}}

## TOF – retard au déclenchement

`Q` passe à TRUE en même temps que `IN` et reste TRUE pendant `PT` après que `IN` est repassé à FALSE.

{{example TOF}}

## TP – impulsion

Un front montant sur `IN` produit sur `Q` une impulsion d’exactement `PT`, quelle que soit la durée de `IN`.

{{example TP}}

## Remarques

- Déclarez une instance par temporisation et appelez-la à chaque cycle ; une temporisation non appelée ne tourne pas.
- En Ladder, la temporisation peut se placer dans une branche parmi les contacts, ou après les branches avant la bobine. Glissez-la depuis la boîte à outils, ou utilisez **+** dans la branche.
