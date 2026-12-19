---
title: CLASS
category: pou
keys: CLASS, END_CLASS, PUBLIC, PRIVATE, PROTECTED, INTERNAL
---
A class holds variables together with the methods and properties that work on them, but has no body of its own: you call its methods, not the instance. Classes extend each other and implement interfaces like function blocks.

## Syntax

```
CLASS C_Name EXTENDS C_Base IMPLEMENTS I_Name
VAR
    Variable : Type;
END_VAR
METHOD PUBLIC Name : Type
    ...
END_METHOD
END_CLASS
```

## Example

{{example CLASS}}

## Notes

- Use a class for a thing that is handled through its methods (a counter, a queue, a recipe); use a [[FUNCTION_BLOCK]] for logic that runs every scan with inputs and outputs.
- `VAR PUBLIC` makes a variable readable from outside; the compiler does not check `PRIVATE` and the other words on variables yet, so every variable can be reached.
- `ABSTRACT` and `FINAL` work as on function blocks, see [[METHOD]]. Interfaces: [[INTERFACE]].
- In Studio a class is its own object in the project tree (Add object → Class …), with its methods and properties under it.
- Classes need the Procerion Runtime: the build turns each class into a function block. A build for OpenPLC stops with a message.
