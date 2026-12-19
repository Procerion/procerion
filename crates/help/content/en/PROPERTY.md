---
title: PROPERTY
category: pou
keys: PROPERTY, END_PROPERTY, GET, END_GET, SET, END_SET
---
A property looks like a variable from outside (`Tank.Percent := 50.0;`), but reading it runs its `GET` code and writing it runs its `SET` code. It can convert units, check a value or work out a result from other variables.

## Syntax

```
PROPERTY PUBLIC Name : Type
GET
    Name := Value;
END_GET
SET
    Variable := Name;
END_SET
END_PROPERTY
```

## Example

{{example PROPERTY}}

The tank keeps its level in millimetres; `Percent` shows and takes it in percent of 2000 mm, and `Full` is read-only.

## Notes

- Inside `GET` the property's name is the value to give back; inside `SET` it is the value written.
- A property with only `GET` can be read but not written; one with only `SET` can only be written.
- An interface can list properties too; a block that implements it must have them with the same type.
- In Studio a property is its own object under its block (right-click the block: Add property…).
- See [[METHOD]] and [[CLASS]].
