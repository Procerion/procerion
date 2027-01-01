# Command line (`procerion-cli`)

`procerion-cli` does Studio's work on a project without the window: for scripts, CI and agents. It lies
beside Studio and starts it with `--cli`, so it is the same code, and what it says about a project is
what Studio says. From Studio 0.999.376.

    procerion-cli new Plant/Plant.procerion --name Plant
    procerion-cli add Plant/Plant.procerion --kind function_block --name FB_Ramp --from FB_Ramp.st
    procerion-cli write Plant/Plant.procerion Main --from Main.st
    procerion-cli check Plant/Plant.procerion
    procerion-cli test Plant/Plant.procerion
    procerion-cli build Plant/Plant.procerion --target linux-arm --out Plant.prcpkg

`procerion-cli help` lists the commands and their options.

## The answer

Every command writes one JSON object to standard output, with `ok` and `command`, and the texts in
English unless `--language nb|de|fr` is given. `read` and `export` with `--out -` write the text itself.

| Exit code | Meaning |
|---|---|
| 0 | `ok` is true |
| 1 | The work did not succeed: `error`, or `problems` from `check` and `build`, or failed tests |
| 2 | The command is not understood |

A problem has `kind`, `severity`, `message`, and where it can be placed `item`, `line`, `column` and the
`code` of the line. The line counts in the item's own text, as `read` gives it.

`check` runs the same analysis as Check ST for all programs of the PLC, and the checks the build makes
before the compiler starts. `complete` is false when the language service could not answer; then `ok` is
false too.

## Items

`list` gives the programs, blocks, types, I/O and device settings with an `id`, for example `main:1` or
`object:1:FB_Motor.Run`. A command takes the id or the name (`Main`, `FB_Motor`, `FB_Motor.Run`). In a
project with several PLCs, `--device` chooses one.

Each item has a `hash` of its text. `write … --hash` writes only if the item still is what was read.
`write` takes text for ST objects and Main; `read` gives a diagram as the ST it builds to.

## Diagrams

`diagram` gives an FBD, Ladder or SFC diagram as JSON with its declarations, and `write-diagram` writes it
(from 0.999.377). Pins, steps and blocks go by name, and a diagram without positions is laid out.
`formats fbd`, `formats ladder` and `formats sfc` say how it is written, with an example. A new one is made
with `add … --as ladder --from rungs.json --declarations variables.st`.

    procerion-cli diagram Plant.procerion Pumps --path /networks/0
    procerion-cli write-diagram Plant.procerion Pumps --path /networks/- --edit insert --from network.json

`--path` is a JSON pointer to a part, and `--edit` is `set` (standard), `insert` or `remove`.

## Alarms, HMI, scope views and the other setups

`setup` and `write-setup` do the same for the parts of a project that are not programs: `alarms`,
`recipes`, `data_sources`, `symbols`, `traces`, `scope_views`, `visualizations`, `plc_hmi`, `plc_opcua`,
`plc_services`, `black_box` and `project`. `formats` lists the topics. The answer has `not_kept` (what
Studio did not take) and `problems`. `build` says which variables HMI, traces and recipes name that the
program does not have, and `build --variables TEXT` gives the exact paths. `scope-views` lists the
analyses installed for the scope and their ready views.

## Simulation

`simulate` runs the whole program on this computer with a clock of its own, much faster than real time (from
0.999.378): values are written at given times, and others are recorded. `formats simulation` describes it.

    procerion-cli simulate Plant.procerion --from start.json --out start.pscope
    procerion-cli recording start.pscope --channels Level,Pump --start 60 --end 120 --points 30
    procerion-cli analyse Plant.procerion start.pscope --tool org.procerion.control/loop

    { "duration_s": 600, "record": ["Level", "Pump"], "watch": ["State"],
      "steps": [{ "at_s": 5, "set": { "Start": true } }] }

`"record_from_s": 595` keeps only what comes from 595 s on (from 0.999.379), so the seconds of interest can have fine
samples; the times are still from the start.

The answer has the first, last, smallest and largest value, the mean and the RMS of each variable, a table, when
states and texts changed, and the alarms that came. `ok` is false when the program had an error or the time ran
out. The recording opens in the scope in Studio, and `analyse` gives it to the scope's analyses: those of a view
in the project (`--view`), or one (`--tool`) with its `--inputs`.

The I/O is simulated and stays at FALSE and 0 until it is forced, so the program needs a block that simulates the
process. Data sources, services and buses do not run, and tasks take turns on one thread.

## For an agent

`procerion-cli mcp <project>` serves all this to an AI assistant; see [MCP.md](MCP.md).

## Tasks and tests

`tasks` and `tests` give their lists as JSON; with `--from` they take a list in the same form and set it.

    [
      { "name": "Slow", "interval_ms": 100, "calls": [{ "program": "Main", "instance": "Main_1" }] },
      { "name": "Quick", "interval_ms": 10, "priority": 1, "calls": [{ "program": "Fast", "instance": "Fast_1" }] }
    ]

A test gives values to the inputs of a function block or function at a time, and says what the outputs
should be then. `test` runs the tests on this computer's Procerion Runtime, not on a PLC.

    [
      { "name": "up", "pou": "FB_Ramp", "cycle_ms": 10, "columns": ["Target", "Value"], "rows": [
        { "at_ms": 0, "values": { "Target": "2.0", "Value": "1.0" } },
        { "at_ms": 30, "values": { "Value": "2.0 ± 0.01" } }
      ] }
    ]

## Limits

- A change is saved to the project file at once, with the last version kept as `.bak`. If the
  project is open in Studio, Studio asks whether to load the file or keep its own version.
- I/O modules, couplers and KNX are read, and changed in Studio.
- Nothing is sent to a PLC, and no passwords are read.
- `check` needs Node.js and STruC++; `build` and `test` also need the C++ toolchain. The compiler plugin
  fetches STruC++ and Zig the first time, as in Studio, and on Windows also Node.js when the PC has none.
- `PROCERION_STUDIO` names the Studio program when it does not lie beside `procerion-cli`.
