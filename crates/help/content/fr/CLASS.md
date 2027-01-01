---
title: CLASS
category: pou
keys: CLASS, END_CLASS, PUBLIC, PRIVATE, PROTECTED, INTERNAL
---
Une classe réunit des variables et les méthodes et propriétés qui travaillent dessus, mais n’a pas de corps propre : on appelle ses méthodes, pas l’instance. Les classes s’étendent les unes les autres et implémentent des interfaces comme les blocs fonctionnels.

## Syntaxe

```
CLASS C_Nom EXTENDS C_Base IMPLEMENTS I_Nom
VAR
    Variable : Type;
END_VAR
METHOD PUBLIC Nom : Type
    ...
END_METHOD
END_CLASS
```

## Exemple

{{example CLASS}}

## Remarques

- Utilisez une classe pour une chose manipulée par ses méthodes (un compteur, une file, une recette) et un [[FUNCTION_BLOCK]] pour une logique qui s’exécute à chaque cycle avec des entrées et des sorties.
- `VAR PUBLIC` rend une variable lisible de l’extérieur ; le compilateur ne vérifie pas encore `PRIVATE` et les autres mots sur les variables, donc toutes les variables sont accessibles.
- `ABSTRACT` et `FINAL` fonctionnent comme sur les blocs fonctionnels, voir [[METHOD]]. Interfaces : [[INTERFACE]].
- Dans Studio, une classe est un objet à part dans l’arborescence du projet (Ajouter un objet → Classe …), avec ses méthodes et propriétés en dessous.
- Les classes nécessitent le runtime Procerion : la compilation transforme chaque classe en bloc fonctionnel. Une compilation pour OpenPLC s’arrête avec un message.
