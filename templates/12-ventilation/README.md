# Air handling unit (FBD)

A complete Procerion Runtime project for an air handling unit with a rotary heat
exchanger, a heating coil and a supply and an extract fan. The program is drawn
in **function block diagram (FBD)**, for those who would rather connect blocks
than write ST. It opens with a ready HMI, alarms and traces, and a model of the
unit, so it runs with **Simulate** without hardware.

## Try it

1. Start → **Air handling unit (FBD)** → Create project.
2. Open the program **Ahu** in the project tree: seven networks, each with a
   comment saying what it does.
3. Press **Simulate** on the toolbar. Studio starts a local runtime, builds and
   uploads the program. The FBD editor shows the values on the wires.
4. Open the visualization **Air handling unit** and turn on **Live data** and
   **Commands write to the PLC** in its preview (or run the HMI gateway and open
   the page in a browser). The damper opens, the fans start 20 s later and the
   supply air settles at 19 °C, with the heat recovery wheel first and the
   heating coil after.
5. On the Settings page, set the outdoor temperature to -25 °C and stop the
   wheel: frost protection opens the heating valve, and when the coil's return
   water falls below 5 °C the unit stops. **Reset fault** on the overview starts
   it again. The supply fan failing gives a fan fault after 15 s.

## The networks

| Network | What it shows |
| --- | --- |
| 1 Simulation | A project block (`FB_AhuSim`) with EN/ENO, its inputs and outputs written as variables on the pins |
| 2 Measurements | INT → REAL, DIV and SEL: the I/O scaled to °C, or the model's values in simulation |
| 3 Start and stop | AND with a negated input, TON with its time from a variable on PT |
| 4 Alarms and faults | LT against constants, a fan feedback check, OR and an SR latch with reset |
| 5 Supply air temperature | The project block `FB_PI` with gain and integral time on its pins |
| 6 Sequence | MUL, SUB, LIMIT and SEL: heat recovery for 0..50 % demand, the heating coil for 50..100 % |
| 7 Outputs | The outputs gated by Simulation, REAL → INT for 0-10 V |

The two project blocks are ST (`FB_PI`, `FB_AhuSim`): a block library is
easier to write in ST, and it is used from FBD like any other block. Open them
in the project tree.

## What is in the project

| Part | Content |
| --- | --- |
| Programs | `Ahu` (FBD, 100 ms task `AhuTask`), `FB_PI` (PI controller with anti-windup), `FB_AhuSim` (model of the unit); `Main` is not called |
| HMI | Pages Overview, Trends, Settings and Alarms (wide canvas, dark theme) |
| Alarms | Fault (stopped), frost protection, fan fault, supply air deviation (5 min), filter (English and Norwegian messages) |
| Traces | Supply air control, Start and faults |

## A real unit

`Ahu` has `Simulation : BOOL := TRUE`. With it on, the model gives the
measurements and the outputs stay off. For real hardware set it to `FALSE` (also
on the Settings page) and check the addresses against your modules:

| Address | Signal |
| --- | --- |
| `%IW0`…`%IW3` | Outdoor, supply, extract and frost (return water) temperature, 0.1 °C per count (Pt1000 module) |
| `%IX8.0`, `%IX8.1` | Supply and extract fan running (feedback) |
| `%IX8.2` | Filter pressure switch |
| `%QW0`, `%QW1` | Heating valve and heat recovery wheel, 0-10 V (0..32767) |
| `%QX4.0` | Outdoor air damper |
| `%QX4.1`, `%QX4.2` | Supply and extract fan |

Tune `FB_PI` (gain 4 %/K, integral time 60 s on its pins) to the real unit. There
is no cooling, no summer mode for the wheel and no fire damper or smoke detector
input: this is an example, not a certified control system, and fire and frost
safety must not depend on the PLC alone.

## Sources

The ST files in `src/` are the sources of the project: the two blocks and the
declarations of the FBD program. `Ventilation.procerion` with the FBD networks
is generated from them by the test `template_ventilation.rs` in Studio; see
`templates/README.md`. The cover picture is the user's artwork.
