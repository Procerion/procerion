# Home brewery

A complete Procerion Runtime project for a small electric home brewery (about 20
litres): the brew day in a mash tun and a boil kettle, and the fermentation in a
fermenter with cooling and heating. It opens with a ready HMI, alarms, recipes
and traces, and a model of the brewery, so it runs with **Simulate** without
hardware.

## Try it

1. Start → **Home brewery** → Create project.
2. Press **Simulate** on the toolbar. Studio starts a local runtime, builds and
   uploads the program.
3. Open the visualization **Brewery** and turn on **Live data** and **Commands
   write to the PLC** in its preview (or run the HMI gateway and open the page in
   a browser).
4. Press **Start** on the Brew day page. The step list, temperatures, timers,
   pump and chiller follow the brew; the brewery runs 30 times faster.
   Confirm the operator steps (mash in, lauter, hop additions, transfer) with
   **Confirm**.
5. When the wort is transferred the fermentation starts on the Fermentation page:
   one day takes one minute.

## What is in the project

| Part | Content |
| --- | --- |
| Programs | `Main` (100 ms task `BrewTask`), `FB_Brewday` (step sequence), `FB_Fermentation` (fermentation profile), `FB_TempControl` (PI with time-proportional heater output), `FB_BrewPlantSim` (model of the brewery), `FC_Clock`, `FC_Temp` |
| Brew day | Strike water, mash in, up to three rests, mash out, lauter, boil with three hop additions, chill, transfer |
| Fermentation | Pitch, active fermentation, diacetyl rest, cold crash; manual override of the setpoint |
| HMI | Pages Brew day, Fermentation, Recipe and Alarms (wide canvas, dark theme) |
| Alarms | Mash over temperature, kettle heater without wort, sensor fault, fermenter deviation, hop addition, operator wait (English and Norwegian messages) |
| Recipes | Dry Stout, Porter, Pale Ale and Pilsner in the Recipe Manager |
| Traces | Mash temperature, Fermenter |

## A real brewery

`Main` has `Simulation : BOOL := TRUE`. With it on, the model gives the
temperatures and the outputs stay off. For real hardware set it to `FALSE`
(also on the Recipe page) and check the addresses against your modules:

| Address | Signal |
| --- | --- |
| `%IW0`, `%IW1`, `%IW2` | Mash, kettle and fermenter temperature, 0.1 °C per count (PT100 module) |
| `%QX0.0`, `%QX0.1` | Mash and kettle heater |
| `%QX0.2` | Pump |
| `%QX0.3` | Chiller valve |
| `%QX0.4`, `%QX0.5` | Fermenter cooling and heating |

The heaters are switched with a time-proportional output (a 10 s period), so a
solid-state relay is needed. This is an example, not a certified control
system: mains power, heating elements and hot wort need the safety devices the
rules require (residual current device, thermal cut-out, dry-run protection),
independent of the PLC.

## Sources

The ST files in `src/` are the sources of the project. `Brewing.procerion` is
generated from them by the test `template_brewing.rs` in Studio; see
`templates/README.md`. The cover picture is the user's artwork.

Licence: MIT.
