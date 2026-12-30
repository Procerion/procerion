# Setup: scope_views

The scope's own views: panels side by side, and analyses of the recorded channels. The tool or command
`scope_views` lists the analyses that are installed with their inputs and their ready views; take a ready view
from there and give its inputs.

```json scope_views
[ { "name": "Loop", "seconds": 300, "layout": { "share": 0.7, "parts": [
      { "stacked": true, "share": 0.6, "parts": [ { "panels": ["scope.time"] }, { "panels": ["scope.fft", "scope.spectrogram"] } ] },
      { "panels": ["scope.channels", "scope.events"] } ] } } ]
```

- A layout is a group of tabs (`panels`), or two `parts` beside each other, or under each other with `stacked`;
  `share` is the first part's. No panel stands twice in a view.
- The scope's own panels: scope.time, scope.xy, scope.fft, scope.spectrogram, scope.channels, scope.events,
  scope.compare, scope.records, scope.sequence, scope.sensors, scope.airflow, scope.commissioning.
- An analysis' panel is `<tool>:<panel>`, and the view names the tool with its inputs:
  `"analyses": [{"tool": "org.procerion.control/loop", "inputs": {"sp": "MAININSTANCE.SETPOINT"}, "settings": {}}]`.
- The channels are recorded only when a trace, or the user, has them in the scope: make a trace with the same
  paths.
