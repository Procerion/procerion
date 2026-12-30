# Model railway

Norsk: [README.nb.md](README.nb.md)

A complete Procerion Runtime project for a digital model railway (DCC): two trains go round a ring with a station of two
tracks and a level crossing. They follow each other from block to block, wait for points and barriers, and go home when
the railway closes. The program talks to a command station with the Z21 LAN protocol (Roco/Fleischmann Z21, and others
that offer it, such as the YaMoRC YD7001).

A simulated command station and railway are built in, so everything runs on the computer. **It has not been tried on a real
railway yet.** If you try it, tell us how it went.

## Try it without a railway

**The program:** make the project, press **Simulate** and open the visualization **Map** with real data. It shows the
railway from above, with both trains. The demonstration starts by itself, and a day takes about 12 minutes: the railway
opens, somebody drives the goods train by hand, a carriage is lost, points and barriers stick, a spanner falls on the
rails, evening comes, and the trains go home. Turn it off on the page **Railway** of the visualization **Railway**, and
choose the faults yourself on the page **Faults**.

**A recording:** open the scope and choose **File → Open recording…**. The recordings are in the folder
`templates/21-model-railway/recordings` where Studio is installed. Choose a view on the tabs over the plots:

| Recording | What happened | View to look at |
| --- | --- | --- |
| `speed.pscope` | What the trains are told, and how the ramp follows. The passenger train stops 12 seconds at the platform | Speed |
| `blocks.pscope` | Where each train is. The two lines never have the same number at the same time | Blocks |
| `lost-carriage.pscope` | A carriage stands in the west curve for 90 seconds: both trains wait, and go on | Blocks |
| `points-stick.pscope` | The east points do not move. After three tries there is an alarm, and the signal stays red | Points |
| `crossing.pscope` | Lamps, bell, barriers, and only then a train | Crossing |
| `handset.pscope` | Somebody drives at 65 %. Where the train must wait, the program stops it | Handset |
| `short-circuit.pscope` | The power goes, and the trains start gently from where they stood after the reset | Power |
| `demonstration.pscope` | The whole day | Blocks |

## How it is built

| Task | Program | Language | What it does |
| --- | --- | --- | --- |
| Control, 20 ms | `Layout` | ST | The simulated railway. Does nothing with a real one |
| | `Connection` | ST | The messages to and from the command station |
| | `Service` | SFC | Power on, find the trains, run, go home; what happens after a fault |
| | `Dispatch` | ST | Feedback, blocks, the two trains and their locomotives |
| | `Ways` | FBD | The two points and the level crossing |
| | `Lamps` | Ladder | Signals, barriers, bell, whistle and lights: the PLC's own outputs |
| Supervision, 0.5 s | `Demo` | SFC | The demonstration, one step for each scene |
| | `Main` | ST | Figures and texts for the pictures |
| | `Limits` | FBD | The seven alarms |

The blocks come from the library **Model railway**. How it works:

- **A block is for one train.** The ring is divided into seven blocks. A train reserves the next one before it drives into
  it (`FB_BLOCKS`), and gives back the one behind when its last carriage has left. Without the next block it slows down,
  and stops at the sensor near the end of its own.
- **Points and barriers hold a block.** The block with the points is held until they lie right, as a contact on them
  tells, and the block with the crossing until the barriers are down.
- **A lost carriage** keeps its block occupied. No train gets in, not even the one that lost it.
- **A handset** can drive a train while the way is free. Where the train must wait, the program takes over.
- **After a short circuit** or a stop, the trains keep their blocks, and go on when somebody has reset the fault.
- **Without contact** with the command station, the trains drive on at the speed they had: that is how the stations work.
  The program cannot stop them then. When the contact is back, it stops every train and asks you to put them home.

The project also has seven alarms (English and Norwegian), three tests (**Debug → Test manager…**) and a black box that
keeps the minute around a stop.

## With a real railway

**No PLC is needed for the first try.** Simulate runs the program on your PC, and the PC can talk to the command station.
Later, a PLC with the Procerion Runtime (v0.98.0 or later) does it alone.

You need:

- A command station with a network port and the Z21 LAN protocol. A *z21 start* must be unlocked for the network first.
- One or two locomotives with decoders. A new one usually has address 3: two must have different numbers.
- For automatic running: feedback modules on the station's R-Bus, S88 or LocoNet, and track divided into blocks.

Begin small:

1. **Only the library.** Make an empty project, add the library Model railway from the library catalogue, and use its `Main.st`:
   one locomotive, one turnout, one piece of track. Put in the address of your station; a Z21 has 192.168.0.111 from the
   factory, and the PC must be in the same network.
2. **This project.** Turn off the demonstration, set `StationAddress` and `Simulated := FALSE` in `GVL_Railway`, and the
   addresses of the trains on the page **Railway**. Keep a hand on the stop button of the station.
3. **Make it fit your track.** Change the routes and the sensors in `Dispatch`, and the points in `Ways`. The feedback is
   numbered like this:

| Module | Inputs |
| --- | --- |
| 1 | 1 to 7: the blocks (track A, track B, east points, east curve, straight with crossing, west curve, west points) |
| 2 | 1 to 5: near the end of track A, track B, east curve, straight and west curve |
| 2 | 6 and 7: west and east points lie towards track A. 8: the barriers are down |

Without contacts on the points, set `UseContact` to FALSE in `Ways`. Without a sensor for the barriers, set `UseSensor` to
FALSE. The track where a train waits must be longer than the train, and the sensor far enough from its end for the train to
stop. The feedback must see the last carriage too: it needs a lamp, or an axle with a resistor.

If another turnout moves than the one you wanted, four numbers away, set `TurnoutShift` of the station to 4.

It is a toy in the best sense, and **not a safety system**. The stop button is the one on the command station or its handset.

## Made through the MCP server

The project is made as an AI assistant makes one: each program, diagram, picture, alarm and test is written through
`procerion-cli mcp`, and then checked, built, tested and simulated the same way (see `docs/MCP.md`). The sources are in
`src/`:

- `*.st`, `service.json` and `demo.json` (SFC), `ways.json` and `limits.json` (FBD), `lamps.json` (Ladder): the programs
- `setups.mjs`: HMI, alarms, traces, scope views, black box, tests and recordings
- `make.mjs`: makes `ModelRailway.procerion` and the recordings again:

      node templates/21-model-railway/src/make.mjs

Z21 is a trademark of Modelleisenbahn GmbH; YaMoRC and LocoNet belong to their owners.
