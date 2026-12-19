---
title: METHOD et héritage
category: pou
keys: METHOD, END_METHOD, THIS, SUPER, EXTENDS, OVERRIDE, ABSTRACT, FINAL
---
Une méthode est un morceau de code nommé dans un bloc fonctionnel ou une classe, appelé avec `Instance.Methode(...)`. Elle peut lire et modifier les variables de son instance. Un bloc qui en étend un autre avec `EXTENDS` en a les variables et les méthodes, et peut remplacer une méthode par la sienne (`OVERRIDE`).

## Syntaxe

```
FUNCTION_BLOCK FB_Base
METHOD PUBLIC Nom : Type
VAR_INPUT
    Entree : Type;
END_VAR
    Instructions;
    Nom := Resultat;
END_METHOD
END_FUNCTION_BLOCK

FUNCTION_BLOCK FB_Special EXTENDS FB_Base
METHOD PUBLIC OVERRIDE Nom : Type
    ...
END_METHOD
END_FUNCTION_BLOCK
```

## Exemple

{{example METHOD}}

`FB_SlowValve` n’ouvre jamais à plus de 80 % : son `Open` limite la demande et la transmet à la méthode de `FB_Valve` avec `SUPER.Open(...)`.

## Mots

- `THIS.Variable` est la variable propre de l’instance ; `THIS` peut être omis quand le nom est clair.
- `SUPER.Methode()` appelle la méthode du bloc étendu ; `SUPER()` exécute le corps de ce bloc.
- `ABSTRACT` sur un bloc : il ne peut pas avoir d’instances propres, seulement des blocs qui l’étendent. `ABSTRACT` sur une méthode : pas de code, chaque bloc qui l’étend doit la fournir.
- `FINAL` sur un bloc : aucun autre bloc ne peut l’étendre. Sur une méthode : elle ne peut pas être redéfinie.
- `PUBLIC`, `PRIVATE`, `PROTECTED` et `INTERNAL` disent qui peut appeler une méthode.

## Remarques

- Une méthode sans type de retour s’appelle comme une instruction : `Valve.Close();`.
- Les variables du `VAR` propre d’une méthode repartent à chaque appel.
- Dans Studio, une méthode est un objet à part sous son bloc dans l’arborescence du projet (clic droit sur le bloc : Add method…).
- Une méthode ne doit pas porter le nom d’un opérateur ou d’une fonction standard (`ADD`, `MIN` …), et une variable du programme ne devrait pas avoir le même nom qu’une méthode d’un bloc qu’il utilise.
- `SUPER` nécessite le runtime Procerion.
