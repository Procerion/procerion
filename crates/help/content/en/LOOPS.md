---
title: FOR, WHILE and REPEAT
category: statements
keys: FOR, TO, BY, DO, END_FOR, WHILE, END_WHILE, REPEAT, UNTIL, END_REPEAT, EXIT, CONTINUE
---
Loops repeat statements within one scan. `FOR` counts, `WHILE` tests before each round, and `REPEAT` tests after each round.

## Syntax

```
FOR i := Start TO End BY Step DO
    Statements;
END_FOR;

WHILE Condition DO
    Statements;
END_WHILE;

REPEAT
    Statements;
UNTIL Condition
END_REPEAT;
```

## Example

{{example LOOPS}}

## Notes

- The whole loop runs within one scan. A loop that never ends stops the controller (watchdog), so make sure the condition becomes false.
- Do not wait for an input inside a loop. Use a step in a [[CASE]] instead, which is tested again on the next scan.
- `EXIT` leaves the loop at once.
