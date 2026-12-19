---
title: Sélection et limites (LIMIT, MAX, SEL …)
category: functions
keys: SEL, MAX, MIN, LIMIT, MUX
---
Les fonctions de sélection choisissent entre des valeurs : la plus grande ou la plus petite, une valeur maintenue dans des limites, ou une valeur parmi plusieurs selon une condition ou un numéro.

## Fonctions

- `MAX(a, b, …)` / `MIN(a, b, …)` : la plus grande / la plus petite valeur.
- `LIMIT(Min, Valeur, Max)` : la valeur, mais jamais sous `Min` ni au-dessus de `Max`.
- `SEL(G, A, B)` : `A` quand `G` est FALSE, `B` quand `G` est TRUE.
- `MUX(K, A, B, C, …)` : la valeur numéro `K`, comptée à partir de 0.

## Exemple

{{example SELECTION}}

## Remarques

- `LIMIT` est la façon habituelle de garder une consigne dans une plage sûre.
- Attention à l’ordre dans `SEL` : la valeur FALSE vient en premier.
