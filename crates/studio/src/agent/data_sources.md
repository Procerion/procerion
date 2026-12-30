# Setup: data_sources

JSON the PLC fetches by itself from the web, and MQTT brokers it listens to and publishes to. Null removes it.

```json data_sources
{ "sources": [
    { "name": "Weather", "url": "https://api.example.com/v1/now?lat=60&lon=10", "interval_s": 900,
      "values": [ { "pointer": "/current/temperature", "path": "OutdoorTemp", "type": "REAL" } ] } ],
  "brokers": [
    { "name": "Local", "url": "mqtt://192.168.10.5:1883", "username": "plc", "password_secret": "mqtt_password",
      "topics": [ { "filter": "plant/setpoint", "qos": 1, "values": [ { "path": "Setpoint", "type": "REAL" } ] } ],
      "publish": [ { "topic": "plant/level", "path": "Level", "type": "REAL" } ] } ] }
```

- `path` without a dot is the program's own variable. `pointer` is a JSON pointer into the answer.
- An array goes to an array: `"path": "Prices.Price", "type": "REAL", "count": 192, "first": 1, "field": "/value"`.
- `{date:YYYY-MM-DD}`, `{date+1:…}`, `{Variable}` and `{secret:name}` can stand in the path and query of a url.
- Passwords and keys never stand here, only the name of a secret (`password_secret`, `{"name": "Authorization",
  "secret": "api_key"}` in `headers`). The user keeps the secret itself on the PLC, in Studio.
- Studio declares `Data_<Name>_Status`, `_Age`, `_Fetch` and `Mqtt_<Name>_Status`, `_Age` in the program.
