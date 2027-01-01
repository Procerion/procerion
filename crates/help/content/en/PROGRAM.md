---
title: PROGRAM
category: pou
keys: PROGRAM, END_PROGRAM
---
A program is the top level of the application. A task calls it cyclically (every scan), and its variables keep their values between scans.

## Syntax

```
PROGRAM Name
VAR
    Variable : Type;
END_VAR
    Statements;
END_PROGRAM
```

## Example

{{example PROGRAM}}

## Notes

- A Studio project has a program called `Main` that the task runs. Put the logic there or call function blocks from it.
- Inputs and outputs are bound with `AT %IX…`/`%QX…` addresses, see [[VAR]].
- Reusable logic belongs in a [[FUNCTION_BLOCK]] or a [[FUNCTION]], not in extra programs.
- «Add object → Program…» asks which task the new program runs in. A program no task calls runs only when you build it on its own; its page then has a link that puts it in a task.
