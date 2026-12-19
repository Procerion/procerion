---
title: Fonctions de texte (CONCAT, LEN …)
category: functions
keys: LEN, LEFT, RIGHT, MID, CONCAT, INSERT, DELETE, REPLACE, FIND, CHAR, WCHAR, USTRING, USTRING_TO_WSTRING, WSTRING_TO_USTRING
---
Les fonctions de texte assemblent, découpent et recherchent dans des valeurs `STRING`, par exemple pour composer des messages pour un afficheur ou un journal.

## Fonctions

- `CONCAT(A, B, …)` : A suivi de B et des autres. Sur le runtime Procerion, le résultat les contient tous (au moins 254 caractères).
- `LEN(S)` : le nombre de caractères.
- `LEFT(S, L)` / `RIGHT(S, L)` : les L premiers / derniers caractères.
- `MID(S, L, P)` : L caractères à partir de la position P (le premier caractère est en position 1).
- `FIND(S, T)` : la position de T dans S, 0 si absent.
- `INSERT`, `DELETE`, `REPLACE` : modifient une partie d’un texte.

## Exemple

{{example STRINGS}}

## Remarques

- Le texte s’écrit entre apostrophes : `'Pump 1'`.
- Une `STRING` a une longueur maximale fixe. Déclarez-en une plus longue si besoin, par exemple `STRING(200)`.
- `CHAR` et `WCHAR` contiennent un caractère (runtime Procerion) : `C : CHAR := 'A';`. Un caractère est une chaîne d’un caractère et s’utilise directement dans les fonctions de texte. `CHAR_TO_BYTE(C)` donne son code, `BYTE_TO_CHAR(65)` le caractère d’un code, `STRING_TO_CHAR(S)` le premier caractère de S et `CHAR_TO_STRING(C)` une chaîne. Le caractère 0 est une chaîne vide.
- `USTRING` contient du texte en UTF-8 (runtime Procerion) : `U : USTRING := 'Blåbær €';`. `LEN(U)` compte des octets : å et æ comptent 2, € 3. `USTRING_TO_WSTRING(U)` donne un caractère WSTRING par caractère (deux au-delà de U+FFFF, comme un emoji), et `WSTRING_TO_USTRING(W)` revient en arrière ; un caractère qui ne tient pas est omis entièrement. `USTRING_TO_ARRAY_OF_BYTE` donne les octets UTF-8. Watch affiche un USTRING comme un STRING.
