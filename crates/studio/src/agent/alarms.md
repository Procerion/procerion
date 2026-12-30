# Setup: alarms

The alarms of one PLC. Studio adds their code to the program; `<instance>.Alarm_<Name>_Active` and the
like can then be shown and acknowledged in the HMI. Null removes the setup.

```json alarms
{ "alarms": [
  { "name": "TankHigh", "message": "Tank level high", "severity": "high", "condition": "above", "variable": "Level", "limit": "90.0", "hysteresis": "2.0", "delay_ms": 1000 },
  { "name": "PumpFault", "message": "The pump has a fault", "severity": "medium", "condition": "on", "variable": "Pump.Fault", "messages": { "de": "Pumpenstörung" } },
  { "name": "Dry", "message": "Running dry", "severity": "low", "condition": "expression", "variable": "Pump.Running AND Level < 5.0", "acknowledge": false }
], "languages": ["de"] }
```

- `variable` is written as in the program that runs the alarms: `program`, else the first one a task calls.
- `condition`: on, off, above, below, expression. `limit` is a number or a variable.
- `severity`: high, medium, low, info. `acknowledge` is true when left out.
- `name`: letters, digits and single underscores.
