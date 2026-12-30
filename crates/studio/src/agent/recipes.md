# Setup: recipes

A list of definitions: the variables, and sets of values for them.

```json recipes
[ { "name": "Products", "on_plc": true,
    "variables": [ { "path": "MainInstance.Setpoint", "type": "REAL" }, { "path": "MainInstance.MixTime", "type": "TIME" } ],
    "recipes": [ { "name": "Water", "values": ["20.0", "T#10s"] }, { "name": "Syrup", "values": ["65.0", "T#5m"] } ] } ]
```

- `path` is the whole path in the built program (see the tool or command variables), `values` stand in the order
  of the variables and have the form of their type.
- `program`: where Studio declares the variables that load and save them, else the first one a task calls.
- `on_plc`: the PLC keeps the recipes, and an HMI can load and save them (a widget of the kind parameters with
  `"plc_recipes": "<definition name>"`).
