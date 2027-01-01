# Ladder diagram

Networks (rungs) that run from the first to the last. `declarations` is the program's own text from VAR to
END_VAR, with every variable the diagram uses.

```json ladder
{ "networks": [
  { "name": "Motor", "output": "Motor", "branches": [["Start", "NOT Stop"], ["Motor", "NOT Stop"]] },
  { "name": "Off delay", "output": "Fan", "branches": [["Motor"]], "timer": { "kind": "TOF", "preset_ms": 30000, "elapsed": "FanTime" } },
  { "name": "Two delays", "output": "Pump", "branches": [["Start", { "timer": { "kind": "TON", "preset_ms": 2000 } }, "NOT Stop"], ["Motor", { "timer": { "kind": "TOF", "preset_ms": 5000 } }]] },
  { "name": "Tenth start", "output": "Rinse", "branches": [["Motor", { "counter": { "kind": "CTU", "preset": 10, "control": "ResetService" } }, "NOT Stop"], ["Start"]] },
  { "name": "Starts", "output": "Service", "branches": [[{ "variable": "Motor", "edge": "Rising" }]],
    "counter": { "kind": "CTU", "preset": 1000, "control": "ResetService", "value": "Starts" } },
  { "name": "Too hot", "output": "Alarm", "coil": "Set", "branches": [["Motor"]],
    "comparison": { "operator": "Gt", "left": "Temperature", "right": "90" } }
] }
```

- `branches` are in parallel; the contacts of one are in series. A contact is a declared BOOL, a BOOL member of a declared
  structure (`Order.Start`), `"NOT X"`, or
  `{"variable", "normally_closed", "edge": "Rising"|"Falling", "parallel": [branches], "bridges": n}`;
  `parallel` lies round this contact and the `bridges` next ones. No branches: always on.
- A box can stand among the contacts of a branch, in the place of a contact: `{"timer": {"kind", "preset_ms"}}`,
  `{"counter": {...}}` or `{"block": {...}}` with the fields below. What is to the left of it in the branch is its input,
  and its output goes on to the right. Not inside `parallel`.
- `output` is the coil's variable. `coil`: Normal, Negated, Set, Reset, Rising, Falling, Jump (`output` is the
  label of a network), Return. `coils`: up to 7 more, `{"output", "coil"}`, fed by the same power.
- After the contacts, one of: `comparison` (INT; operator Eq Ne Lt Le Gt Ge), and then `timer` (TON TOF TP),
  `counter` (CTU: `control` resets; CTD: `control` loads; CTUD: also `down` and `load`) or `block`.
- `block`: a function block or function of the project:
  `{"type_name": "FB_Motor", "power_in": "Run", "power_out": "Running", "inputs": {"Delay": "T#2s"}, "outputs": {"Fault": "MotorFault"}}`.
  `power_in` is the BOOL input the power goes to; without it the block is called only while power flows.
  `power_out` drives the coil. A function's result is the output `OUT`. `more_blocks`: up to 3 after it.
- `label` names a network for a jump. `enabled: false` leaves it out of the program. Keep `uid` where reading
  gives one.
