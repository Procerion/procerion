# Setup: traces

Scope setups kept with the PLC: which variables are recorded, how, and what triggers.

```json traces
[ { "name": "Level loop", "every": 1, "buffer": 100000, "channels": [
      { "path": "MAININSTANCE.LEVEL", "type": "REAL" },
      { "path": "MAININSTANCE.SETPOINT", "type": "REAL" },
      { "path": "MAININSTANCE.PUMP", "type": "BOOL" },
      { "path": "MAININSTANCE.SETPOINT - MAININSTANCE.LEVEL", "type": "REAL", "math": { "a": "", "op": "expr", "expr": "MAININSTANCE.SETPOINT - MAININSTANCE.LEVEL" } } ],
    "trigger": { "channel": "MAININSTANCE.SETPOINT", "edge": "both", "level": 50.0, "pre": 20, "window": 5000 } } ]
```

- `path` and `type` as the built program has them (see variables). Numbers, BOOL and TIME; not STRING. At most
  16 channels.
- A channel with `math` is worked out by the scope: `expr` is a formula over the recorded channels (+ - * /, abs, sqrt,
  avg(x, s), rms(x, s), freq(x, s), thd(x), power(u, i, s) and more), and `path` is the same text.
- `every` 1 records each run of the task, 2 every other. `buffer` is the number of samples kept. `task` names the
  task; without it the bus cycle task. Mains voltage and current need a task of 1 ms.
- `mode`: time, xy, fft or spectrogram. `limits`: `{"low", "high"}` on a channel.
- `"visible": false` records a channel without drawing it, for one whose unit would flatten the others: the channels share
  one axis.
- `trigger` may be left out. `pre` is the percent of the window before the trigger, `window` its samples.
- The setup black_box keeps one recording going on the PLC, and saves the window around a trigger, an alarm or a stop by
  the watchdog: `{"format": 1, "channels": [{"path": "MAININSTANCE.LEVEL", "type": "REAL"}], "window": 2000, "pre": 80,
  "trigger": {"channel": 0, "edge": "rising", "level": 90.0}, "on_alarm": true}`. `channel` is the place in the list from
  0, `window` 10 to 20000 samples; `task`, `every`, `keep` (20) and `min_interval_s` (10) may be left out.
- `view.board` is the name of the view of scope_views in front when the trace is opened.
