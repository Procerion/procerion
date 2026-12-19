---
title: NAMESPACE and USING
category: pou
keys: NAMESPACE, END_NAMESPACE, USING
---
A namespace gives its POUs and types a family name, so two libraries can both have a `Volume` without a clash. Outside the namespace you write the full name, `Tank.Volume`; with `USING Tank;` the short name is enough.

## Syntax

```
NAMESPACE Name
    FUNCTION, FUNCTION_BLOCK, CLASS, INTERFACE, PROGRAM, TYPE …
END_NAMESPACE

USING Name;
```

## Example

{{example NAMESPACE}}

## Notes

- Inside a namespace its own elements are reached by the short name. Namespaces can be nested (`NAMESPACE A NAMESPACE B …`, or `NAMESPACE A.B`), and the full name is then `A.B.Name`.
- `USING` right after the header of a POU applies to that POU; in a namespace to the rest of it; at the top of the source to the rest of the file. Several namespaces: `USING A, B.C;`.
- Types work the same way: `R : Plant.Reading;` and `Plant.Mode#Auto`.
- Namespaces need the Procerion Runtime. The build gives each element a flat name with two underscores (`Tank__Volume`), which is what Watch and the symbol table show for types.
