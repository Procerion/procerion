---
title: FUNCTION_BLOCK
category: pou
keys: FUNCTION_BLOCK, END_FUNCTION_BLOCK
---
A function block is reusable logic with memory. Every instance keeps its own variables between calls, so one block can control many motors, valves or lamps.

## Syntax

```
FUNCTION_BLOCK Name
VAR_INPUT
    Input : Type;
END_VAR
VAR_OUTPUT
    Output : Type;
END_VAR
VAR
    Internal : Type;
END_VAR
    Statements;
END_FUNCTION_BLOCK
```

## Example

{{example FUNCTION_BLOCK}}

Use it by declaring an instance and calling it every scan:

```
VAR
    Warning : FB_Blinker;
END_VAR
Warning(Enable := Alarm, Period := T#1S);
Lamp := Warning.Light;
```

## Notes

- Call each instance once per scan. Inputs you leave out keep their last value.
- Outputs are read with `Instance.Output`.
- Standard blocks such as [[TIMERS|TON]] and [[EDGES|R_TRIG]] are function blocks too.
- Insert the example as its own object (or after `END_PROGRAM`), not inside a program.
- Methods, inheritance, properties and interfaces: [[METHOD]], [[PROPERTY]], [[INTERFACE]]; a block without a body of its own is a [[CLASS]].
- In Ladder, a network can call a function block of the project, in ST or SFC (palette Function blocks, or Properties → Block): the network's power goes to one of its BOOL inputs (or EN), and one of its BOOL outputs (or ENO) drives the coils. The other pins take a constant or a variable; outputs are copied to variables after the call.
- A function (FUNCTION) of the project can stand in a Ladder box too, shown as (FUN): it has no instance, every input needs a value (or the power, on a BOOL input), and its result is the output OUT. A BOOL result can drive the coils (Power out → OUT).
- Up to four boxes can follow each other in one network (the + by Box in Properties, or the palette again): each box gets the power the box before it gives.
