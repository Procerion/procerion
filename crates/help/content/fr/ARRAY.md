---
title: ARRAY
category: declarations
keys: ARRAY
---
Un tableau contient plusieurs valeurs du même type sous un seul nom. Chaque élément est atteint par un indice entre crochets.

## Syntaxe

```
Nom : ARRAY[Min..Max] OF Type;
Nom : ARRAY[Min..Max] OF Type := [Valeur, Valeur, ...];
```

## Exemple

{{example ARRAY}}

## Remarques

- L’indice doit rester dans les bornes. Un indice hors bornes est une erreur à l’exécution : sur le runtime Procerion, le programme s’arrête avec les sorties coupées et l’état ERROR, et le message nomme la tâche.
- Une [[LOOPS|boucle FOR]] est la façon habituelle de parcourir tous les éléments.
