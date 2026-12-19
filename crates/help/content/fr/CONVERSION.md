---
title: Conversion de type (INT_TO_REAL …)
category: functions
keys: *_TO_*, TRUNC, TRUNC_*
---
Les fonctions de conversion transforment une valeur d’un type de données en un autre. Leur nom suit le modèle `SOURCE_TO_CIBLE`, par exemple `INT_TO_REAL` ou `REAL_TO_INT`.

## Syntaxe

```
Cible := SOURCE_TO_CIBLE(Valeur);
```

## Exemple

{{example CONVERSION}}

## Remarques

- Les types ne se mélangent jamais automatiquement ; un `INT` et un `REAL` ne peuvent être additionnés qu’après conversion de l’un d’eux.
- `REAL_TO_INT` arrondit à l’entier le plus proche. `TRUNC` supprime les décimales.
- `TRUNC_INT(x)`, `TRUNC_DINT(x)` et les autres fonctions `TRUNC_` suppriment les décimales et donnent ce type entier (runtime Procerion v0.32.1 ou plus récent).
- Une valeur qui ne tient pas dans le type cible (par exemple 40000 dans un `INT`) donne un résultat faux. Choisissez un type plus grand comme `DINT`.
- Les types sont décrits sous [[DATATYPES]].
