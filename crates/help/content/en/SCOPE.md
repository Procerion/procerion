---
title: Scope, traces and black box
category: studio
keys:
---
The scope records variables in every cycle on the PLC, on the runtime's own clock, and shows them as curves with cursors, zoom and analysis. It needs the Procerion Runtime (v0.25.0 or newer).

## Recording

- Open the scope with Debug → Scope, or with Scope in Watch.
- Add channels: drag variables here from Watch or Variables / Signals, or choose Add to scope in Watch's context menu. Up to 16 channels: BOOL, numbers and TIME.
- Choose the task, every n-th run and the number of samples, and press Record. Stop ends it.
- Analog channels share an axis, or get one each with Own scales. BOOL channels are digital lanes below.
- The wheel zooms, dragging moves, a double click shows everything. Follow keeps the newest seconds in view. The timeline under the plot shows the whole recording.
- Cursors A and B give the time, Δt and the values, and Between A and B gives mean, RMS, min, max and frequency.
- Pop out puts the scope in a window of its own, for example on another screen.

## Trigger

- Normal gives a window at each trigger, Single one window and then stops.
- Choose the channel, the edge (rising, falling or both) and the level; a BOOL triggers on its change. Before is how much of the window comes before the trigger.
- Overrun instead of Channel triggers when the recorded task overruns its cycle, so the window shows what led up to it (Procerion runtime v0.61.0).
- Auto keeps a window also when nothing has triggered for as long as one window, so the picture never stands still; the status line says when a window came by auto.
- Before recording, the level is a dashed T line in the plot: drag it up or down.

## Analysis

- Views: over time, XY, FFT and spectrogram.
- Math channel makes a channel from others with an expression (for example a - b, rms(x, 1) or power(u, i)).
- The settings button on the channel card (the sliders by ×), or right-click the channel name: frequency and RMS over time, power with a current channel, THD over time, flicker, and Limits (upper and lower).
- In FFT: power per harmonic, bars and limits from EN 50160 and IEC 61000.

## Scale and smoothing

- The settings button on the channel card → Scale to a unit: two points (raw → shown) and a unit, for example 0 → 0 ppm and 32760 → 2000 ppm. Values, cursors, statistics, math channels and the trigger level are then shown in the unit.
- The same menu → Smooth: Median (removes short spikes and dips, keeps steps sharp and on time), Moving average or Low-pass (lags as a filter in the PLC would). The window or time constant is in seconds. The raw curve is drawn faintly behind.
- This is only how it is shown: the recording, the trigger and the black box use the raw values, and saved recordings and traces keep the raw values together with the scale and smoothing.
- In expressions, median(x, s) gives the middle value of the last s seconds.

## Events and notes

- The marks in the plot show writes (W), forces (F), releases (R), overruns (!), a new program (U), alarms (A) and your own notes (N). Events ({}) in the panel on the right lists them, with search, a filter by type and jumps.
- Alarms come from the alarm configuration (the Procerion Runtime v0.45.0 or newer marks them itself), from the HMI gateway and from the Visu preview.
- Right-click in the plot → Add a note here… With a runtime from v0.31.0 the note is also kept in the recording on the PLC.
- File saves and opens recordings (.pscope), exports CSV and keeps a reference to compare with.

## Traces

A scope setup can be kept with the PLC in the project as a trace: channels, task, trigger and view, but not the samples.

- Add object → Trace …, or File → save the setup as a trace in the scope. The traces are under the PLC in the tree, under Traces.
- Click a trace to set the scope up that way. When the setup has changed, the bar at the top offers Save to trace and Reset.

## Black box

The black box is a recording that always runs on the PLC. The window around a moment is saved as a file there and can be fetched later, also when Studio was not connected. It needs the Procerion Runtime v0.27.0 or newer.

- Open it with Black box under the PLC in the project tree, with Open the black box … in the alarm configuration, or with the Black box button in the scope's toolbar (the Recording group). The panel is on the right, under the channels.
- Tick Record a black box on the PLC. It takes the scope's channels, task and trigger; Take the scope's channels and trigger fetches them again.
- Window and Before give the window's length in samples and how much comes before the moment. Keep is how many recordings the PLC keeps. At most every spares the flash at triggered saves and alarms.
- It saves when its channel triggers, with Save when the watchdog stops the program, with Save when an alarm comes (the alarm configuration with runtime v0.45.0, the HMI gateway on the PLC from v0.30.0), and when you press Save now.
- The setup belongs to the PLC in the project and is sent with the next upload.
- The list shows the recordings on the PLC with time and reason. Open shows one in the scope with the moment at t = 0, and × deletes it.

See also [[WATCH]] and [[HMI]].
