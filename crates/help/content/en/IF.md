---
title: IF
category: statements
keys: IF, THEN, ELSIF, ELSE, END_IF
---
`IF` runs statements only when a condition is true. `ELSIF` tests further conditions, and `ELSE` covers everything else.

## Syntax

```
IF Condition THEN
    Statements;
ELSIF OtherCondition THEN
    Statements;
ELSE
    Statements;
END_IF;
```

## Example

{{example IF}}

## Notes

- The conditions are tested from the top, and only the first true branch runs.
- For many fixed values of one variable, [[CASE]] is easier to read.
