# Procerion Scope

Norsk: [SCOPE.nb.md](SCOPE.nb.md).

An oscilloscope for the PLC program. The runtime records the chosen variables
after each run of a task and stamps each sample with the task's planned release
time. Studio fetches the recording in blocks and draws it. (The Watch graph draws
what reaches Studio, with Studio's clock and at most every 100 ms.) The scope
loses no cycle, and the time axis is the runtime's own.

The scope came in Studio 0.999.134 with runtime v0.25.0 (plugin API v1.18) and
has grown since; the sections below describe today's state and name the version
where a feature came. The help page "Scope" in Studio (four languages) is the
user's guide.

## Use

- Open the scope with "Scope" in the Watch tool bar or under Debug. It is a
  document, and it can be opened in its own window with "Pop out", for example on
  another screen.
- Add channels with the search field above them (every variable of the build), by
  dragging variables here from Watch, by right-clicking them in a program, or
  with "Add to scope" in Watch's context menu. Up to 16 channels: BOOL, numbers
  and TIME.
- Choose the task (default the bus cycle task), "every" (every n-th run) and the
  buffer length, and press Record. Stop ends, and what is left in the buffer is
  fetched.
- **The view:**
  - Analogue channels share an axis, or get their own scale with "Own scales".
  - BOOL channels stand as digital lanes below.
  - The time axis shows ms or s depending on the span.
- **Mouse:**
  - The wheel zooms around the pointer, Shift+wheel moves sideways.
  - Drag to move, double-click to see everything ("Fit").
  - "Follow" keeps the newest seconds in view (0.1 s to 5 min).
- **Cursors A and B:**
  - Click the button and then in the plot to set them. Drag them to move.
  - The table gives time, Δt, 1/Δt and each channel's value at A and B, with the
    difference.
- Hovering over the plot shows time and values.
- "Export CSV…" saves the whole recording with seconds from the first sample.
- Drawing takes one pixel column at a time: first, lowest, highest and last
  value. A million samples draw as fast as a thousand, and no peak disappears.

### Tool bar and channel cards

- The tool bar is split in five groups, each with a small heading:
  - **Acquisition:** Record/Stop, task, "every" and buffer.
  - **Time:** Follow, time window and Fit.
  - **Cursors:** A and B.
  - **View:** y(t), XY, FFT, f(t) and Own scales.
  - **Recording:** File (the menu to save, open and export), Black box and Pop
    out.
- A group that does not fit on the rest of the row starts a new row as a whole.
- The buttons have line icons drawn in code (`scope_icons.rs`), in the button's
  text colour, so they follow the theme. Own scales, Harmonics as bars and the
  limit choices are toggle buttons.
- Each channel in the side panel is a card: a colour stripe, an eye to show or
  hide the channel, name and type ("math channel" for math channels), ƒ to change
  a math channel, a settings button and × to remove it, the value at cursor A (or
  the newest) large in the channel's colour, and Min, Max and Mean for what is in
  view. For a BOOL the share of TRUE stands under Mean.
- The settings button and a right-click on the channel name open the channel
  menu: over time (mean, RMS, frequency, THD, flicker), power with a current,
  limits, scale and smoothing.

### Timeline and information panel

- **The timeline** under the plot in y(t) and f(t) shows the whole recording: the
  span in view as a field in the accent colour, the events as squares in their
  type's colour (only the types the filter shows), cursors A and B, the trigger
  point (t = 0) as a red triangle, and time marks. A click moves the view there
  with the same width, and a drag moves it; Follow is switched off.
- **About the recording** at the top of the side panel shows the status (idle,
  starting, recording, recording with trigger, stopped), the file the recording
  was opened from and when it was saved, or when the recording started (UTC), the
  task, the sampling period and rate (from the time stamps, so it is right for an
  opened file too), the number of samples, lost samples and the duration, the
  trigger and windows, the number of events and the approximate memory use.

## The runtime

- Plugin API v1.18: `runtime.scope.start` (`program`, `channels` as symbols,
  `task`, `every`, `samples`), `runtime.scope.read` (`recording`, `after`,
  `max` ≤ 20 000), `runtime.scope.stop` and the capability `scope`.
- The recording lives in the scanner:
  - With one scan thread it is taken after each task.
  - With a thread per task it is taken after `task_out` under the same lock.
  - The time stamp is when the scan or task should have started (its deadline),
    not when it actually started. The distance between two samples is therefore
    exactly the period. Delays show in the task statistics.
- The ring buffer holds 10 to 500 000 samples (default 100 000). `lost` says how
  many were overwritten before they were read. Studio reads every 200 ms and
  holds up to a million samples.
- One recorder per runtime: a new start replaces the running one.
- The HMI gateway's login cannot record.
- A value that cannot be read is `null` on the wire and NaN in the clients.

### Through an upload (v0.29.0, plugin API v1.22)

- A recording continues through an upload when the new program has all the
  channels (path and type) and the task (name). This applies to both the scope
  and the black box. Studio keeps reading when a new build has all the channels,
  and stops only when one is missing.
- The time axis continues: the new program's times are placed after the old
  ones, with the time between the two starts (`Recording.offset_ns`).
- The upload is an event (U) at the first sample from the new program.
- When something is missing, the scope's recording ends ("The program
  changed"), with U at the last sample.

## Trigger (Studio 0.999.135, runtime v0.26.0)

The line "Trigger" below the tool bar, shown when the runtime can trigger
(`capabilities.scope_trigger`).

- **Mode:**
  - **Off:** every sample, as a stream.
  - **Normal:** a window at each trigger.
  - **Single:** one window, then the recording ends.
- **Source** (v0.61.0, the capability `scope_auto`): a channel, or **Overrun**,
  which saves a window around the newest sample when the recorded task overruns
  its cycle (the first overrun in a series, the same as the ! mark).
- **Channel and edge:** one of the channels. The edge is ↑ rising, ↓ falling or
  ↕ both.
- **Level:** for a BOOL the level is always 0.5, so it triggers on the change.
  For a channel trigger the level line shows in the plot while it is set up and
  can be dragged; the value is rounded to about 1/200 of the scale (1-2-5).
- **Before:** how much of the window comes before the trigger (default 20 %).
- **Window:** the window's length in samples, 10 to 20 000. The length in time is
  the task's period times this.
- **Automatic window** (v0.61.0): when nothing has triggered for one window after
  the trigger was armed, a window is saved anyway, as if it triggered now. The
  status line says why a window came (`ScopeData.reason` `auto` or `overrun`).
- **The runtime does the triggering:**
  - It looks at every sample, also at 1 ms with 16 channels.
  - On a hit it fills the rest of the window and puts it ready.
  - Studio fetches only finished windows, without a continuous stream.
  - Up to 8 windows are held for a slow reader. Older windows are dropped and
    counted as lost.
- **The view:** t = 0 is the trigger, and samples before it have negative time.
  A dashed T line stands at 0, and the level as a dashed line on the channel's
  scale. With Follow each new window is shown whole.
- **Status:** "Armed · waiting for … rising through …", "Triggered · filling the
  window …" and the number of windows and lost.
- **API:** `trigger` in `runtime.scope.start` (`channel`, `edge`, `level`, `pre`,
  `window`, `single`, and from v1.33 `source` and `auto`). `read` with `after` =
  the last window gives the next window, with `trigger_ns`, `frame` and `armed`.
- **Older runtime:** Studio does not send fields a runtime lacks the capability
  for. An older runtime would otherwise ignore them and stream everything (or
  trigger on the channel).

## Black box on the PLC (Studio 0.999.136, runtime v0.27.0)

A recording that always runs on the PLC. The window around a moment is saved as a
file on the PLC and can be fetched afterwards, also when Studio was not
connected. It is saved:
- when a channel triggers;
- when the watchdog stops the program;
- when an alarm comes (with "Save when an alarm comes");
- when you ask for it.

**In Studio** ("Black box" in the scope, or the row "Black box" under the PLC in
the project tree, and "Open black box …" in the alarm configuration):

- **Set-up:** "Record a black box on the PLC" takes the scope's channels, task
  and trigger (a BOOL triggers at 0.5). "Take the scope's channels and trigger"
  fetches them again.
- **Settings:**
  - the window's length in samples and the share before the moment (default
    2000 and 80 %);
  - how many recordings the PLC keeps (default 20);
  - the shortest time between two triggered saves (default 10 s, to spare the
    flash);
  - saving when the watchdog stops the program;
  - saving when an alarm comes (`"on_alarm": true`, v0.30.0).
- **Storage:** the set-up belongs to the device in the project and is sent as
  `blackbox.json` with the next upload. To a runtime without the capability
  nothing is sent, and the build says why.
- **The recordings on the PLC:**
  - Time (UTC) and reason for each recording. "Open" shows it in the scope from
    the moment it was saved for (t = 0), and × deletes it.
  - "Save now" asks the PLC to save the window around now. It is written when the
    part after now has been recorded, and the list is fetched again.

**In the runtime:**

- `blackbox.json` in the program package is checked before the running program is
  touched, and taken in use after an upload and at start-up
  (`Controller::apply_black_box`).
- The channels are looked up by path and type in the program. Without a named task
  the task with the shortest period is used.
- **Recording:** a separate recording in the scanner beside the scope's, with the
  same ring buffer and trigger logic. It takes samples under a short lock, and the
  scan never waits for the flash.
- **Writing:** its own thread every 250 ms (`black_box_tick`). When the watchdog
  has stopped the program, the newest window is saved with the reason "watchdog:
  …", once per new fault. A fault from before a restart is not saved.
- **Alarms:** when an alarm comes (from the HMI gateway, from Studio's preview, or
  from the PLC's own alarm configuration, v0.45.0), the runtime saves the window
  around the newest sample with `pre` percent before. The save is called `alarm`
  in the list, the reason is `alarm: raised: Tank high (TANK.HIGH)`, and the A
  mark stands in the middle of the window. Alarm saves share `min_interval_s`
  with the trigger; those too close are counted as suppressed. An alarm that
  clears or is acknowledged gives only a mark.
- **Through an upload:** the black box keeps its recording when the new program
  has the same `blackbox.json`. A window saved after the upload then shows the
  old program, the upload and the new one. With another set-up it starts again.
- **Files:** `blackbox/bb-<ms>-<reason>-<samples>.json` next to the runtime
  configuration. Each file is written as `.tmp` and then given its name, so a
  power failure leaves no half file. Only the `keep` newest are kept.
- **API v1.20:** `runtime.blackbox.list`, `get {id}`, `save` and `delete {id}`,
  and the capability `blackbox`. The HMI gateway's login cannot use them.

## Events and notes

**Marks on the time axis** (v0.28.0, plugin API v1.21): W (written), F (forced),
R (released), ! (overrun), U (new program, v0.29.0), A (alarm, v0.29.0) and N
(note). Hovering over a mark shows what it was.

**Many events at once** (0.999.362). An HMI, an OPC UA client or an extension can write several times a
second, and a line for each would cover the curves:

- A variable that is written at least twenty times, once a minute or more on average, is *repeated*. Its
  writes are short ticks at the top of the plot and are left out of the event list. **Repeated n** in the
  list shows them again, and the search finds them in any case. Hover a tick to see which variable it is.
- Marks that would stand on top of each other are drawn as one with its count, such as `W ×9`.
- Single writes, forces, alarms and notes keep their dashed line.

A `TIME` is drawn in seconds beside the other channels on the shared axis.

- `Scanner::apply` notes each write, force and release in both recordings. The
  event is stamped with the next sample, the first that shows the effect.
- The first overrun in a series is stamped with the newest sample, both with one
  scan thread and with a thread per task.
- The recording keeps up to 512 events while the ring buffer has their sample:
  `runtime.scope.read` gives the events in the block, a window gives those in the
  window, and the black box saves them in its file.
- **Alarms as marks** (v0.29.0, plugin API v1.22): when an alarm comes, clears or
  is acknowledged, the HMI gateway sends `runtime.scope.note {kind: "alarm",
  text}`, for example "raised: Tank high (TANK.HIGH)" or "acknowledged by panel
  A: …" ("normal" is not sent). The runtime stamps it with the newest sample in
  both recordings, so the mark comes up to one read interval after the edge in
  the curve. Studio's live Visu preview does the same (0.999.144) when no HMI
  gateway runs on the PLC, and the runtime marks the alarms of the alarm
  configuration itself (v0.45.0); the gateway and Studio then leave those to it.
- **Own notes** (0.999.141): right-click in the plot and choose "Add a note
  here…". The note is placed on the sample nearest the click and typed in the
  side panel. It shows as N with the text beside it (cut to 32 characters).
  Right-clicking at a note also gives "Change the note…" and "Remove the note".
  The text is one line of at most 200 characters. Notes are saved in the
  `.pscope` file and follow the samples out of the buffer.
- **Notes that reach the PLC** (v0.31.0, plugin API v1.24): a new note on
  samples from the PLC's scope recording is also sent to the runtime
  (`runtime.scope.note {kind: "note", text, recording, time_ns}`). The runtime
  puts it on the sample in the scope recording and in the black box at the same
  moment (computed through the time since the program started, because the two
  recordings can have different times after an upload). A window saved in the
  black box afterwards has the note. Only new notes are sent; changes and
  removals apply only in Studio. Without the capability `user_notes` the note
  stays in Studio.

**The event list** (0.999.143): the collapsible part **Events (n)** in the side
panel lists the events in time order with mark, time and text. Long lists
scroll, and only the visible rows are drawn. The search field filters on text,
type and name. A click on a row shows the event in the middle of the plot (same
span, Follow off, y(t)), drawn with a thicker line. **◀** and **▶** jump to the
previous and next event from the middle of the plot.

**Filter by type** (0.999.145–147): a button per type with its count (`W 12`,
`A 3` …). A click leaves the type out of the list, of ◀/▶ and of the plot; All
shows them all again. **Show events** hides all marks. The left-out types and
Show events are saved per PLC in the project file:

```toml
[devices.scope]
hidden_kinds = ["write", "force"]
hide_events = false
```

## Files, references and traces

- **Save and open** (menu File): "Save recording…" writes what is shown to a
  `.pscope` file (JSON): the channels with the math channels' recipes, scales,
  smoothing and limits, the times, the raw values, the events, task and period,
  and the zero point of the time axis. "Open recording…" opens such a file, or a
  black box recording copied from the PLC. "Export CSV…" is here too.
- **Reference:** "Keep as reference" keeps what is shown now. "Open reference…"
  fetches a file. The reference is drawn faintly under the channels with the same
  name and can be moved along the time axis. The legend shows its value at cursor
  A.
- **Trace objects** (0.999.192): a scope set-up can be saved in the project as a
  *trace*, like the Trace object in CODESYS. It belongs to the PLC (devices with
  the Procerion Runtime) and stands in the tree under the device, in "Traces".
  - Create with "Add object" → "Trace …", "+ New trace …" in the tree, or File →
    "Save the set-up as a trace…" in the scope.
  - Content (`scope_trace::Trace`, `[[devices.traces]]`): name, task, every n-th
    run, number of samples, view, the channels with math channels, visibility and
    limits, the trigger and the view choices. Samples are not stored; they belong
    in `.pscope` files.
  - Open by clicking in the tree or choosing in the trace line at the top of the
    scope. Channels the last build does not have are left out and named in the
    message. During a recording another trace cannot be opened.
  - The trace does not change by itself. When the scope's set-up differs, the
    line shows "● changed" with "Save in trace" and "Reset". "(none)"
    disconnects the scope from the trace.

## Channels: math, scale, smoothing and limits

### Math channels

"+ Math channel" makes a channel computed in Studio for each new block, also in
triggered windows and opened recordings. Math channels are never sent to the
runtime or the black box. A missing channel or a division by zero gives no value.
Up to 8.

- **Operation:** `gain · (A op B) + offset` with A − B, A + B, A × B, A ÷ B or
  just A, or **expression** (0.999.148), a formula over the channels before it:
  - `(MAIN.SUPPLY - MAIN.RETURN) * MAIN.FLOW * 4.19`
  - `MAIN.SPEED > 50 and not MAIN.FAULT`
- **What an expression can contain:**
  - **Channels:** by path (`MAIN.A`, `MAIN.ARR[2]`), case-insensitive. Other
    names, also earlier math channels, are written in braces:
    `{2 · (MAIN.A − MAIN.B)}`. "Insert a channel" inserts the name correctly
    written.
  - **Otherwise:** numbers (`1.5e3`, `1_000`), `t` (seconds on the time axis),
    `pi`, `TRUE` and `FALSE`.
  - **Arithmetic:** `+ - * / % ^`; the scope's own signs `− × ÷ ·` work too.
  - **Comparisons and logic:** `< <= > >= = <>` give 1 or 0, and `and or xor
    not` (or `&& || !`) combine them. A comparison or logic at the top of the
    formula gives a BOOL channel, drawn as a lane.
  - **Functions:** `abs sqrt exp ln log sin cos tan round floor ceil sign`,
    `min`/`max` (two or more), `pow(x, y)`, `clamp(x, lo, hi)` and `if(c, a, b)`.
  - **Functions with memory:** `der(x)` (change per second), `delta(x)`,
    `prev(x)`, `integ(x)` (trapezoid over seconds), `lowpass(x, tau)` (first
    order, tau in seconds), `rising(x)` and `falling(x)`.
  - **Over a sliding window of `s` seconds** (0.999.149): `avg(x, s)` (for a BOOL
    the share TRUE), `rms(x, s)`, `std(x, s)` (RMS around the mean, A/√2 for a
    sine of amplitude A), `freq(x, s)` (rising crossings of the window's mean per
    second, 10 % hysteresis, 0 without a crossing) and `median(x, s)` (looking
    back, so a step comes half a window later). Each function has its own window;
    the sums are taken from a shift and added up again when a whole window has
    passed, so a large offset such as 1000 ± 4 loses no precision.
  - **Power** (0.999.151–152), from the waveforms of a voltage and a current,
    over a window of `s` seconds: `power(u, i, s)` (active power P, the mean of
    u·i), `apparent(u, i, s)` (S = RMS(u) · RMS(i)), `reactive(u, i, s)` (Q,
    positive when the current lags (inductive), negative when it leads),
    `pf(u, i, s)` (P / S, between −1 and 1, includes harmonics) and
    `phase(u, i, s)` (φ in degrees, −180 to 180, positive inductive; cos φ is the
    displacement factor). The window should hold whole periods (for example 0.2 s
    at 50 Hz), and the waveform must be sampled at least about 20 times per
    period (1 ms at 50 Hz). Channels that already are RMS values from a metering
    module do not give the right P; many metering modules compute P, Q, S and the
    power factor themselves, and then you record those directly.
  - **Harmonics over time** (0.999.160): `harm(x, n)` (RMS of the n-th harmonic,
    n = 1 the fundamental) and `thd(x)` (THD in percent up to the 40th), computed
    in blocks of 10 periods of x as IEC 61000-4-7 does (200 ms at 50 Hz). The
    value is held until the next block, so the curve steps. `thd(MAIN.U) > 8`
    gives a BOOL curve for when the voltage THD is above the EN 50160 limit.
  - **Flicker** (0.999.165): `pinst(u)`, `pst(u)` (10-minute blocks; `pst(u,
    60)` gives an indicative value over a minute) and `plt(u)` (from the last 12
    Pst; `plt(u, s)` with blocks of s seconds). See "Flicker" below.
- **Missing values:** a value that is missing gives no value; `integ` skips the
  hole and continues the sum; `der` computes from the last value before the hole.
- Errors show while you type, and OK is blocked. The memory follows from block to
  block while recording; the result is the same as computing everything again.
- Expressions are saved in `.pscope` (`"op": "expr"`).

**Shortcuts** in the channel menu make math channels with the window set to the
distance between the cursors (1 s without cursors): Mean, RMS, AC RMS and
Frequency over time, "Power with current ▸ channel" (gives `power(...)` and
`pf(...)`), THD over time (with the limit ≤ 8), Flicker over time (Pinst) and
Flicker severity (Pst, 10 min, with the limit ≤ 1).

### Scale and smoothing (0.999.205)

Background: a CO2 sensor on an analogue input gave raw values with steps of 8
counts and repeated short dips. The scope can show such channels in the right
unit and smoothed, without changing the recording.

- **Scale** ("Scale to a unit" in the channel menu): a straight line through two
  points (raw low/high → low/high, unit). The trigger level is converted back to
  raw (the PLC compares raw values). The number of decimals follows the scale's
  step (one raw count), +1 for mean/low-pass. Not for BOOL and TIME.
- **Smoothing** ("Smooth" in the channel menu): median, mean or low-pass over a
  time. Median and mean are centred (a step comes at the right time; the last half
  window is computed again as new samples come), low-pass is causal (first order,
  time constant). Holes stay holes. The raw curve can be drawn faintly behind.
- What is shown is used by everything (plot, cursors, statistics, FFT, math
  channels, CSV). `.pscope` files and traces store the raw values with the scale
  and smoothing.

### Limits per channel (0.999.166)

- Each analogue channel can have an upper and a lower limit, set under **Limits**
  in the channel menu (tick Upper or Lower and drag the value; it starts at the
  channel's value now).
- The limits are drawn as dashed lines in the channel's colour with "≤ value" or
  "≥ value", and the scale includes them.
- The channel card shows "Outside the limits … % of the time in view" in red, or
  "Within the limits".
- The limits are saved in the recording file (`limits` per channel, only when
  set).
- For Plt you set the limit yourself: 1 by EN 50160 (the grid) or 0.65 by IEC
  61000-3-3 (equipment).

## Statistics between the cursors (0.999.140)

With both cursors set, the side panel gets **Between A and B** under the cursor
table: a short block per channel, also math channels, computed over the samples
between A and B (the order of the cursors does not matter).

| Value | Content |
|---|---|
| Mean | The mean. A BOOL gets TRUE instead: the share that is TRUE, in percent. |
| RMS | The root of the mean square, mean included. |
| AC RMS | RMS around the mean (the standard deviation). A sine of amplitude A gives A/√2, whatever the offset. |
| Min, Max, P-P | The smallest and largest values, and the difference between them. |
| Frequency, Period | Rising crossings of the mean per second, from the first to the last, and the period. |

- The frequency uses a hysteresis of a tenth of the span (P-P), so noise on a slow
  signal does not count as crossings. Each crossing is placed between its two
  samples. At least two rising crossings are needed; it is best to have a little
  more than two periods between the cursors. For a BOOL the rising edges are
  counted.
- Missing values are skipped. TIME is shown in ms.

## Views: y(t), XY, FFT and f(t)

- **XY:** one channel against the other visible analogue channels, over the
  samples in view or between cursors A and B. The newest sample is a dot.
- **FFT:** the amplitude spectrum of the visible analogue channels over the same
  samples: the newest 2ⁿ samples (up to 65 536), with a Hann window and the mean
  subtracted; linear scale or dB; the peak per channel at the top right; the
  wheel zooms, a drag pans and a double-click shows everything.
- **f(t), spectrogram** (0.999.150): the spectrum of one analogue channel over
  time, time across and frequency up, the strength as colour from dark violet
  (weak) to light yellow (strong) with a dB scale.
  - Choices: the channel, the size (64 to 4096 samples per spectrum: more gives
    finer frequencies, fewer finer times) and the dynamic range (40–100 dB below
    the strongest). The line shows Δf and Δt.
  - The spectra have a Hann window and half overlap; with many samples in view
    they are spread to at most one per screen point. With both cursors set, only
    the samples between A and B are used (0.999.154).
  - **Log f** gives a logarithmic frequency axis from Δf, with 1, 2 and 5 per
    decade (0.999.153). Shift+wheel in the plot, or the wheel over the frequency
    axis, zooms in frequency around the pointer; a vertical drag pans (stopping at
    0 Hz and the Nyquist frequency); "All frequencies" shows everything again.
    The image has one row per screen point, and the level between two frequency
    steps is blended in dB.
  - The pointer shows time, frequency and level (dB and amplitude).

## Power quality

### Harmonic power (0.999.155)

- In the FFT view the side panel has **Harmonic power**: choose a voltage (U) and
  a current (I) among the analogue channels.
- The fundamental is found from the voltage's zero crossings, and the newest
  whole periods are used (between the cursors when both are set, otherwise in
  view).
- For each harmonic n a Fourier coefficient is computed exactly at n · f₁, so
  there is no leakage between harmonics as an FFT step can give.
- The table shows n (the frequency on hover), RMS of U and I, the phase angle φ
  (positive when the current lags), and active power P and reactive power Q per
  harmonic. The fundamental is always shown; a harmonic is shown when above 0.5 %
  of the fundamental. Σ of P is the active power over the periods. THD for
  voltage and current stand at the bottom.
- The highest harmonic must lie at least half a fundamental below half the
  sampling frequency (at 1 ms and 50 Hz: up to the 9th). The table goes up to the
  50th.
- Without two whole periods, with fewer than 8 samples per period or with holes
  in the data, the table shows an explanation instead of numbers.
- **Copy table** puts all harmonics on the clipboard as tab-separated text with
  full precision, heading, sums and THD. The decimal sign is a point.

### Three-phase (0.999.157)

- **Three-phase** gives a choice of voltage to neutral and current for each of
  L1, L2 and L3. Each phase finds its own fundamental and is computed on its own.
- **The overview** has one row per phase with U and I (RMS with harmonics), P, Q,
  S = U·I and the power factor. The Σ row sums P, Q and S, with the power factor
  ΣP / ΣS. **Unbalance** for U and I is the largest deviation from the mean of
  the three, divided by the mean.
- Below the overview you choose which harmonics table is shown: L1, L2, L3 or Σ
  (P and Q per harmonic summed over the phases). Copy table gives the overview and
  each phase's harmonics.
- Q is the sum of Q per harmonic with its sign; it is not the same as √(S² − P²)
  from `reactive()`, which also includes distortion between harmonics.
- It assumes phase voltages to neutral (a four-wire network). With line voltages
  only, the power per phase is wrong.

### Harmonics as bars and limits (0.999.158–164)

- **Harmonics as bars** in the FFT tool bar replaces the spectrum with bars from
  Harmonic power: two bars per order, voltage and current, in the channels'
  colours and in percent of their own fundamental. The scale follows the
  harmonics, so the fundamental reaches above the top and is marked "100 %". In
  three-phase the bars show the phase chosen in the table (L1 for Σ).
- **Voltage limits:** none, EN 50160 or IEC 61000-2-2, drawn as a stroke over each
  U bar; a bar above the limit gets a red edge, and a status line says which
  orders are over. The voltage THD is shown with its limit (≤ 8 %).
  - EN 50160 (% of the fundamental, up to the 25th): 2: 2, 3 and 7: 5, 4: 1, 5: 6,
    9, 19, 23, 25: 1.5, 11: 3.5, 13: 3, 15 and 21: 0.5, 17: 2, even 6–24: 0.5.
  - IEC 61000-2-2 (compatibility levels in public low-voltage networks, up to the
    50th): 2: 2, 3: 5, 4: 1, 5: 6, 6 and 8: 0.5, 7: 5, 9: 1.5, 11: 3.5, 13: 3,
    15: 0.4, 21: 0.3 %; odd orders from 17 that are not multiples of 3:
    2.27·17/h − 0.27; odd multiples of 3 from 27 to 45: 0.2; even from 10:
    0.25·10/h + 0.25.
- **Current limits:** none, or IEC 61000-3-2 class A, B, C or D (equipment up to
  16 A per phase):
  - **Class A** in amperes, for example 3: 2.30, 5: 1.14, 7: 0.77, 9: 0.40 A,
    0.15·15/h for odd orders from 15 and 0.23·8/h for even from 8.
  - **Class B:** 1.5 × class A.
  - **Class C (lighting)** in percent of the fundamental: 2: 2, 3: 30·λ, 5: 10,
    7: 7, 9: 5, and 3 for odd orders from 11 (λ is the power factor from the
    table).
  - **Class D (PCs and TVs up to 600 W)** in mA per watt: 3: 3.4, 5: 1.9, 7: 1.0,
    9: 0.5, 11: 0.35, and 3.85/h from 13 (P from the table), never higher than
    class A.
  - The current channel must be in amperes, because classes A, B and D are
    absolute limits.
- **A snapshot, not a measurement by the standard.** EN 50160 assesses 10-minute
  means over a week (95 % of the time). The scope shows the span in view or
  between the cursors.

### Flicker by IEC 61000-4-15 (0.999.165)

A flickermeter for the 230 V lamp, with the waveform of a voltage as input:

1. The voltage is divided by its own RMS, a running mean over 27.3 s once that
   much has been recorded.
2. Squaring.
3. High-pass at 0.05 Hz, a 6th-order Butterworth low-pass at 35 Hz (42 Hz for a
   60 Hz grid), and the weighting filter for lamp and eye with the standard's
   constants.
4. Squaring and a mean over 300 ms. This gives Pinst.
5. Pst from the levels Pinst exceeds for 0.1 %, 0.7–1.5 %, 2.2–4 %, 6–17 % and
   30–80 % of the time, with the standard's weights. Plt = ∛(ΣPst³ / 12).

- The meter calibrates itself: it runs 8.8 Hz sine modulation of 0.25 % at the
  same sampling rate and scales so that Pinst = 1. The scale is kept per sampling
  time.
- `pinst(u)` has no value for the first 2 seconds while the filters settle.
- 50 or 60 Hz is found from the first 0.3 seconds of the signal.
- The waveform must be sampled at least 8 times per period (2.5 ms at 50 Hz).
  Slower sampling, or a signal without the mains frequency, gives no value. A hole
  in the data restarts the meter.
- **Only the 230 V lamp.** The weighting filter for the 120 V lamp is not
  included.

### Saved in the project

The view choices are saved per PLC in the project file, each field only when it
differs from the default, so older Studio versions read the file as before:

```toml
[devices.scope]
spectrogram_log = true
spectrogram_band = [20.0, 80.0]
harmonic_u = "MAIN.U_L1"
harmonic_i = "MAIN.I_L1"
three_phase = true
fft_bars = true
voltage_limits = "en50160"
current_limits = "a"
```

U and I are stored as paths, so the choice holds when channels are moved or
added. A frequency band upside down is read as no band.

## Views of your own (0.999.357)

"Plots" is the scope as described above. Beside it stand the user's own views, as tabs:

- **+ View** opens a menu in groups by field of work: *General* (time series, FFT and spectrogram, XY,
  events and comparison), then the fields of the installed analyses, such as *Process control* and
  *Power systems*, and the user's own templates. Last: an empty view, and importing a template.
- A view has panels: the scope's own (channels over time, XY, FFT, spectrogram, channels and
  cursors, events) and those of analyses. **+ Panel** adds one. Drag a panel by its name to split,
  stack or move it, drag the borders, and × takes it away.
- **This view** renames, duplicates and deletes the view, and saves it as a template.
- **Channels and settings** chooses the channel of each input of the analysis and its settings.
  Channels are proposed from their names (`UL1`, `Grid_U_L1`, `IL1` …).
- The recording, the cursors and the time in view are shared by all views; a view keeps its own
  time window. With cursors A and B the analysis takes the samples between them; with only A it
  shows the moment at A; otherwise the newest in view. A click in an analysis' curves over time
  places A.
- The views are kept per PLC in the project (`[[devices.scope_views]]`), and a trace remembers
  which view it was saved in. A trace imported from a template brings its view.

### Power analysis (package org.procerion.power)

Two suggested views, *Phasors* and *Power quality*, with these panels: phasor diagram, positive,
negative and zero sequence (each to its own scale), phase quantities (fundamental), sequence
components, unbalance and frequency, power and distortion (P, Q, S, power factor, THD), highest
distortion, harmonics of the voltages and currents with the limits of EN 50160, and the voltage
and current curves.

- The fundamental is fitted by least squares to whole periods, so the period need not be a whole
  number of samples and the frequency is measured.
- **The task decides what can be seen.** 1 ms gives 20 samples per 50 Hz period and harmonics to
  about the 9th; the view says how far it reaches. The analogue input must be as fast: many
  cards filter 50 Hz away.
- With a power measurement module, choose *The channels hold: RMS values* and give the RMS values,
  and optionally the phase angles and the frequency.
- One moment is shown. EN 50160 is about ten-minute means over a week, so the view is an
  indication, not a verification.
- To try it without hardware: `examples/st/PowerSignals.st` in a task of 1 ms. Setting `Fault` to
  TRUE makes a short circuit.

**Power and energy** (package 0.2.0, Studio 0.999.359): P, Q and S over the time in view, the power
triangle, voltages and cos φ over time, a table per phase, and energy in and out.

- P, Q, S and cos φ are those of the fundamental, so S² = P² + Q² and the triangle closes. *Power and
  distortion* in the view *Power quality* has the values with harmonics and the power factor.
- Energy is counted from every sample of the recording, whatever is in view, with the harmonics the
  samples hold. In or out is decided per 200 ms (whole periods at 50 and 60 Hz). Samples that were
  lost are told as time not counted, never filled in. **Set to zero** starts over.
- **The counters live as long as the recording and the analysis.** They are for a measurement; a
  register that must last belongs in the PLC program.

**Impedance** (package 0.2.0): the fundamental's Z = U/I in the R/X plane with its path through the
time in view, a table, and |Z| and its angle over time. A click on the path or the curves places
cursor A at that moment.

- *Impedance of*: each phase (phase to neutral, without compensation for the earth return), or
  between phases, (U1 − U2)/(I1 − I2).
- Each point is worked out over *Periods per point* (1 as standard). Around a sudden change a point
  mixes before and after, so the path between the load and the fault is the window's, not the
  network's.
- *Reference zones* are two quadrilaterals after the reaches and the line angle in the settings. They
  are something to compare with, not a relay's characteristic, and nothing trips.
- A current under 1 % of the largest in view gives no impedance.
- *Positive current* turns the currents when the transformers count the other way.

**A network without neutral** (IT and TT with 230 V between phases; package 0.3.0): set *Network* to
*Without neutral* and give the voltages between phases, 1-2, 2-3 and 3-1.

- Two of the voltages and two of the currents are enough: each set adds up to 0, so the third follows
  from the two others.
- Power is worked out from the voltages to the centre of the three phases. The sum of P and Q is right
  however unequal the load is. The value per phase is only a share of it, since a load between two
  phases belongs to neither of them alone.
- The phasors and voltage tables show the voltages as measured. The zero sequence cannot be seen in
  voltages between phases and is given as "–".
- Impedance between phases is the same as with neutral. Per phase it is taken to the centre.
- With RMS values from a module, the angles of the currents are from their phase voltage to the
  centre, which lies 30° behind the voltage to the next phase in a balanced network.
- When voltage 1 has a name such as `UL1L2` or `U12` and *With neutral* is chosen, the analysis says so.
- To try it: `NoNeutral` = TRUE in `examples/st/PowerSignals.st`, and record `UL1L2`, `UL2L3` and `UL3L1`.

### View templates (0.999.361)

A view put together once can be used again, and given to others:

- **This view → Save as template…** asks for a name, a field of work (an existing group or a new
  one), an icon and a description. The view then stands in the **+ View** menu of every project.
- A template has the panels, their layout, the analyses with their settings, and the names of the
  variables. Used on another PLC, a variable is found by its path, or by its name when only one
  variable has it. The rest are proposed from the usual names, or chosen under *Channels and settings*.
- Templates are `.pscopeview` files (JSON) in `Documents/Procerion/Scope views` (or the folder in
  `PROCERION_SCOPE_VIEWS`); *My view templates* in the menu opens it. **Import view template…** opens
  a view from a file and keeps a copy there.
- A template with an analysis that is not installed says which package it needs.

### Control analysis (package org.procerion.control, 0.999.361)

Two suggested views under *Process control*. The setpoint and the measurement are needed; the output,
its P, I and D parts and the tuning (Kp, Ti, Td) are optional.

**PID analysis** finds the steps of the setpoint in view and shows the newest, or the one cursor A
stands in:

- Dead time (until 2 % of the way), rise from 10 to 90 %, peak, overshoot, settling within the
  tolerance, the error at the end, IAE and oscillation, with flags on the curves.
- *Before and now* compares the step with the one before in the same direction, also as curves on top
  of each other. **Keep as before** holds one step while the tuning is changed, also into the next
  recording. IAE is compared per unit of the step and over the same time.
- Record Kp, Ti and Td too, and each step says which tuning it was made with. A `TIME` is shown in
  seconds.
- Figures that cannot be read from the recording are "–". A loop that has not settled before the next
  step has no settling time; wait longer between the steps.
- The task and the recording must be fast beside the loop: at least some ten samples in the rise.

**Loop quality** needs no step: the share of the time within the tolerance, mean, RMS and largest
error, oscillation with its period, and how much the output moves, turns and lies at a limit. It suits
a long recording of normal operation. *Measurement over output* shows a valve that sticks or a loop at
its limit.

- *Tolerance* 0 means 5 % of the step, and *Smallest step* 0 means that the analysis decides.
- The analysis only shows figures. It proposes no tuning and writes nothing to the PLC.
- To try it without a plant: `examples/st/PidLoop.st` in a task of 100 ms. Kp 4 with Ti 20 s settles in
  some 85 s, Kp 8 with Ti 12 s in some 14 s with 3 % overshoot, and Kp 30 with Ti 8 s swings.

### Ventilation analysis (package org.procerion.hvac, 0.999.362)

Two suggested views under *HVAC and building automation*. The channels are temperatures and relative
humidities of the outdoor, supply, extract and exhaust air and after the heat recovery, the two
airflows, the power of the two fans and the pressure drop of the two filters. All are optional: a figure
that needs a missing one is "–".

**Moist air** draws the points of the unit and the way between them, as temperature over water content
(Mollier) or water content over temperature, with lines of equal humidity and enthalpy. Beside it stand
humidity, water content, dew point, enthalpy and wet bulb of each point, and what happens to the air
from one to the next (heated, cooled, humidified, dried), with heat and water when the airflow is known.

- A humidity that is not measured follows from the point before, as long as nothing condenses. Such
  figures are marked with ≈.
- *Air pressure* is set for the place; 1013.25 hPa is sea level.

**Air handling unit** shows, now and over time:

- the efficiency of the heat recovery by the supply and by the exhaust air, and the heat given and taken,
- the heating or cooling after it,
- SFP: the power of both fans over the larger airflow, in kW/(m³/s),
- the supply flow beside the extract flow, and the filters with a limit and over the airflow, because a
  filter's pressure drop follows the flow.

Choose the units of airflow and fan power under *Channels and settings*, and whether the flow is told at
the air's own condition or as standard air (1.2 kg/m³). The analysis writes nothing to the PLC. To try it
without a plant: `examples/st/AirHandlingUnit.st` in a task of 1 s, with `Efficiency`, `FilterDirt`,
`FanSpeed` and `OutdoorMean` to change from Watch.

Analyses are programs of their own in packages; Studio only draws what they give. See
[WRITING-AN-EXTENSION.md](WRITING-AN-EXTENSION.md#an-analysis-for-the-scope).
Code: `scope_views.rs`, `scope_analysis.rs` (the process), `scope_panels.rs` (drawing),
`scope_view_templates.rs`, `extensions/power`, `extensions/control`, `extensions/hvac`.

## Events and comparison (0.999.358)

**+ View → Events and comparison** puts records of the same event on one time axis: COMTRADE from
protection relays and fault recorders, saved scope recordings (`.pscope`, black box) and what the
scope holds now ("+ This recording"). At most eight; they are not kept in the project.

- **COMTRADE** (IEEE C37.111 / IEC 60255-24): revisions 1991, 1999 and 2013, `.cfg` with its `.dat`
  or one `.cff`, data as ASCII, BINARY, BINARY32 and FLOAT32. Primary values by the record's ratio.
- **Records** lists clock, sampling, length, format and missing values, and lines the records up
  with the first one:
  - by the clocks (UTC when the file tells the zone, with the clock's quality when it tells that),
  - by the triggers,
  - by the waveforms: the change since one period earlier is matched first, so a whole period is not
    taken for another, then the whole waves; the likeness is shown in %. It needs voltages or
    currents of the same phases, sampled at least eight times a period,
  - by hand, in ms.
- **Compared records** draws voltages and currents by phase (the first record whole, the others
  dashed) and the states that change. The wheel zooms, a drag moves, a double click shows
  everything, a click places the marker, and "Marker is 0" counts from it.
- **Sequence of events** merges the triggers, every change of state, the scope's own events and the
  moments where one period's RMS passes a limit (voltage under 70 %, current over 200 % of the
  record's first period; both can be set). Search, click to go there, export CSV.
- **Open in the scope** (or Open recording… with a `.cfg`/`.cff`) shows a record as the scope's own
  recording, so cursors, FFT and the power analysis work on it.

A recording of the PLC has no wall clock: it is lined up by its trigger, the waveforms or by hand.
Code: `comtrade.rs`, `records.rs`, `records_ui.rs`.

## Measuring instruments (0.999.371)

**+ Instrument** beside the plot connects a measuring instrument through an extension
([contract](WRITING-AN-EXTENSION.md#a-measuring-instrument-for-the-scope)). Its measurements are channels
named `<instrument>.<channel>`, with a unit, and take part in cursors, math channels, FFT, traces, files
and analyses like the PLC's. With instruments alone a recording needs no runtime and no build. The
package `org.procerion.instruments`, has these:

- **SCPI instrument** (0.999.372): multimeters, power supplies, power analysers and loggers over the network (port
  5025), a serial port, or USB and GPIB through the VISA the user has installed (NI-VISA, Keysight IO Libraries, R&S VISA;
  nothing of it comes with Procerion). *What it is set to measure* sends `READ?` and takes the unit from `FUNC?`; *Its last
  measurement* sends `FETC?`; *My own questions* is a table with a name, a unit and a question per value. Only
  questions are sent: a line without `?` is refused, and so are `*CAL?` and `*TST?`. A `MEAS…?` question sets the
  instrument to that measurement, as SCPI says.
- **Modbus meter** (0.999.372): TCP or RTU, with a table of registers (kind, address from 0, format, factor) or a known
  meter: Eastron SDM630, SDM120 and SDM230. Only functions 1 to 4 are used.
- **Simulated instrument**: an air meter, a power analyser and a multimeter that are not there.

- **One time row.** The fastest source, an instrument or the PLC, decides the samples. The others keep their last
  value until the next, and have none when it is older than three of their periods and half a second.
- **Clocks.** The instrument's and the PLC's clocks are set against the computer's from when messages are sent
  and arrive, and follow slowly, so a curve has no steps. *Recording information* says how far apart the PLC and the
  instruments may be; with a slow connection or a slow task it is tens of milliseconds.
- **Trigger.** The PLC triggers, so a trigger needs a channel of the PLC; the instruments are shown in the same window.
  The black box on the PLC has only the PLC's channels.
- **Lost contact.** The recording goes on with gaps, and Studio connects again by itself.
- Instruments and their settings are saved with the project (`instruments` on the device) and connect only when
  asked to. Studio only reads them.

Channels from instruments come after the PLC's and before the math channels. At most 8 instruments with 32 channels per recording.
Code: `scope_instruments.rs`, `plc_runtime_client::instrument`, `extensions/instruments`.

### Files from loggers (0.999.372)

**File → Open recording…** and **Add records…** take a CSV file from a data logger or an instrument. The file tells
itself how it is written: `;`, tab or comma between the columns, lines above the table, a line of units or units in the
names (`Temp [°C]`), decimal comma or point, and the time as a date and a time in one or two columns, a time of day, or
seconds. 03/04/2026 is the third of April unless another row or an AM or PM tells otherwise. Rows with the same second are
spread evenly, and the first 16 columns are shown. The clock is taken as written, so records can be lined up by their
clocks. Code: `logger_csv.rs`.

## Adjusting and checking a plant (0.999.373)

Two views in the menu's group *Adjusting and checking*, and a report. The channels come from instruments, the PLC or a
logger's file; a value can also be read off an instrument and typed. Nothing is written to the PLC.

- **A reading** is the mean of the newest seconds (10 at first) while recording, or of what lies between cursors A and B
  when nothing is recorded; the end of a recording that has stopped is never taken for now. It is *steady* when the two
  halves of the time differ by less than a quarter of the tolerance. More than a fifth missing gives no reading.
- **Sensor against reference** (`scope.sensors`): points of the sensor and the reference, each judged against the tolerance.
  With the uncertainty of the instrument U a deviation is within when |d| + U ≤ tolerance, outside when |d| − U is over it, and
  *not certain* between. The correction is the least-squares line from the sensor to the reference; the gain is only worked out
  when the points span at least ten tolerances, otherwise the offset alone. It is not proposed when points stay outside
  the tolerance afterwards or the gain is outside 0.5–2. It is given as a line of ST, or as the new ends of the scaling.
- **Airflow per valve** (`scope.airflow`): the airflow, or q = k · √Δp with the k-factor kept in each reading, in m³/h or l/s. The
  common ratio is all the air over all of the design. The valve furthest over it is to be closed to design × common ratio;
  when every valve is within the tolerance of the common ratio, the fan is to go 1/ratio times as fast (pressure ×², power ×³,
  with every damper as it is). The valve with the lowest ratio stays open, and one that alone gets too little is pointed out.
- **Report** (`scope.commissioning`): PDF, HTML and CSV in Studio's language, with customer and site from the project
  information, the instruments used, every point, the airflow as found and as left, and what is still outside.

It is kept as `commissioning` on the device in the project, and left out of a template saved without the project's
information. Code: `commissioning.rs` (arithmetic), `commissioning_ui.rs`, `commissioning_report.rs`.

## Tested

- COMTRADE: every data type, two rates, time stamps only, one-file records and broken files in unit
  tests, and the sample files of the open python-comtrade project (`real_records_are_read`, ignored).
- Runtime `scope::tests`: the ring buffer, every n-th run, numbers from values,
  rising edges with two windows and lost windows, a single falling edge, an early
  trigger with shorter history, events belonging to the right sample and
  following blocks, windows and the black box, recordings carried through an
  upload (with continuous time and U) or ended without the channel, the task or
  with another type.
- `scope::controller_tests` with a running controller: each cycle included with
  exactly 10 ms between time stamps; STRING, an unknown task and a wrong build
  refused; stop and a new program end the recording; force and release on the
  samples that show them; upload and alarm in the same recording; notes in the
  scope and the black box at the same counter value, also when the black box has
  gone through an upload.
- `blackbox::controller_tests`: saved at a trigger with the trigger point in the
  middle and every cycle included; saved on request; only the newest kept;
  deletion and refusal of invalid ids; a new program without a black box switches
  it off; the watchdog saves only a new fault; alarms saved with the alarm in the
  middle, a cleared alarm not saved, a new alarm right after counted as
  suppressed, and alarms of the alarm configuration saved by the runtime itself.
- `plugins/procerion` `tests/control.rs` through the adapter process and TLS, as
  from Studio: every cycle recorded, a single trigger, the black box (set-up from
  the program folder, Save now, list, fetch, delete), a write arriving as an
  event, alarm notes and notes on read samples.
- `plc-runtime-client` `scope::tests` and the contract tests, with examples in
  `docs/plugin-api/v1/examples.json`.
- Studio `scope::tests`, `scope_math`, `scope_expr`, `scope_filter`,
  `scope_flicker`: requests, blocks and stop; rounded axis values; 200 000 samples
  drawn with lanes and cursors in under 5 s in debug; triggered windows from their
  trigger; math channels in stream and windows (never sent); saving and opening
  with math channels, events and limits; references by name with an offset; the
  FFT finding a 1 Hz sine; statistics between the cursors; expressions with
  precedence, names in braces, functions with memory over holes and blocks equal
  to a full computation; windowed functions against reference values over 200 000
  samples; power (230 V and 10 A at 50 Hz with 60° shift gives P = 1150 W, S =
  2300 VA, Q = 1992 var, power factor 0.5; the phase within 0.2° at 1 ms);
  harmonics (5 % fifth in the voltage and a current with third and fifth
  harmonics, not on whole periods, give the expected P, Q and THD); three-phase
  sums and unbalance; the limits of EN 50160, IEC 61000-2-2 and IEC 61000-3-2;
  the spectrogram with a sweep and a fixed tone, zoom and log axis; flicker (the
  standard's rectangular changes for Pst = 1 at 7, 110 and 1620 changes per minute
  give Pst between 0.999 and 1.029; sine modulation at 8.8, 5 and 20 Hz gives
  Pinst = 1 within 5 %); the trigger level dragged in the plot with egui pointer
  events.
- `ui_preview` draws the scope (y(t), XY, FFT, spectrogram, harmonics, bars,
  three-phase, smoothing, the black box panel) in dark and light theme.

## Next (plan)

- **Commissioning:** the same for water (flow per valve and circuit), and a valve's own channel, such as a VAV damper's measurement.

- **More fields:** VAV and actuators, process identification, heating curves, hydronics and heat pumps, as packages of
  analyses. Several of them need more than the 16 channels a recording has now.
- **Time of day** on the time axis, for recordings over hours and days.
- **A drawing of the plant** with live values as a panel.
- **Comparison:** the PLC's wall clock in its recordings, so they line up with relays by the clock,
  and export to COMTRADE.
- **Black box:** export of a recording from the PLC straight to a file, and saving
  only for alarms of a given severity.
- **Events:** notes that can be changed on the PLC too, and alarms from
  `procerion-visu` without a gateway.
- **Analysis:** current limits above 16 A (IEC 61000-3-12) and flicker for the
  120 V lamp. Both wait for the standard's tables, since the values cannot be
  checked without them.
