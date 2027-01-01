---
title: Scope, traces and black box
category: studio
keys:
---
The scope records variables in every cycle on the PLC, on the runtime's own clock, and shows them as curves with cursors, zoom and analysis. It needs the Procerion Runtime (v0.25.0 or newer).

## Recording

- Open the scope with Debug → Scope, or with Scope in Watch.
- Add channels: search in the field above the channels, which finds every variable of the program, drag a variable here from Watch, or right-click it in Watch or in a program and choose Add to scope. Up to 16 channels: BOOL, numbers and TIME.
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

## Views of your own

- Choose + View over the tool bar for a view of your field of work, one of your own templates or an empty view. Plots is the ordinary scope.
- This view → Save as template… keeps a view for other projects, with a field of work and an icon. The files lie under My view templates and can be given to others; Import view template… opens one.
- + Panel adds a panel. Drag it by its name to split, stack or move it; × takes it away. This view renames, duplicates and deletes.
- The package Power analysis gives phasors, sequence components, unbalance, power and harmonics of three voltages and currents. Choose the channels under Channels and settings; Studio proposes them from names such as UL1 and IL1.
- Power and energy shows P, Q and S over time, the power triangle and energy in and out. Energy is counted while recording and ends with the recording; keep a lasting register in the PLC program.
- In a network without neutral (IT or TT, 230 V between phases) set Network to Without neutral and choose the voltages between phases. Two voltages and two currents are enough; the total power is right, the value per phase is only a share of it.
- Impedance shows Z = U/I in the R/X plane with its path and optional reference zones. The zones are for comparison, not the settings of a relay.
- PID analysis (the package Control analysis) reads dead time, rise, overshoot and settling from a step of the setpoint. Press Keep as before, change the tuning and step again to see the two beside each other. Loop quality shows how well the loop keeps its setpoint in normal operation. The analysis writes nothing to the PLC.
- The package Ventilation analysis has Moist air (the unit's points in a Mollier or water content diagram, with dew point and enthalpy) and Air handling unit (heat recovery, SFP, airflow and filters). ≈ marks a humidity that is not measured but follows from the point before.
- Place only cursor A to see one moment, or A and B for the samples between them.
- Curves need a fast task and a fast input: 1 ms gives 20 samples per 50 Hz period. With a measuring module, let the channels hold RMS values instead.
- + View → Events and comparison puts records of relays (COMTRADE), saved recordings and this one on one time axis, lined up by clocks, triggers, waveforms or by hand, with one list of every event. Open in the scope lets the cursors, FFT and Power analysis work on a relay's record.

## Measuring instruments

- The button **+ Instrument** beside the plot connects a measuring instrument, and its measurements become channels beside the PLC's. Instruments come with the extension Measuring instruments; it has a simulated one to try with.
- **SCPI instrument** is for multimeters, power supplies, power analysers and loggers on the network or a serial port, and on USB and GPIB when VISA is installed. With nothing else chosen it reads what the instrument is set to measure; with your own questions each row of the table is a channel.
- **Modbus meter** reads energy meters and other meters over TCP or RTU, with a table of the registers or a known model.
- A CSV file from a logger is opened with File, Open recording.
- Without channels from the PLC the scope can record the instrument alone, with no connection and no build.
- The fastest of the PLC and the instruments decides the samples. The others keep their last value until the next one comes.
- Recording information says how far apart the times of the PLC and the instrument may be.
- When the instrument loses contact, the curve has a gap, and Studio connects again by itself.
- Studio only reads the instrument, it sets nothing on it.

## Adjusting and checking a plant

- **+ View → Sensor against reference** holds a sensor of the plant against a reference instrument. The reference is a channel, or you read it off the instrument and type it.
- Take a point at low, middle and high values. Studio shows the deviation against your tolerance and works out the correction: an offset, or offset and gain when the points are far enough apart. Copy the line of ST, or use the new scaling, not both.
- **+ View → Airflow per valve** has the valves of a system with their designed airflow. Add them one by one, or paste them from a spreadsheet. Measure the airflow, or the pressure and the valve's k-factor.
- After each reading the view goes on to the next valve. Next step says which valve to close and how far, and what the fan's speed should be when the valves share the air as designed. ▼ marks the valve that stays fully open.
- A reading is the mean of the newest seconds while recording. Wait for Steady. In a recording that is stopped or opened from a file, place cursors A and B around the part to use.
- **Commissioning report** makes a PDF or HTML page for the customer with the instruments, the results before and after, and room for signatures, and a CSV file with every reading. The readings are saved with the project.

## Scale and smoothing

- The settings button on the channel card → Scale to a unit: two points (raw → shown) and a unit, for example 0 → 0 ppm and 32760 → 2000 ppm. Values, cursors, statistics, math channels and the trigger level are then shown in the unit.
- The same menu → Smooth: Median (removes short spikes and dips, keeps steps sharp and on time), Moving average or Low-pass (lags as a filter in the PLC would). The window or time constant is in seconds. The raw curve is drawn faintly behind.
- This is only how it is shown: the recording, the trigger and the black box use the raw values, and saved recordings and traces keep the raw values together with the scale and smoothing.
- In expressions, median(x, s) gives the middle value of the last s seconds.

## Events and notes

- The marks in the plot show writes (W), forces (F), releases (R), overruns (!), a new program (U), alarms (A) and your own notes (N). Events ({}) in the panel on the right lists them, with search, a filter by type and jumps. A variable that is written again and again gets only short ticks at the top and is left out of the list; Repeated shows it.
- Alarms come from the alarm configuration (the Procerion Runtime v0.45.0 or newer marks them itself), from the HMI gateway and from the Visu preview.
- Right-click in the plot → Add a note here… With a runtime from v0.31.0 the note is also kept in the recording on the PLC.
- File saves and opens recordings (.pscope), exports CSV and keeps a reference to compare with.

## Traces

A scope setup can be kept with the PLC in the project as a trace: channels, task, trigger and view, but not the samples.

- Add object → New trace …, or File → save the setup as a trace in the scope. The traces are under the PLC in the tree, under Traces.
- Click a trace to set the scope up that way. When the setup has changed, the bar at the top offers Save to trace and Reset.

## Black box

The black box is a recording that always runs on the PLC. The window around a moment is saved as a file there and can be fetched later, also when Studio was not connected. It needs the Procerion Runtime v0.27.0 or newer.

- Open it with Black box under the PLC in the project tree, with Open the black box … in the alarm configuration, or with the Black box button in the scope's toolbar (the Recording group). The panel is on the right, under the channels.
- Tick Record a black box on the PLC. It takes the scope's channels, task and trigger; Take the scope's channels and trigger fetches them again.
- Window and Before give the window's length in samples and how much comes before the moment. Keep is how many recordings the PLC keeps. At most every spares the flash at triggered saves and alarms.
- It saves when its channel triggers, with Save when the watchdog stops the program, with Save when an alarm comes (the alarm configuration with runtime v0.45.0, the HMI gateway on the PLC from v0.30.0), and when you press Save now.
- The setup belongs to the PLC in the project and is sent with the next upload.
- The list shows the recordings on the PLC with time and reason. Open shows one in the scope with the moment at t = 0, and × deletes it.

## Profiler

Debug → Profiler shows what each POU costs on the PLC (Procerion runtime v0.90.0 or newer).

- Turn on Measure the time of each POU in the program, then build and upload. Every PROGRAM, FUNCTION_BLOCK, FUNCTION and METHOD is measured; each call costs two readings of the clock, so turn it off when you are done.
- The table shows, per POU, its own time in the latest run of a task (without the calls it makes), the time with its calls, the calls in that run, the means, the longest call and all calls. Share is the POU's part of all own times together.
- Reset the counts sets the calls, means and longest call back to 0. Copy the table gives it as text for a spreadsheet.
- Scope records the time of each run of a POU in the scope, next to the program's own signals. Watch can read the figures too: they are the variables PROCERION_PROFILE.<POU>.<FIELD>.

## Debugger

Debug → Debugger stops the program at a line and lets you go through it line by line (Procerion runtime v0.91.0 or newer).

- Tick Build with debugging, then build and upload. Each line gets a check, so the program gets a little slower; turn it off before the plant goes into operation.
- Click in the margin to the left of the ST editor, or press F9, to set or remove a breakpoint. A breakpoint on a line without a statement (a declaration, END_IF) takes the next line with one in the same POU.
- When a task reaches a breakpoint, Studio opens the line and marks it. Only that task waits; with a thread per task the other tasks go on.
- Continue (F5) goes on to the next breakpoint. Step over (F10) goes to the next line, Step into (F11) also into a block, function or method it calls, Step out (Shift+F11) to the line after the call.
- The call stack shows the POUs from the task down to the line; a click opens one.
- While the program waits, Watch and the editor show its values there, and a value can be written (not forced). The outputs keep their values and the I/O is not exchanged; a fieldbus coupler may switch its outputs off with its own watchdog. The runtime's watchdog leaves a waiting task alone.
- A stop, an upload or Remove all breakpoints lets the program go on.
- In an FBD, LD or SFC object, tick the networks or steps in the Debugger window to stop there: an FBD or LD network stops at its first statement, an SFC step each cycle it is active. Studio opens the network when the program stops there.
- A breakpoint can have a condition, such as Count > 10 AND NOT Done, and a hit count: it stops only when the condition holds, and only at every n-th time (runtime v0.92.0 or newer). A name without a path is a variable of the object's instance when the object has one instance; write the full path otherwise. A breakpoint with a condition has a hollow dot in the margin.

See also [[WATCH]] and [[HMI]].
