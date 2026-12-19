---
title: Fonctions de date et d’heure (CONCAT_DATE, SPLIT_DT …)
category: functions
keys: CONCAT_DATE, CONCAT_TOD, CONCAT_DT, SPLIT_DATE, SPLIT_TOD, SPLIT_DT, DAY_OF_WEEK, ADD_TOD_TIME, ADD_DT_TIME, SUB_DATE_DATE, SUB_TOD_TIME, SUB_TOD_TOD, SUB_DT_TIME, SUB_DT_DT
---
Ces fonctions construisent des dates et des heures à partir de nombres, les décomposent et calculent avec elles. `ADD_TIME`, `SUB_TIME`, `MUL_TIME`, `DIV_TIME` et `CONCAT_DATE_TOD` existent aussi.

## Construire et décomposer

- `CONCAT_DATE(année, mois, jour)` donne un `DATE`, `CONCAT_TOD(heure, minute, seconde, milliseconde)` un `TOD`, `CONCAT_DT(année, mois, jour, heure, minute, seconde, milliseconde)` un `DT`.
- `SPLIT_DATE(date, année, mois, jour)`, `SPLIT_TOD(tod, heure, minute, seconde, milliseconde)` et `SPLIT_DT(dt, année, mois, jour, heure, minute, seconde, milliseconde)` écrivent les parties dans les variables après le premier argument.
- `DAY_OF_WEEK(date)` : 0 est dimanche, 6 samedi.

## Calculer

- `ADD_TOD_TIME`, `SUB_TOD_TIME` : une heure plus ou moins un `TIME` ; après minuit, on recommence.
- `ADD_DT_TIME`, `SUB_DT_TIME` : une date et heure plus ou moins un `TIME`.
- `SUB_DATE_DATE`, `SUB_TOD_TOD`, `SUB_DT_DT` : le `TIME` entre deux valeurs du même genre.

## Exemple

{{example DATE_TIME}}

## Remarques

- Les nombres peuvent être de n’importe quel type entier.
- Les fonctions SPLIT_ prennent leurs sorties dans l’ordre ou par nom (`YEAR => y`), et une sortie peut être une variable globale (Procerion Runtime v0.34.0 ou plus récent). Appelez-les comme une instruction ; avec les noms, les sorties inutiles peuvent être omises.
- Ces fonctions viennent avec le runtime Procerion (v0.32.1 ou plus récent) ; une compilation pour OpenPLC ne les a pas.
