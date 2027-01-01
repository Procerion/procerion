---
title: Sections VAR
category: declarations
keys: VAR, VAR_INPUT, VAR_OUTPUT, VAR_IN_OUT, VAR_GLOBAL, VAR_EXTERNAL, VAR_TEMP, END_VAR, CONSTANT, RETAIN, PERSISTENT, AT, VAR_CONFIG, VAR_ACCESS
---
Les variables sont déclarées dans des sections entre `VAR…` et `END_VAR`. La section détermine qui peut lire et écrire la variable.

## Syntaxe

```
VAR
    Nom : Type;
    Nom : Type := ValeurInitiale;
    Entrée AT %IX0.0 : BOOL;
END_VAR
```

## Sections

- `VAR` : variables locales. Dans les programmes et blocs fonctionnels, elles gardent leur valeur d’un cycle à l’autre.
- `VAR_INPUT` : entrées, fixées par l’appelant.
- `VAR_OUTPUT` : sorties, lues par l’appelant.
- `VAR_IN_OUT` : passées par référence ; le bloc lit et modifie la variable de l’appelant.
- `VAR_TEMP` : temporaires, repartent de la valeur initiale à chaque appel.
- `VAR_GLOBAL` / `VAR_EXTERNAL` : partagées par tout le projet.
- `VAR CONSTANT` : valeurs non modifiables. `VAR RETAIN` et `VAR PERSISTENT` : le runtime Procerion conserve les deux au redémarrage, au chargement et à la mise à jour, selon le chemin et le type. Ajouter un objet → Variables persistantes … crée une liste `VAR_GLOBAL PERSISTENT RETAIN`. Réinitialiser RETAIN … dans la carte Runtime de la connexion au runtime redonne à un programme arrêté ses valeurs initiales, y compris RETAIN et PERSISTENT, et supprime les valeurs enregistrées (runtime v0.59.0). Une telle liste affiche « Conservées par le runtime » au-dessus de l'éditeur : toutes les variables RETAIN et PERSISTENT que la dernière compilation conserve, y compris dans les instances de blocs fonctionnels (leurs chemins d'instance n'ont pas à figurer dans la liste, comme dans CODESYS).

## Exemple

{{example VAR}}

## Remarques

- `AT %IX`, `%QX`, `%IW`, `%QW` lient une variable à une entrée ou sortie du mappage d’E/S.
- `AT %I*`, `%Q*` ou `%M*` laisse l’adresse ouverte : `VAR_CONFIG` la donne par instance, après la ressource et l’instance de programme (la ressource peut être omise). `VAR_CONFIG` peut aussi donner à une instance sa propre valeur initiale. Demande le runtime Procerion ; la valeur initiale est posée au premier passage du programme, et `VAR_ACCESS` (`Nom : MainInstance.Level : REAL READ_ONLY;` ou `READ_WRITE`) entre dans la configuration des symboles de l’automate à la compilation : la passerelle IHM de l’automate peut lire le chemin, ou aussi l’écrire avec `READ_WRITE` (seulement quand l’automate a une configuration des symboles).

  ```
  Valve AT %Q* : BOOL;                       (* dans le bloc fonctionnel Pump *)
  VAR_CONFIG
      Res0.Main.P1.Valve AT %QX0.3 : BOOL;
      Res0.Main.P1.Limit : INT := 40;
  END_VAR
  ```
- Les types sont décrits sous [[DATATYPES]], [[ARRAY]] et [[TYPE]].
