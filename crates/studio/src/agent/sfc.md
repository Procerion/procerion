# SFC chart

A program or function block as steps and transitions. `declarations` holds the block's variables from VAR
to END_VAR (a function block also its VAR_INPUT and VAR_OUTPUT).

```json sfc
{ "steps": [
    { "name": "Idle", "initial": true },
    { "name": "Fill", "actions": [ { "variable": "Valve" }, { "qualifier": "P1", "code": "Batches := Batches + 1;" } ] },
    { "name": "Heat", "actions": [ { "variable": "Heater" } ] },
    { "name": "Stir", "actions": [ { "qualifier": "D", "time_ms": 2000, "variable": "Mixer" } ] },
    { "name": "Done", "comment": "Waits to be emptied" }
  ],
  "transitions": [
    { "from": "Idle", "to": "Fill", "condition": "Start" },
    { "from": "Fill", "to": ["Heat", "Stir"], "condition": "Level >= 80.0" },
    { "from": ["Heat", "Stir"], "to": "Done", "condition": "Temperature >= 65.0 AND Stir.T >= T#10s" },
    { "from": "Done", "to": "Idle", "condition": "Level < 5.0" }
  ] }
```

- Exactly one step is `initial`. A transition with several `to` starts simultaneous branches; one with
  several `from` waits for all of them. Of two transitions from the same step the first in the list wins.
- An action has `variable` (a BOOL that is on) or `code` (ST). `qualifier`: N while active (standard), S set,
  R reset, P1 once on entry, P0 once on leaving, L limited, D delayed, SD, DS, SL; the timed ones have
  `time_ms`. S, R, SD, DS and SL take a variable.
- `Step.X` (active) and `Step.T` (time active) can be used in conditions and code. Every loop needs a way on.
- A macro step has a `chart` of its own instead of actions, with one initial step and one step without
  transitions out. Step names are unique in the whole chart.
- `reset`: a BOOL expression that puts the chart back to its initial step.
- Studio draws the layout. `"offset": [280, 0]` on a step moves it that many pixels right and down from its place there,
  where branches would cross (a column is 280 wide). Keep `id` where reading gives one.
