# Bottling line

Norsk: [README.nb.md](README.nb.md)

A complete Procerion Runtime project for a line in a juice factory: a filler with four nozzles, a capper, a
checkweigher, a pusher that takes out the bad bottles, and a case packer. It makes about 60 half-litre bottles a
minute. A model moves every bottle along the line, so everything runs on the computer without hardware, in real time.

## Try it without a PLC

**A recording:** make the project, open the scope and choose **File → Open recording…**. The recordings are in the
folder `templates/19-bottling-line/recordings` where Studio is installed. Choose a view on the tabs over the plots:

| Recording | What happened | View to look at |
| --- | --- | --- |
| `fillings.pscope` | Five fillings: gates, eyes, nozzles, and each valve closing in its own time | Filling |
| `caps.pscope` | Good caps, one that went on crooked, and one bottle without a cap | Torque over angle |
| `nozzle-clogs.pscope` | Nozzle 3 loses 14 %: its valve goes from 2.18 to 2.54 s, and one bottle is rejected. When the nozzle is cleaned, it gives too much until the line has learned again: 15 are rejected | Weights |
| `rejected.pscope` | A bad bottle from the scale to the bin | Reject |
| `not-rejected.pscope` | The same with a pusher that is stuck: the line stops | Reject |
| `tank-steps.pscope` | The level setpoint up and down 10 % with two tunings: 21 % overshoot, and none | Buffer tank |
| `order.pscope` | An order of 2400 bottles in 47 minutes with four stops: OEE 82.6 % | Efficiency |
| `demonstration.pscope` | The whole demonstration | Line |

**The program:** press **Simulate** and open the visualization **Bottling** with real data. Open **Board** too: it is
made for a large screen over the line, and shows every bottle on its way. The demonstration starts by itself, and a
round takes 10 minutes: a nozzle clogs, a crooked cap, no cases, no bottles, no caps, an open guard, a pusher that is
stuck, an emergency stop in the middle of a filling, and a change to one-litre bottles and back. Turn it off on the
page **Plant** and make the faults yourself.

The view **Buffer tank** needs the extension **Control loop analysis**. It comes with the installation, and is also
under **Extensions**.

## How it is built

| Task | Program | Language | What it does |
| --- | --- | --- | --- |
| Control, 10 ms | `PlantModel` | ST | The model, in place of your input modules |
| | `Tracking` | ST | Knows each bottle, closes the valves, weighs, and rejects |
| | `Drives` | Ladder | What stops the line, the belts, the horn and the signal tower |
| | `Line` | SFC | Start, stop, held by a fault, change of bottle |
| | `Filler` | SFC | Four bottles in, nozzles down, fill, up, out |
| | `Capper` | SFC | Clamp, screw to a torque, let go |
| | `Packer` | SFC | Lifts six bottles into a case |
| | `Flows` | FBD | The level of the buffer tank, and soft speeds for the belts |
| Supervision, 100 ms | `Demo` | SFC | The demonstration, one step for each scene |
| | `Main` | ST | The kind of bottle, the order, causes of the stops, OEE |
| | `Limits` | FBD | Clogged nozzle, tank, waiting; also the alarms |

How it works:

- **Every bottle is remembered.** Bottles cannot pass each other, so `FB_BottleTrack` is a queue: which nozzle filled
  the bottle, for how long, and whether its cap is good. The checkweigher takes out the first one.
- **The scale teaches the nozzles.** `FB_NozzleFlow` divides what a bottle holds by how long its own valve was open. It
  does not matter that the bottle is weighed half a minute later: a controller that only looked at the last weight would
  begin to swing.
- **The level** presses more or less juice through the nozzles, and the opening time is corrected for it.
- **A good cap** is tight after 0.94 to 1.45 turns. Tight too early is a crooked cap; never tight is no cap. Three wrong
  in a row stop the line.
- **The pusher** follows how far the belt has run, not time, so a stop on the way does not matter. The eye in the bin
  must see the bottle. If not, the line stops: a bad bottle on its way to a customer is worse than a stop.
- **After an emergency stop** the bottles that were not filled to the end are let out and rejected.
- **OEE** is availability × performance × quality. Each stop has a cause, and the page **Efficiency** shows where the
  time went. A stop by the operator is planned, and does not count.
- **Four kinds of bottle:** three are in the program, and the fourth is filled in from the recipes, which are kept on
  the PLC. Recipes are loaded on a PLC or with **Simulate**, not in a recording made with `procerion-cli simulate`.

The blocks can be used in other projects: `FB_BottleTrack`, `FB_NozzleFlow`, `FB_RejectTrack`, `FB_Checkweigher`,
`FB_Oee`, `FB_StopBook`, `FB_PI` and `FB_Ramp`. `FB_CapperModel` and `FB_Random` are only for the simulation.

The project also has nine alarms (English and Norwegian), six tests (**Debug → Test manager…**) and a black box
that keeps the twenty seconds around a fault on the PLC.

## With a real line

1. Take `PlantModel` out of the task, and write a program that fills `Sens` from your inputs. Give `Cmd` to your outputs.
   The picture of the bottles on **Board** comes from the model, and is empty without it.
2. Remove `Demo`.
3. Measure the distance from the end of the scale to the pusher, and give it to `Rejects` in `Tracking` (0.4 m here).
4. Set weights, torque and speed for your bottles in `GVL_Line`. `ChangeTime` is 20 seconds here; a real change of bottle
   takes far longer, and should end when a person says so.

The program is an example to learn from and begin with. Emergency stop, guards and safe stop of the air are made and
approved after the rules for machines, with a safety relay or a safety PLC: the contacts in `Drives` only tell the
program that they have acted. Weights of packed food have rules of their own.

## Made through the MCP server

The project is made as an AI assistant makes one: each program, diagram, picture, alarm and test is written through
`procerion-cli mcp`, and then checked, built, tested and simulated the same way (see `docs/MCP.md`). The sources are in
`src/`:

- `*.st`, `line.json`, `filler.json`, `capper.json`, `packer.json` and `demo.json` (SFC), `flows.json` and
  `limits.json` (FBD), `drives.json` (Ladder): the programs
- `setups.mjs`: HMI, alarms, recipes, traces, scope views, black box, tests and recordings
- `make.mjs`: makes `BottlingLine.procerion` and the recordings again:

      node templates/19-bottling-line/src/make.mjs
