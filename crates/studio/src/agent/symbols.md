# Setup: symbols

What the HMI, OPC UA, MQTT and extensions on the PLC may reach. Without it: everything.

```json symbols
{ "symbols": [ { "path": "MainInstance.Level", "access": "read" }, { "path": "MainInstance.Setpoint", "access": "read_write" } ] }
```

A path covers what is under it. The build stops when an HMI on the PLC needs more than this gives.
