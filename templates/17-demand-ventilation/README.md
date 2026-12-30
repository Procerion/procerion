# Demand-controlled ventilation

Norsk: [README.nb.md](README.nb.md)

A complete Procerion Runtime project for the ventilation of a school: an air handling unit with a heat
recovery wheel, a heating coil and a cooling coil, and four zones that get the air they need after CO₂ and
temperature. A model stands in for the unit, the ducts, the rooms and the people, so it all runs on your
computer without hardware. It is also made to try the scope's ventilation and control analyses with.

For a smaller unit drawn whole in FBD, see [Air handling unit (FBD)](../12-ventilation/README.md).

## Try it without a PLC

**A recording:** make the project, open the scope, and choose **File → Open recording…**. The
recordings are in the folder `templates/17-demand-ventilation/recordings` where Studio is installed.
Choose a view on the tabs above the plots:

| Recording | What happened | Views to look at |
| --- | --- | --- |
| `winter-day.pscope` | 24 hours at −5 to −11 °C: 456 kWh recovered, 64 kWh from the heating coil, 14 kWh to the fans | Air handling unit, Moist air, Fans and filters |
| `summer-day.pscope` | 24 hours up to 28.5 °C: cooling by day, and cool night air through the building around 22 to 23 | Moist air, Air handling unit |
| `zones-winter-day.pscope` | 06:00 to 18:00: CO₂ below 960 ppm in every zone, with more air only where the people are | Zones |
| `wheel-fault.pscope` | The belt of the wheel comes off: the supply air falls to 15 °C before the heating coil has taken over | Air handling unit |
| `frost.pscope` | No hot water and no wheel at −12 °C: the water falls below 7 °C, and the unit stops | Plots |
| `temperature-steps.pscope` | The supply air setpoint up and down 3 °C, with two tunings: it settles in 32 s with gain 2, and in 7 s with gain 5 | Supply temperature |
| `demonstration.pscope` | The whole demonstration, one value a second | Day |

The two days begin and end at 14:30. **Compare days** puts recordings on one time axis: **Add records…** and
choose the winter day and the summer day.

**The program:** press **Simulate** and open the visualization **Ventilation** with live data. The
demonstration starts by itself at 06:24 on a winter morning. The building goes 60 times as fast as the
clock, so a day at school takes ten minutes, but the fans, the coils and the controllers go at their real speed.
A round has a winter day with a broken wheel, clogged filters, a fire alarm and frost danger, and then a
summer day with cooling and night cooling; it takes 22 minutes. Turn it off on the page **Plant** and set the
weather, the faults and the speed yourself. In the scope, choose a trace (Air handling unit, Zones, Supply
temperature, Duct pressure or Day) and press Record.

The views need the extensions **Ventilation analysis** and **Control analysis**, which Studio's installer has, and
which are also under **Extensions**.

## How it is built

| Task | Program | Language | What it does |
| --- | --- | --- | --- |
| Control, 100 ms | `PlantModel` | ST | The model, in the place of your input modules |
| | `ZoneControl` | ST | Air, damper and radiator for each zone, and the duct pressure they need |
| | `Regulation` | FBD | Fans, supply temperature, frost protection |
| | `Sequence` | SFC | Start, stop, smoke extraction and frost stop |
| Supervision, 1 s | `Demo` | SFC | The demonstration, one step per scene |
| | `Main` | ST | Times, setpoints, night cooling, energy and key figures |
| | `Limits` | FBD | Filters, heat recovery, supply air, CO₂ and fan power against their limits; also the alarms |

How it controls:

- **Air after need.** CO₂ from 600 to 950 ppm, or a room from 22.5 to 24.5 °C, takes a zone from its least to its
  most air. The damper holds that flow whatever the duct pressure is.
- **No more pressure than needed.** The setpoint of the duct pressure goes down until the most open damper
  is between 80 and 90 %. The fans use far less that way when few people are there.
- **One controller for the supply air,** and its output in turn: cooling, then the wheel, then heating. So it
  never heats and cools at the same time.
- **Frost:** cold water from the heating coil opens the valve. Below 7 °C for 5 s the unit stops, and stays
  stopped until it is reset on the page **Settings**.
- **Fire:** the supply fan stops, and the extract fan goes at full speed until the alarm is over and reset.

The blocks can be used in other projects:

- `FB_VavZone`: a zone with CO₂, temperature, flow control of the damper, and a radiator.
- `FB_PressureReset`: the duct pressure after the most open damper.
- `FB_PI`: PI control with limits, and a start value.
- `FB_Split`: one part of a controller's output, for a sequence.
- `FC_WaterContent`, `FC_RelativeHumidity`, `FC_SaturationPressure`: moist air.
- `FB_FanModel`, `FB_UnitModel`, `FB_ZoneModel`: only for the simulation.

The global variables `Air`, `Cmd`, `Unit`, `Order` and `Figures` are structures, and `Zones` is an array of
them. The HMI, the scope and Watch reach their members directly, for example `AIR.T_SUP` and `ZONES[1].CO2`.

The project also has seven alarms (English and Norwegian), six tests (**Debug → Test manager…**) and a black
box that keeps the ten minutes around a frost or fire stop on the PLC.

## With a real plant

1. Take `PlantModel` out of the task, and write a program in its place that fills `Air`, the CO₂, temperature
   and flow of each zone, and `Hour` from the clock of the PLC. Give `Cmd`, the dampers and the radiators to your outputs.
2. Remove `Demo`, and let `Scene.Fire` come from the fire alarm system.
3. Set the least and most air of each zone in `ZoneControl` after the design, and tune the loops on the page
   **Settings**, with the view Supply temperature or Duct pressure beside it.
4. The views **Sensors** and **Air balance** are for commissioning: compare the sensors with a reference, measure
   the airflow of each valve, and make a report.

The program is an example to learn from and to start with. The frost thermostat, the fire damper control and
the smoke extraction of a real building are made and approved as the rules there say, and work without the
PLC's program.

## Made through the MCP server

The project was made as an AI assistant makes one: every program, diagram, picture, alarm and test was
written through `procerion-cli mcp`, then checked, built, tested and simulated the same way (see
`docs/MCP.md`). The sources are in `src/`:

- `*.st`, `sequence.json` and `demo.json` (SFC), `regulation.json` and `limits.json` (FBD): the programs
- `setups.mjs`: HMI, alarms, traces, scope views, black box, tests and recordings
- `make.mjs`: makes `DemandVentilation.procerion` and the recordings again:

      node templates/17-demand-ventilation/src/make.mjs
