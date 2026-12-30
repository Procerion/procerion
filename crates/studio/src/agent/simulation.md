# Simulation

`simulate` runs the program on this computer with a clock of its own, as fast as it can: an hour of a slow process
takes seconds. I/O is simulated: inputs are FALSE and 0 until something is written, so let the program have a block
that simulates the process (levels, temperatures, feedback from motors), switched by a variable.

```json simulation
{ "duration_s": 600,
  "record": ["Level", "Setpoint", "Pump"],
  "watch": ["State"],
  "steps": [
    { "at_s": 5, "set": { "Start": true, "Setpoint": 60.0 } },
    { "at_s": 300, "force": { "LevelSensorOk": false } },
    { "at_s": 330, "release": ["LevelSensorOk"] } ] }
```

- A variable is named by its path in the built program (see variables), or without the program's instance when only one
  program has it. Values are JSON or as in ST: `true`, `12.5`, `"T#5s"`, `"16#FF"`, a text for STRING.
- `set` writes once, before the first scan at or after `at_s`; the program may assign the variable again. `force` holds it
  until `release`, and is what an input with an address (AT %I…) needs, and a variable the program assigns every scan.
- `record` is numbers, BOOL and TIME, at most 64: the answer has the first and last value, minimum, maximum, mean and
  RMS of each, and a `table` with `points` rows (11 when left out). Minimum and maximum are of every scan. A TIME is
  told in ms. `trace` names a trace of the project whose channels are recorded too.
- `watch` is for states and texts: when each changed, and to what. A recorded BOOL is watched too. Alarms of the alarm
  configuration that came are told in `alarms`.
- `sample_ms` is the time between two samples: every scan when left out, fewer in a run of more than 50 000 scans. Voltage and
  current of the mains need 1 ms or less. `record_from_s` starts the recording late: what comes before is only run, so the
  few seconds of interest can have fine samples. Times are still from the start of the program.
- `start_utc` such as `"2026-12-29T06:00:00Z"` is what UTC_SECONDS() begins with. Data sources, services, extensions and
  a PLC's buses do not run.
- `fault` is an error in the program (an index outside its array, division by zero); the run ends there. `limit_s` is the
  real time it may take, 60 when left out, at most 300.
- With `save_as` the samples are kept as a recording that the user opens in the scope (File → Open). `read_recording` gives a
  stretch of it with more points, and `analyse_recording` gives it to the scope's analyses: a view of the project by name,
  or a `tool` with its `inputs`, as `scope_views` lists them.
