---
title: UNION (mémoire partagée)
category: declarations
keys: UNION, END_UNION
---
Une `UNION` est un type dont tous les membres partagent la même mémoire. Le même motif de bits peut être lu sous différents types, par exemple deux registres Modbus comme un `REAL`.

## Syntaxe

```
TYPE U_Nom : UNION
    Membre1 : Type1;
    Membre2 : Type2;
END_UNION; END_TYPE
```

## Exemple

{{example UNION}}

## Remarques

- Tous les membres commencent à l’octet 0, et le type a la taille de son plus grand membre. L’ordre des octets est little-endian, comme sur l’automate : `Words[0]` correspond aux 16 bits de poids faible de `Value`.
- Un membre est un type élémentaire (BOOL, entier, chaîne de bits, REAL/LREAL) ou un `ARRAY` de ce type à bornes fixes. Les chaînes, structures et blocs fonctionnels ne peuvent pas être membres.
- Un seul membre peut avoir une valeur initiale, par exemple `Bits : DWORD := 16#3F800000;`.
- Lisez et écrivez un élément à la fois : `Register.Words[1]`, pas le tableau entier. Un accès aux bits comme `Register.Bits.%X3` et une union en sortie (`=>`) donnent une erreur avec son numéro de ligne.
- Une union peut figurer dans une structure, un tableau, un bloc fonctionnel et dans VAR_GLOBAL.
- UNION nécessite le runtime Procerion. OpenPLC compile avec STruC++ 0.7.0, et Studio arrête la compilation avec une explication. Watch affiche l’union sous forme de ses octets.
- Voir aussi [[TYPE]] et [[BYTE_ORDER]].
