---
title: Ordre des octets et contrôles (TO_BIG_ENDIAN, IS_VALID, ASSERT)
category: functions
keys: TO_BIG_ENDIAN, TO_LITTLE_ENDIAN, FROM_BIG_ENDIAN, FROM_LITTLE_ENDIAN, IS_VALID, IS_VALID_BCD, ASSERT
---
Les appareils d’un bus ne rangent pas toujours les nombres dans le même ordre d’octets, et un calcul peut donner une valeur qui n’est pas un nombre. Ces fonctions inversent les octets et contrôlent les valeurs.

## Ordre des octets

- `TO_BIG_ENDIAN(x)` donne `x` avec l’octet de poids fort en premier, comme Modbus et la plupart des réseaux l’envoient ; `FROM_BIG_ENDIAN(x)` relit une telle valeur.
- `TO_LITTLE_ENDIAN(x)` et `FROM_LITTLE_ENDIAN(x)` font de même avec l’octet de poids faible en premier.
- Elles fonctionnent sur tous les types entiers, binaires et à virgule flottante et rendent le même type.

## Contrôles

- `IS_VALID(x)` est FALSE pour un `REAL` ou un `LREAL` qui n’est pas un nombre (NaN) ou qui est infini, par exemple après une division par zéro.
- `IS_VALID_BCD(x)` est FALSE quand un chiffre de la chaîne de bits dépasse 9.
- `ASSERT(condition)` rend la condition. Quand elle n’est pas vraie, le runtime l’écrit dans son journal, une fois par endroit du programme ; le programme continue.

## Exemple

{{example BYTE_ORDER}}

## Remarques

- Ces fonctions viennent avec le runtime Procerion (v0.32.1 ou plus récent) ; une compilation pour OpenPLC ne les a pas.
