# Setup: visualizations

The HMIs of the project: a list, each with a name and a design. A design has a canvas and widgets with place
and size in pixels.

```json visualizations
[ { "name": "Plant", "design": { "canvas": "wide", "start_panel": "overview", "widgets": [
    { "x": 0, "y": 0, "width": 1280, "height": 720, "panel": "overview", "preset": { "kind": "panel", "title": "Overview" } },
    { "x": 40, "y": 80, "width": 160, "height": 260, "panel": "overview", "preset": { "kind": "tank", "title": "Tank", "binding": "MainInstance.Level", "limits": { "warn_high": "80", "alarm_high": "90" } } },
    { "x": 200, "y": 300, "width": 140, "height": 24, "panel": "overview", "preset": { "kind": "pipe" } },
    { "x": 340, "y": 267, "width": 90, "height": 90, "panel": "overview", "preset": { "kind": "pump", "binding": "MainInstance.Pump" } },
    { "x": 480, "y": 80, "width": 220, "height": 110, "panel": "overview", "preset": { "kind": "numeric", "title": "Setpoint", "binding": "MainInstance.Setpoint", "unit": "%", "decimals": 1, "input": { "min": "0", "max": "100", "keypad": true } } },
    { "x": 480, "y": 220, "width": 420, "height": 200, "panel": "overview", "preset": { "kind": "trend", "title": "Level", "binding": "MainInstance.Level" } },
    { "x": 480, "y": 450, "width": 160, "height": 60, "panel": "overview", "preset": { "kind": "button", "actions": [ { "label": "Start", "command": { "path": "MainInstance.Start", "kind": "momentary" } } ] } },
    { "x": 660, "y": 450, "width": 160, "height": 60, "panel": "overview", "preset": { "kind": "button", "actions": [ { "label": "Settings", "target": "settings" } ] } },
    { "x": 40, "y": 540, "width": 860, "height": 160, "panel": "overview", "preset": { "kind": "alarm_list", "title": "Alarms", "plc_alarms": true } },
    { "x": 0, "y": 0, "width": 1280, "height": 720, "panel": "settings", "preset": { "kind": "panel", "title": "Settings" } },
    { "x": 40, "y": 80, "width": 480, "height": 300, "panel": "settings", "preset": { "kind": "parameters", "title": "Operation", "rows": [
        { "label": "Pump", "kind": "heading" },
        { "label": "Automatic", "binding": "MainInstance.Auto", "kind": "switch" },
        { "label": "Delay", "binding": "MainInstance.Delay", "kind": "time", "input": { "time": true, "min": "0s", "max": "10m" } },
        { "label": "Runs", "binding": "MainInstance.Starts" } ] } },
    { "x": 560, "y": 80, "width": 160, "height": 60, "panel": "settings", "preset": { "kind": "button", "actions": [ { "label": "Back", "target": "overview" } ] } }
  ] } } ]
```

- `canvas`: standard 1000 × 600, wide 1280 × 720, portrait 600 × 1000. Every widget lies inside it. At most 128
  widgets. Later widgets are drawn over earlier ones.
- Pages: a widget of the kind panel with a `panel` id is a page; the widgets with the same `panel` stand on it, and
  a button with that `target` opens it. A widget without `panel` stands on every page.
- `binding` is the whole path in the built program (see variables). `build` says which bindings do not exist.
- `limits` (numeric, gauge, bar, progress, tank): alarm_low, warn_low, warn_high, alarm_high, as text.
  `unit` and `input` are for numeric. `input.options`: `[{"label": "Auto", "value": "0"}]` to choose from.
- A button's `command.kind`: set, reset, toggle, momentary, value (with `value`); `confirm: true` asks first.
- `rows`: table and alarm_list `{label, binding, unit, decimals, severity}`; status_list lamps; energy_flow the four branches
  solar, battery, grid, load; parameters with `kind` value, number, time, switch, button, heading. `decimals` rounds a
  table, value or number row.
- Equipment (pump, valve, motor, fan, damper) takes a BOOL or 0–100. A pipe shows flow from its binding or from
  the pump or fan it touches; `points` give it bends, `duct` makes it an air duct.
- `style`: background, border, text and the like as #rrggbb. `visible_when`: a BOOL path.
- `id` is made from the name when left out; HMI addresses use it, so keep it.
- Labels are in the user's language. Leave 20 px between cards, and keep text at least 40 px high.

The kinds: 
