# Traffic lights at a junction

Norsk: [README.nb.md](README.nb.md)

A complete Procerion Runtime project for the signals of a junction: a main road, lanes for left turns, a side road and
two crossings for people. The greens follow the traffic, a bus and an ambulance go first, and a monitor makes the
signals flash after a fault. A model moves every car, so everything runs on the computer without hardware, in real time.

It is an example to learn from. It is not made for a real road: see the end of this page.

## Try it without a PLC

**A recording:** make the project, open the scope and choose **File → Open recording…**. The recordings are in the
folder `templates/20-traffic-lights/recordings` where Studio is installed. Choose a view on the tabs over the plots:

| Recording | What happened | View to look at |
| --- | --- | --- |
| `signals.pscope` | Five minutes of usual traffic: every signal, and the cars that stand still | Signals |
| `greens.pscope` | The same minutes: greens for the main road from 13 to 40 seconds, as the loops see cars | Greens |
| `people.pscope` | People press the button and wait. One who presses while the green flashes is too late, and is remembered for the next | People |
| `bus-and-ambulance.pscope` | A bus keeps the green of the main road for 10 seconds more, and drives straight through. An ambulance gets green on the side road, and loses 5 seconds | Priority |
| `relay-sticks.pscope` | A relay sticks, and people across the main road have green all the time. When the main road gets green too, the signals flash after 0.5 seconds | Conflict |
| `rush-by-traffic.pscope` | An hour of rush where the greens follow the traffic | Waiting |
| `rush-fixed-times.pscope` | The same hour with fixed times | Waiting |
| `day.pscope` | A whole day, with flashing signals from 23:00 to 05:30 | Waiting over traffic |
| `demonstration.pscope` | The whole demonstration | Signals |

Open the view **Compare waiting** and add the two rush hours with **Add records…** to see them on one axis. The same
cars and people come in both:

| Mean waiting | By the traffic | Fixed times |
| --- | --- | --- |
| A car | 18.4 s | 21.2 s |
| A car on the side road | 20.3 s | 26.2 s |
| A person | 23.0 s | 35.5 s |

**The program:** press **Simulate** and open the visualization **Junction** with real data. Open **Map** too: it shows
the junction from above, with every car. The demonstration starts by itself, and a round takes 10 minutes: little
traffic, usual traffic, rush hour, a bus, an ambulance, a broken loop, dark red lamps, a relay that sticks, and night.
Turn it off on the page **Traffic** and choose the traffic and the faults yourself.

## How it is built

| Task | Program | Language | What it does |
| --- | --- | --- | --- |
| Control, 100 ms | `PlantModel` | ST | The model, in place of your input modules |
| | `Demand` | FBD | Who waits, and whether each green may end |
| | `Mode` | SFC | Flashing, yellow, red, running, and closing for the night |
| | `Stage` | SFC | Which road has its green: main road, left turns, side road |
| | `Groups` | ST | The five signal groups, and the time between them |
| | `Lamps` | Ladder | Faults, buttons, and each lamp |
| | `Monitor` | ST | Watches the lamps that really shine |
| Supervision, 1 s | `Demo` | SFC | The demonstration, one step for each scene |
| | `Main` | ST | The clock, and how long cars and people wait |
| | `Limits` | FBD | Long queues, long waiting, the loop; also the alarms |

How it works:

- **A stage only asks.** `Stage` says which road should have green. A signal group (`FB_SignalGroup`) begins when
  `FB_Intergreen` says that everyone who crosses it has been red for 2 seconds. A mistake in the sequence gives a green
  that does not come, not two greens at once.
- **A green lasts while cars keep coming** (`FB_GreenTime`). It ends when the loops have seen no car for 2.5 seconds. It
  is never shorter than its least time, and no longer than its longest time after someone else began to wait. When nobody
  waits, the main road stays green.
- **People** get 7 seconds of green, and then green that flashes for as long as it takes to walk across: 7 seconds for
  the side road and 11 for the main road. The cars beside them keep their green until the crossing is red.
- **A bus** on the main road keeps the green, or gets it earlier, for 20 seconds at most. **An ambulance** on the side
  road ends the other greens as soon as their least time has passed, but never the time people need.
- **A broken loop** must not leave anyone waiting for ever: the side road then gets 12 seconds of green in every round.
- **The monitor** reads the current of the lamps, not what the program wants, and has its own list of who crosses whom.
  Two greens that cross for 0.3 seconds, or a red lamp that is dark for a second, make the signals flash until someone
  resets the fault.
- **At night** the greens end in the usual way before the signals flash, and the morning begins with yellow and then red
  for all.

The blocks can be used in other projects: `FB_SignalGroup`, `FB_Intergreen`, `FB_GreenTime` and `FB_ConflictMonitor`.
`FB_LaneModel`, `FB_WalkModel`, `FB_Random` and `FC_DayTraffic` are only for the simulation.

The project also has five alarms (English and Norwegian), six tests (**Debug → Test manager…**) and a black box
that keeps the minute around a fault on the PLC.

## With another junction

1. Take `PlantModel` out of the task, and write a program that fills `Sens` from your inputs. Give `Out` to your outputs.
   The waiting times and **Map** come from the model, and are empty without it.
2. Remove `Demo`.
3. Change `FC_Conflict` for your own signal groups, and the list in `FB_ConflictMonitor` by itself: one must not be
   copied from the other.
4. Work out the times from your junction: yellow from the speed, the time between greens from how far the last car must
   drive, and the flashing green from how far people must walk.

**Signals on a road** must be made and approved after the rules of the road authority. Real signal controllers have a
conflict monitor in hardware apart from the program, watch every lamp, and are tested for it. A program in an ordinary
PLC, this one too, must not be the only thing that keeps two greens apart. For a model railway, a class, a yard with
barriers or a construction site behind a fence it is a good place to begin, after your own judgement of the danger.

## Made through the MCP server

The project is made as an AI assistant makes one: each program, diagram, picture, alarm and test is written through
`procerion-cli mcp`, and then checked, built, tested and simulated the same way (see `docs/MCP.md`). The sources are in
`src/`:

- `*.st`, `mode.json`, `stage.json` and `demo.json` (SFC), `demand.json` and `limits.json` (FBD), `lamps.json`
  (Ladder): the programs
- `setups.mjs`: HMI, alarms, traces, scope views, black box, tests and recordings
- `make.mjs`: makes `TrafficLights.procerion` and the recordings again:

      node templates/20-traffic-lights/src/make.mjs
