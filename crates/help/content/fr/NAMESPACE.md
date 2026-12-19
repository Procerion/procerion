---
title: NAMESPACE et USING
category: pou
keys: NAMESPACE, END_NAMESPACE, USING
---
Un espace de noms donne à ses POU et à ses types un nom de famille, si bien que deux bibliothèques peuvent avoir chacune un `Volume` sans conflit. Hors de l’espace de noms, on écrit le nom complet, `Tank.Volume` ; avec `USING Tank;`, le nom court suffit.

## Syntaxe

```
NAMESPACE Name
    FUNCTION, FUNCTION_BLOCK, CLASS, INTERFACE, PROGRAM, TYPE …
END_NAMESPACE

USING Name;
```

## Exemple

{{example NAMESPACE}}

## Remarques

- À l’intérieur d’un espace de noms, ses éléments s’atteignent par le nom court. Les espaces de noms s’imbriquent (`NAMESPACE A NAMESPACE B …` ou `NAMESPACE A.B`) ; le nom complet est alors `A.B.Nom`.
- `USING` juste après l’en-tête d’une POU vaut pour cette POU ; dans un espace de noms, pour le reste de celui-ci ; en tête du source, pour le reste du fichier. Plusieurs espaces : `USING A, B.C;`.
- Les types fonctionnent de même : `R : Plant.Reading;` et `Plant.Mode#Auto`.
- Les espaces de noms demandent le runtime Procerion. La compilation donne à chaque élément un nom plat avec deux soulignés (`Tank__Volume`), que Watch et la table des symboles affichent pour les types.
