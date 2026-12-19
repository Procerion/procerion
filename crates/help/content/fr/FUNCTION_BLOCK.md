---
title: FUNCTION_BLOCK
category: pou
keys: FUNCTION_BLOCK, END_FUNCTION_BLOCK
---
Un bloc fonctionnel est une logique réutilisable avec mémoire. Chaque instance conserve ses propres variables entre les appels, si bien qu’un seul bloc peut commander de nombreux moteurs, vannes ou lampes.

## Syntaxe

```
FUNCTION_BLOCK Nom
VAR_INPUT
    Entrée : Type;
END_VAR
VAR_OUTPUT
    Sortie : Type;
END_VAR
VAR
    Interne : Type;
END_VAR
    Instructions;
END_FUNCTION_BLOCK
```

## Exemple

{{example FUNCTION_BLOCK}}

Pour l’utiliser, déclarez une instance et appelez-la à chaque cycle :

```
VAR
    Warning : FB_Blinker;
END_VAR
Warning(Enable := Alarm, Period := T#1S);
Lamp := Warning.Light;
```

## Remarques

- Appelez chaque instance une fois par cycle. Les entrées omises gardent leur dernière valeur.
- Les sorties se lisent avec `Instance.Sortie`.
- Les blocs standard comme [[TIMERS|TON]] et [[EDGES|R_TRIG]] sont aussi des blocs fonctionnels.
- Insérez l’exemple comme objet séparé (ou après `END_PROGRAM`), pas à l’intérieur d’un programme.
- Méthodes, héritage, propriétés et interfaces : [[METHOD]], [[PROPERTY]], [[INTERFACE]] ; un bloc sans corps propre est une [[CLASS]].
- En Ladder, un réseau peut appeler un bloc fonctionnel du projet, en ST ou en SFC (palette Function blocks, ou Propriétés → Block) : le courant du réseau va à l’une de ses entrées BOOL (ou EN), et l’une de ses sorties BOOL (ou ENO) commande les bobines. Les autres broches prennent une constante ou une variable ; les sorties sont copiées dans des variables après l’appel.
- Une fonction (FUNCTION) du projet peut aussi se placer dans une boîte Ladder, affichée (FUN) : elle n’a pas d’instance, chaque entrée a besoin d’une valeur (ou du courant, sur une entrée BOOL), et son résultat est la sortie OUT. Un résultat BOOL peut commander les bobines (Power out → OUT).
- Jusqu’à quatre boîtes peuvent se suivre dans un réseau (le + près de Boîte dans les Propriétés, ou la palette à nouveau) : chaque boîte reçoit le courant que la précédente fournit.
