---
title: SFC in text
category: pou
keys: INITIAL_STEP, STEP, END_STEP, TRANSITION, END_TRANSITION, ACTION, END_ACTION, FROM
---
A sequential function chart can be written as text in a PROGRAM or FUNCTION_BLOCK: steps with their actions, transitions with conditions, and the actions' statements. The chart starts in the INITIAL_STEP.

## Syntax

```
INITIAL_STEP Name : Action(N); Variable(S); END_STEP
STEP Name : Action(L, T#5s); END_STEP
TRANSITION [(PRIORITY := n)] FROM Step TO Step := Condition; END_TRANSITION
TRANSITION FROM (A, B) TO (C, D) := Condition; END_TRANSITION
ACTION Name :
    Statements
END_ACTION
```

## Example

{{example SFC_TEXT}}

## Notes

- Qualifiers: N (or none) while the step is active, S set until an R, R reset, P or P1 once on entry, P0 once on exit, and with a time L (at most), D (after), SD, DS and SL.
- An association with a name that is not an ACTION drives that BOOL variable: `Pump(N)`.
- `Step.X` is TRUE while the step is active and `Step.T` is how long it has been. `Action.Q` is TRUE while the action is active.
- After an action has been active it runs once more with `Action.Q` FALSE (the final scan), as the standard says. A pulse action (P, P1, P0) therefore runs twice: check `Action.Q` for what should happen only once.
- Several transitions from one step: the one with the lowest PRIORITY, otherwise the first written, fires. `FROM (A, B) TO (C, D)` splits and joins parallel branches.
- Needs the Procerion Runtime. Studio also has a graphical SFC editor; both become ST the same way.
- In the graphical editor a chart can have a reset (Reset, with nothing selected): a BOOL expression that holds the chart in its initial step while it is TRUE, as SFCInit in CODESYS. The template Home brewery (SFC) uses it for Abort.
