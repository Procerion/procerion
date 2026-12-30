# FBD diagram

A program in networks that run from the first to the last. `declarations` is the program's own text
from VAR to END_VAR; every variable the diagram uses is declared there (or in a GVL, with VAR_EXTERNAL
in the declarations).

```json fbd
{ "networks": [
  { "name": "Pump with delay", "comment": "Runs 5 s after Start", "blocks": [
    { "kind": "input", "variable": "Start" },
    { "kind": "input", "variable": "Stop" },
    { "kind": "or", "name": "Hold", "inputs": { "IN1": { "block": "Start" }, "IN2": { "block": "Run", "feedback": true } } },
    { "kind": "and", "name": "Run", "inputs": { "IN1": { "block": "Hold" }, "IN2": { "block": "Stop", "not": true } } },
    { "kind": "ton", "name": "Delay", "inputs": { "IN": { "block": "Run" }, "PT": "T#5s" }, "outputs": { "ET": "Waited" } },
    { "kind": "output", "variable": "Pump", "inputs": { "IN": { "block": "Delay" } } }
  ] },
  { "name": "Level", "blocks": [
    { "kind": "gt", "name": "High", "type": "REAL", "inputs": { "IN1": "Level", "IN2": "80.0" }, "outputs": { "OUT": "Full" } }
  ] }
] }
```

- An input takes a value as text (a constant or a declared variable: `"T#5s"`, `"80.0"`, `"Level"`) or a
  wire: `{"block": <id or name>, "pin": "Q", "not": true, "feedback": true}`. `pin` is the first output
  when left out. `not` is for BOOL. A wire that goes back to an earlier block has `feedback: true`: it
  carries the value of the cycle before.
- A member of a structure is named with its variable, `"Power.Voltage"`, on pins and in `input` and `output`.
- `outputs` copies an output to a declared variable. The blocks `input` and `output` do the same with
  `variable`; an `input` without a variable has `constant`. Wires stay inside their network; use a
  variable between networks. A variable is written in one place only.
- `type` (INT, DINT, REAL, TIME) is needed for blocks that calculate, compare or choose, and for `input`
  and `output` of other types than BOOL. All pins of a calculating block have the same type; convert with
  the blocks int_to_real and the like. A constant has the form of its type: `80.0` for REAL, `80` for INT.
- A function block of the project is `{"kind": "user_fb", "fb": "FB_PI", …}` with its VAR_INPUT and
  VAR_OUTPUT as pins. `bound` gives its VAR_IN_OUT, array and structure ports a declared variable of the same
  type, or another block (`"@<network id>.<block id>"`).
- `label` on a network and a block `{"kind": "jump", "jump_to": "<label>", "inputs": {"IN": …}}` jump;
  `return` ends the program. `en_eno: true` gives a block the pins EN and ENO.
- `execute` runs the ST in `code` while EN is TRUE.
- Leave `x` and `y` out: Studio places the blocks. One block without them, and the whole network is placed
  again. `id` of networks and blocks is given back by reading; keep it, so that comparisons follow.

## The blocks and their pins

