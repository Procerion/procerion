# Setup: plc_hmi, plc_opcua, plc_services

What runs on the PLC beside the program (Procerion Runtime). Null removes one.

```json plc_hmi
{ "port": 8790, "writes": true }
```

`plc_hmi` serves the project's visualizations to browsers from the PLC; `writes` lets their buttons and
inputs write to the program.

```json plc_opcua
{ "port": 4840, "writes": false }
```

```json plc_services
{ "modbus_server": { "port": 502, "writable": false, "allow": "192.168.10.20, 192.168.10.21" }, "status_page": { "port": 8080 } }
```

These open ports on the PLC. Ask the user before writes, `writable`, or `anonymous`/`security_none` for OPC UA are
switched on.
