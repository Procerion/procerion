---
title: IF
category: statements
keys: IF, THEN, ELSIF, ELSE, END_IF
---
`IF` exécute des instructions seulement quand une condition est vraie. `ELSIF` teste d’autres conditions, et `ELSE` couvre tout le reste.

## Syntaxe

```
IF Condition THEN
    Instructions;
ELSIF AutreCondition THEN
    Instructions;
ELSE
    Instructions;
END_IF;
```

## Exemple

{{example IF}}

## Remarques

- Les conditions sont testées depuis le haut, et seule la première branche vraie est exécutée.
- Pour de nombreuses valeurs fixes d’une même variable, [[CASE]] est plus lisible.
