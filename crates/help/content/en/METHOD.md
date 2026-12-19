---
title: METHOD and inheritance
category: pou
keys: METHOD, END_METHOD, THIS, SUPER, EXTENDS, OVERRIDE, ABSTRACT, FINAL
---
A method is a named piece of code inside a function block or class, called with `Instance.Method(...)`. It can read and change the variables of its instance. A block that `EXTENDS` another has its variables and methods, and can replace a method with its own (`OVERRIDE`).

## Syntax

```
FUNCTION_BLOCK FB_Base
METHOD PUBLIC Name : Type
VAR_INPUT
    Input : Type;
END_VAR
    Statements;
    Name := Result;
END_METHOD
END_FUNCTION_BLOCK

FUNCTION_BLOCK FB_Special EXTENDS FB_Base
METHOD PUBLIC OVERRIDE Name : Type
    ...
END_METHOD
END_FUNCTION_BLOCK
```

## Example

{{example METHOD}}

`FB_SlowValve` never opens more than 80 %: its `Open` limits the request and passes it on to the method of `FB_Valve` with `SUPER.Open(...)`.

## Words

- `THIS.Variable` is the instance's own variable; `THIS` can be left out when the name is clear.
- `SUPER.Method()` calls the method of the block this one extends; `SUPER()` runs that block's body.
- `ABSTRACT` on a block: it cannot have instances of its own, only blocks that extend it. `ABSTRACT` on a method: no code, every block that extends it must give it.
- `FINAL` on a block: no other block can extend it. On a method: it cannot be overridden.
- `PUBLIC`, `PRIVATE`, `PROTECTED` and `INTERNAL` say who may call a method.

## Notes

- A method without a return type is called as a statement: `Valve.Close();`.
- Variables in a method's own `VAR` start again at every call.
- In Studio a method is its own object under its block in the project tree (right-click the block: Add method…).
- A method must not be named like an operator or standard function (`ADD`, `MIN` …), and a variable of the program should not have the same name as a method of a block it uses.
- `SUPER` needs the Procerion Runtime.
