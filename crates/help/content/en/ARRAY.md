---
title: ARRAY
category: declarations
keys: ARRAY
---
An array holds several values of the same type under one name. Each element is reached with an index in square brackets.

## Syntax

```
Name : ARRAY[Low..High] OF Type;
Name : ARRAY[Low..High] OF Type := [Value, Value, ...];
```

## Example

{{example ARRAY}}

## Notes

- The index must stay between the bounds. An index outside them is a fault at run time: on the Procerion runtime the program stops with the outputs off and the state ERROR, and the message names the task.
- A [[LOOPS|FOR loop]] is the usual way to go through all elements.
