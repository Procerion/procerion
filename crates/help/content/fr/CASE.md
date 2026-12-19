---
title: CASE
category: statements
keys: CASE, OF, END_CASE
---
`CASE` choisit des instructions selon la valeur d’un entier ou d’une énumération. C’est la façon habituelle d’écrire des séquences d’étapes (machines d’état).

## Syntaxe

```
CASE Sélecteur OF
    1:
        Instructions;
    2, 3:
        Instructions;
    10..20:
        Instructions;
ELSE
    Instructions;
END_CASE;
```

## Exemple

{{example CASE}}

## Remarques

- Les valeurs peuvent être listées (`2, 3`) ou données sous forme de plages (`10..20`).
- `ELSE` s’exécute quand aucune valeur ne correspond.
- Avec une énumération de [[TYPE]], les étapes ont des noms au lieu de numéros.
