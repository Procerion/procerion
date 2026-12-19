---
title: INTERFACE
category: pou
keys: INTERFACE, END_INTERFACE, IMPLEMENTS
---
Une interface énumère des méthodes (et des propriétés) sans code. Un bloc fonctionnel ou une classe qui cite l’interface après `IMPLEMENTS` promet de les avoir, et une variable du type de l’interface peut contenir n’importe quel bloc de ce genre. Une seule boucle peut alors démarrer une pompe, un ventilateur et une vanne de la même façon.

## Syntaxe

```
INTERFACE I_Nom
METHOD Nom : Type
VAR_INPUT
    Entree : Type;
END_VAR
END_METHOD
END_INTERFACE

FUNCTION_BLOCK FB_Nom IMPLEMENTS I_Nom
    (* les mêmes méthodes, avec du code *)
END_FUNCTION_BLOCK
```

## Exemple

{{example INTERFACE}}

Chaque élément de `Drives` contient un bloc différent ; `Drives[I].Start()` exécute la méthode du bloc qu’il contient.

## Tentative d’affectation ?=

`Cible ?= Source;` demande si le bloc derrière `Source` est du type de `Cible`. Si oui, `Cible` y fait référence ; sinon `Cible` vaut `NULL`. `Cible` est une interface ou un `REF_TO` vers un type de bloc, `Source` une interface ou une référence. Dans l’exemple, le premier entraînement est une pompe, le second non.

## Remarques

- Dans Studio, une interface est un objet à part dans l’arborescence du projet ; ajoutez les prototypes de méthodes depuis son menu.
- Studio vérifie que les méthodes d’un bloc ont le type de retour et les entrées que l’interface leur donne.
- Une variable d’interface qui ne contient rien vaut `NULL` ; une méthode appelée à travers elle est une erreur : sur le runtime Procerion, le programme s’arrête avec les sorties coupées et l’état ERROR. Vérifiez donc `<> NULL` lorsqu’elle peut être vide.
- Voir [[METHOD]] pour les méthodes et l’héritage, [[PROPERTY]] pour les propriétés et [[CLASS]] pour les classes.
- Les variables d’interface et `?=` nécessitent le runtime Procerion ; les compilations pour OpenPLC ne les ont pas.
