---
title: PROPERTY
category: pou
keys: PROPERTY, END_PROPERTY, GET, END_GET, SET, END_SET
---
Une propriété ressemble à une variable vue de l’extérieur (`Tank.Percent := 50.0;`), mais la lire exécute son code `GET` et l’écrire exécute son code `SET`. Elle peut convertir des unités, vérifier une valeur ou calculer un résultat à partir d’autres variables.

## Syntaxe

```
PROPERTY PUBLIC Nom : Type
GET
    Nom := Valeur;
END_GET
SET
    Variable := Nom;
END_SET
END_PROPERTY
```

## Exemple

{{example PROPERTY}}

Le réservoir garde son niveau en millimètres ; `Percent` l’affiche et le reçoit en pourcentage de 2000 mm, et `Full` est en lecture seule.

## Remarques

- Dans `GET`, le nom de la propriété est la valeur rendue ; dans `SET`, c’est la valeur écrite.
- Une propriété avec seulement `GET` peut être lue mais pas écrite ; une avec seulement `SET` peut seulement être écrite.
- Une interface peut aussi énumérer des propriétés ; un bloc qui l’implémente doit les avoir avec le même type.
- Dans Studio, une propriété est un objet à part sous son bloc (clic droit sur le bloc : Add property…).
- Voir [[METHOD]] et [[CLASS]].
