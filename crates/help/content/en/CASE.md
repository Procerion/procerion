---
title: CASE
category: statements
keys: CASE, OF, END_CASE
---
`CASE` chooses statements from the value of an integer or enumeration. It is the usual way to write step sequences (state machines).

## Syntax

```
CASE Selector OF
    1:
        Statements;
    2, 3:
        Statements;
    10..20:
        Statements;
ELSE
    Statements;
END_CASE;
```

## Example

{{example CASE}}

## Notes

- Values can be listed (`2, 3`) or given as ranges (`10..20`).
- `ELSE` runs when no value matches.
- With an enumeration from [[TYPE]] the steps get names instead of numbers.
