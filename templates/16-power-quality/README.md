# Power quality in a switchboard

Norsk: [README.nb.md](README.nb.md)

A complete Procerion Runtime project that measures the power quality of a 230/400 V main
switchboard: the waves every millisecond, and from them voltages, currents, power, harmonics,
unbalance, energy and voltage events. A model stands in for the network and the plant, so it all
runs on your computer without hardware. It is also made to try the scope with.

## Try it without a PLC

**A recording:** make the project, open the scope, and choose **File → Open recording…**. The
recordings are in the folder `templates/16-power-quality/recordings` where Studio is installed.
Choose a view on the tabs above the plots:

| Recording | What happened | Views to look at |
| --- | --- | --- |
| `motor-start.pscope` | A 37 kW motor starts direct on line: 210 kVA, and the voltage falls to 88 % | Power and energy, Waves |
| `harmonics.pscope` | A drive, with the capacitors in: 8.6 % distortion, the 7th above EN 50160 | Power quality, Frequencies, Voltage against current, Phasors |
| `voltage-dip.pscope` | L2 falls to 63 % for 400 ms | Voltage event, Phasors |
| `short-circuit.pscope` | Short circuit between L2 and neutral, about 1000 A and 0.15 Ω | Impedance, Voltage event |
| `sequence.pscope` | The whole demonstration, ten values a second | Slow values |

**Compare events** puts several recordings on one time axis: **Add records…** and choose the dip
and the short circuit.

**The program:** press **Simulate** and open the visualization **Switchboard** with live data. The
demonstration starts by itself and goes round in 131 s: ordinary load, motor start, capacitor steps,
a drive with harmonics, unbalance, dip, swell, interruption, flicker, solar export and short circuit. Turn
it off on the page **Plant** and set the loads and the network voltage yourself. In the scope, choose a
trace (Waves, Voltage event, Motor start or Day log) and press Record.

The views with phasors, harmonics, power and impedance need the extension **Power analysis**, which
Studio's installer has, and which is also under **Extensions**.

## How it is built

| Task | Program | Language | What it does |
| --- | --- | --- | --- |
| Fast, 1 ms | `Measurement` | ST | The waves, RMS per period, the values over ten periods, and voltage events |
| Slow, 100 ms | `Demo` | SFC | The demonstration, one step per scene |
| | `Main` | ST | Energy, the capacitor bank, the list of events and the state |
| | `Limits` | FBD | Distortion, unbalance, power factor and current against their limits; also the alarms |

The blocks can be used in other projects:

- `FB_PowerMeter`: RMS, active and reactive power, power factor, cos φ, distortion, 5th and 7th
  harmonic, unbalance and frequency from six waves, over ten periods.
- `FB_PeriodRms`: RMS of the last period, new every sample.
- `FB_VoltageEvents`: dips (below 90 %), swells (above 110 %) and interruptions (below 5 % in all
  phases) with depth and duration, and 2 % hysteresis.
- `FB_CapacitorBank`: four steps, one at a time, and out at once when the voltage is gone.
- `FB_EnergyMeter`: energy bought and sold, and the highest hour.
- `FB_GridModel`: the network and the plant; only for the simulation.

The global variables `Power` and `Plant` are structures. The HMI, the scope and Watch reach their
members directly, for example `POWER.THDU`.

The project also has eight alarms (English and Norwegian), five tests (**Debug → Test manager…**) and
a black box that keeps 3 s around every voltage event on the PLC.

## With real measurements

1. Turn `Simulation` in `Measurement` off, and fill `UL1`…`IL3` there with volts and amperes from the
   input modules. Remove `Demo` and `FB_GridModel` when you no longer need them.
2. Every phase must be a new sample each millisecond. Ordinary analogue inputs are filtered and too slow
   for this; use inputs for waves, or a power measurement module that gives finished values, and then
   write them to `Power`.
3. Set the limits on the page **Plant**: the main fuse and the distortion.

At 1 ms there are 20 samples per period, so harmonics are seen up to the 9th. The meter is made to learn
from and to watch a plant with. It is not a class A instrument after IEC 61000-4-30, and EN 50160
is judged over a week of 10-minute values, not by one moment. It protects nothing: a short circuit is
broken by the fuses.

The model's capacitor bank has no reactors, on purpose: with the drive it resonates, and the distortion
grows from the capacitors that were to help.

## Made through the MCP server

The project was made as an AI assistant makes one: every program, diagram, picture, alarm and test was
written through `procerion-cli mcp`, then checked, built, tested and simulated the same way (see
`docs/MCP.md`). The sources are in `src/`:

- `*.st`, `demo.json` (SFC) and `limits.json` (FBD): the programs
- `setups.mjs`: HMI, alarms, traces, scope views, black box and tests
- `make.mjs`: makes `PowerQuality.procerion` and the recordings again:

      node templates/16-power-quality/src/make.mjs
