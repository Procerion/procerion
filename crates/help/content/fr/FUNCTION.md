---
title: FUNCTION
category: pou
keys: FUNCTION, END_FUNCTION, RETURN
---
Une fonction calcule un résultat à partir de ses entrées et n’a pas de mémoire : les mêmes entrées donnent toujours le même résultat. Utilisez-la pour des calculs comme la mise à l’échelle, les limites et les conversions.

## Syntaxe

```
FUNCTION Nom : TypeRésultat
VAR_INPUT
    Entrée : Type;
END_VAR
    Nom := Expression;
END_FUNCTION
```

Le résultat est affecté au nom de la fonction. `RETURN` termine la fonction plus tôt.

## Exemple

{{example FUNCTION}}

Appel dans une expression : `Value := Scale(Raw := Input, RawMax := 32767, Low := 0.0, High := 100.0);`

## Remarques

- Une fonction n’a pas d’instance et ne peut pas garder de valeurs entre deux appels. Utilisez un [[FUNCTION_BLOCK]] quand il faut mémoriser quelque chose (temporisations, fronts, états).
- Insérez l’exemple comme objet séparé (ou après `END_PROGRAM`), pas à l’intérieur d’un programme.
