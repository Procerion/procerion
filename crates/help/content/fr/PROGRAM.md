---
title: PROGRAM
category: pou
keys: PROGRAM, END_PROGRAM
---
Un programme est le niveau supérieur de l’application. Une tâche l’appelle de façon cyclique (à chaque cycle), et ses variables conservent leurs valeurs d’un cycle à l’autre.

## Syntaxe

```
PROGRAM Nom
VAR
    Variable : Type;
END_VAR
    Instructions;
END_PROGRAM
```

## Exemple

{{example PROGRAM}}

## Remarques

- Un projet Studio contient un programme nommé `Main` que la tâche exécute. Placez-y la logique ou appelez-y des blocs fonctionnels.
- Les entrées et sorties sont liées par des adresses `AT %IX…`/`%QX…`, voir [[VAR]].
- La logique réutilisable se place dans un [[FUNCTION_BLOCK]] ou une [[FUNCTION]], pas dans des programmes supplémentaires.
- «Ajouter un objet → Programme…» demande dans quelle tâche le nouveau programme s'exécute. Un programme qu'aucune tâche n'appelle ne s'exécute que si vous le compilez seul ; sa page a alors un lien qui le met dans une tâche.
