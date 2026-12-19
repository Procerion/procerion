---
title: SR et RS (bascules)
category: blocks
keys: SR, RS
---
Une bascule mémorise un état : une entrée active la sortie, une autre la désactive. La différence tient à l’entrée prioritaire quand les deux sont TRUE.

## Entrées et sorties

- `SR` : `S1` active, `R` désactive, l’activation est prioritaire.
- `RS` : `S` active, `R1` désactive, la désactivation est prioritaire.
- `Q1 : BOOL` : l’état mémorisé.

## SR – activation prioritaire

{{example SR}}

## RS – désactivation prioritaire

{{example RS}}

## Remarques

- Pour la marche/arrêt de moteurs, `RS` est le choix sûr : le bouton d’arrêt est prioritaire.
