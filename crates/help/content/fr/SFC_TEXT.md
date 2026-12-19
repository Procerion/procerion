---
title: SFC en texte
category: pou
keys: INITIAL_STEP, STEP, END_STEP, TRANSITION, END_TRANSITION, ACTION, END_ACTION, FROM
---
Un diagramme fonctionnel séquentiel peut s’écrire en texte dans un PROGRAM ou un FUNCTION_BLOCK : des étapes avec leurs actions, des transitions avec leurs conditions et les instructions des actions. Le diagramme démarre à l’INITIAL_STEP.

## Syntaxe

```
INITIAL_STEP Name : Action(N); Variable(S); END_STEP
STEP Name : Action(L, T#5s); END_STEP
TRANSITION [(PRIORITY := n)] FROM Step TO Step := Condition; END_TRANSITION
TRANSITION FROM (A, B) TO (C, D) := Condition; END_TRANSITION
ACTION Name :
    Statements
END_ACTION
```

## Exemple

{{example SFC_TEXT}}

## Remarques

- Qualificatifs : N (ou aucun) tant que l’étape est active, S positionné jusqu’à un R, R remise à zéro, P ou P1 une fois à l’entrée, P0 une fois à la sortie, et avec une durée L (au plus), D (après), SD, DS et SL.
- Une association dont le nom n’est pas une ACTION pilote cette variable BOOL : `Pump(N)`.
- `Etape.X` vaut TRUE tant que l’étape est active et `Etape.T` sa durée. `Action.Q` vaut TRUE tant que l’action est active.
- Après avoir été active, une action s’exécute encore une fois avec `Action.Q` à FALSE (dernier passage), comme le veut la norme. Une action impulsionnelle (P, P1, P0) s’exécute donc deux fois : testez `Action.Q` pour ce qui ne doit arriver qu’une fois.
- Plusieurs transitions depuis une étape : celle de plus petite PRIORITY, sinon la première écrite, est franchie. `FROM (A, B) TO (C, D)` sépare et rejoint des branches parallèles.
- Demande le runtime Procerion. Studio a aussi un éditeur SFC graphique ; les deux deviennent du ST de la même façon.
- Dans l’éditeur graphique, un diagramme peut avoir une réinitialisation (Reset, sans rien de sélectionné) : une expression BOOL qui maintient le diagramme dans son étape initiale tant qu’elle vaut TRUE, comme SFCInit dans CODESYS. Le modèle Home brewery (SFC) l’utilise pour Abort.
