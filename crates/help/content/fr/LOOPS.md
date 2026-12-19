---
title: FOR, WHILE et REPEAT
category: statements
keys: FOR, TO, BY, DO, END_FOR, WHILE, END_WHILE, REPEAT, UNTIL, END_REPEAT, EXIT, CONTINUE
---
Les boucles répètent des instructions au sein d’un même cycle. `FOR` compte, `WHILE` teste avant chaque tour, et `REPEAT` teste après chaque tour.

## Syntaxe

```
FOR i := Début TO Fin BY Pas DO
    Instructions;
END_FOR;

WHILE Condition DO
    Instructions;
END_WHILE;

REPEAT
    Instructions;
UNTIL Condition
END_REPEAT;
```

## Exemple

{{example LOOPS}}

## Remarques

- Toute la boucle s’exécute dans un seul cycle. Une boucle sans fin arrête l’automate (chien de garde) ; veillez à ce que la condition devienne fausse.
- N’attendez pas une entrée dans une boucle. Utilisez plutôt une étape dans un [[CASE]], testée à nouveau au cycle suivant.
- `EXIT` quitte la boucle immédiatement.
