# Hydronic heating with a heat pump

Norsk: [README.nb.md](README.nb.md)

A complete Procerion Runtime project for the boiler room of a block of 16 flats: a ground-source heat pump of
30 kW, an electric boiler with three steps for the coldest days, a buffer tank, a circuit with radiators, a
circuit with floor heating, and hot water. A model stands for the plant, the house and the taps, so everything
runs on the PC without hardware.

## Try it without a PLC

**A recording:** create the project, open the scope and choose **File → Open recording…**. The
recordings are in the folder `templates/18-hydronic-heating/recordings` where Studio is installed. Choose a view
on the tabs above the plots:

| Recording | What happened | View to look at |
| --- | --- | --- |
| `winter-day.pscope` | 24 hours at −3 to −9 °C: 644 kWh from the heat pump and 93 kWh from the boiler | Heat source |
| `heating-curve.pscope` | A day from −16 to 14 °C: the temperature of the water against the weather, with a line of its own for the night | Heating curve |
| `hot-water.pscope` | A day with showers in the evening and the morning, and the legionella programme at night | Hot water |
| `cars-and-cold.pscope` | The cars charge while it is −14 °C outside: the boiler holds back, and the highest hour is 49.6 kW with a limit of 50 | Power |
| `heat-pump-fault.pscope` | The heat pump stands still for two hours, and the boiler takes over | Heat source |
| `valve-steps.pscope` | The setpoint of the radiators down and up 6 °C with two tunings of the mixing valve: up takes 301 s with gain 2 and 27 s with 5 | Radiators |
| `demonstration.pscope` | The whole demonstration, one value a second | Day |

**The program:** press **Simulate** and open the visualization **Heating** with live data. The demonstration
starts by itself at 05:30 on a winter morning. The house and the tanks go 60 times as fast as the clock, so a day
takes about 20 minutes, but the mixing valves, the pumps and the controllers go at their real speed. A round takes
24 minutes: morning showers, a radiator pump that stops, a broken outdoor sensor, a leak, a mixing valve that
sticks, cars that charge, the heat pump that stops, a night with the legionella programme, and a summer day. Turn
it off on the page **Plant**, and set the weather, the faults and the speed yourself.

The views **Radiators** and **Floor heating** need the extension **Control analysis**. It comes with the
installation, and is also under **Extensions**.

## How it is made

| Task | Program | Language | What it does |
| --- | --- | --- | --- |
| Control, 100 ms | `PlantModel` | ST | The model, in place of your input modules |
| | `Demand` | ST | What the house needs: heating curves, the tank, hot water, boiler steps |
| | `Circuits` | FBD | Mixing valve and pump speed of the two circuits |
| | `Pumps` | Ladder | The pumps, and the trips that stop the plant |
| | `HeatSource` | SFC | Starts and stops the heat pump, and turns the three-way valve to the hot water |
| Supervision, 1 s | `Demo` | SFC | The demonstration, one step for each scene |
| | `Main` | ST | Energy, COP, and exercise for the pumps in the summer |
| | `Limits` | FBD | Pressure, hot water, rooms and power against their limits; the alarms too |

How it controls:

- **The heating curve** is worked out from the plant's design point (50 °C to the radiators and 35 °C to the floor
  at −20 °C outside), and corrected a little by the room temperature. At night the rooms are 1 °C colder.
- **The tank** is only 3 °C warmer than the warmest circuit. Every degree less gives the heat pump a better COP.
- **The pumps** run as fast as it takes for the water to cool 8 °C in the radiators and 5 °C in the floor.
- **Degree minutes:** the boiler gets one more step for every 120 °C·min the tank has been too cold. A short dip
  starts nothing.
- **The power limit** is for the mean of the clock hour, as grid tariffs count it. `FB_PowerGuard` forecasts how the
  hour ends, and tells how many boiler steps there is room for.
- **Hot water** goes first. Once a week the whole tank is above 65 °C for half an hour.
- **The compressor** runs at least 10 minutes and rests at least 10 minutes.
- **Faults:** without the outdoor sensor, the mean of the last day is used. Too little water, an alarm from the heat
  pump and too hot a floor stay until they are reset on the page **Settings**.

The blocks can be used in other projects: `FC_HeatingCurve`, `FB_DegreeMinutes`, `FB_PowerGuard`, `FB_Compressor`,
`FB_OutdoorSensor` and `FB_PI`. `FB_TankModel`, `FB_HeatPumpModel`, `FB_CircuitModel` and `FB_RoomModel` are only for
the simulation.

The global variables `Water`, `Radiators`, `FloorHeat`, `Cmd`, `Order` and `Figures` are structures. HMI, scope and
Watch reach the members directly, for example `RADIATORS.T_FLOW`, and Ladder has them as contacts and coils
(`Water.HpAlarm`, `Cmd.FloorPump`).

The project also has nine alarms (English and Norwegian), six tests (**Debug → Test manager…**) and a black
box that keeps the ten minutes around a stop on the PLC.

## With a real plant

1. Take `PlantModel` out of the task, and write a program in its place that fills `Water`, the temperatures and
   meters of the circuits, and `Hour` from the PLC's clock. Leave `PlantSeconds` at 0.1. Give `Cmd`, the valves and
   the pump speeds to your outputs.
2. Remove `Demo`.
3. Set the heating curves as the plant was designed, and the power limit after your grid tariff, on the page
   **Settings**. Tune the mixing valves with the view Radiators beside you.

The program is an example to learn from and start with. The safety valve, the expansion vessel, the overheating
thermostat and the mixing valve for the hot water are made and approved after the rules that apply there, and work
without the program in the PLC. For the temperatures against legionella, follow the rules for the building.

## Made through the MCP server

The project is made the way an AI assistant makes one: every program, diagram, picture, alarm and test was written
through `procerion-cli mcp`, and then checked, built, tested and simulated the same way (see `docs/MCP.md`).
The sources are in `src/`:

- `*.st`, `heatsource.json` and `demo.json` (SFC), `circuits.json` and `limits.json` (FBD), `pumps.json` (Ladder):
  the programs
- `setups.mjs`: HMI, alarms, traces, scope views, black box, tests and recordings
- `make.mjs`: makes `HydronicHeating.procerion` and the recordings again:

      node templates/18-hydronic-heating/src/make.mjs
