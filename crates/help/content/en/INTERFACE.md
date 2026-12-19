---
title: INTERFACE
category: pou
keys: INTERFACE, END_INTERFACE, IMPLEMENTS
---
An interface lists methods (and properties) without code. A function block or class that names the interface after `IMPLEMENTS` promises to have them, and a variable of the interface type can hold any such block. One loop can then start a pump, a fan and a valve alike.

## Syntax

```
INTERFACE I_Name
METHOD Name : Type
VAR_INPUT
    Input : Type;
END_VAR
END_METHOD
END_INTERFACE

FUNCTION_BLOCK FB_Name IMPLEMENTS I_Name
    (* the same methods, with code *)
END_FUNCTION_BLOCK
```

## Example

{{example INTERFACE}}

Each element of `Drives` holds a different block; `Drives[I].Start()` runs the method of the block it holds.

## Assignment attempt ?=

`Target ?= Source;` asks whether the block behind `Source` has the type of `Target`. If it has, `Target` refers to it; if not, `Target` is `NULL`. `Target` is an interface or a `REF_TO` a block type, `Source` an interface or a reference. In the example the first drive is a pump, the second is not.

## Notes

- In Studio an interface is its own object in the project tree; add method prototypes from its menu.
- Studio checks that the methods of a block have the return type and inputs the interface gives them.
- An interface variable that holds nothing is `NULL`; a method called through it is a fault: on the Procerion runtime the program stops with the outputs off and the state ERROR, so check `<> NULL` when it may be empty.
- See [[METHOD]] for methods and inheritance, [[PROPERTY]] for properties and [[CLASS]] for classes.
- Interface variables and `?=` need the Procerion Runtime; OpenPLC builds do not have them.
