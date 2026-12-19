# KNX in Procerion

Procerion speaks KNX over **KNXnet/IP** (an open standard): tunnelling to a KNX IP interface or a KNX IP
router, or routing (multicast `224.0.23.12`, port 3671) between KNX IP routers. All of it is our own code,
written from the public protocol descriptions.

The WAGO modules 753-646/753-1646 use WAGO's "Mailbox 2.0", and its KNX part is not publicly described.
Using the modules directly is a separate project for later. According to the manual, the 753-1646 can only
be used on WAGO controllers (750-8xxx), not on fieldbus couplers such as the 750-362; Studio's device view
shows it there only as a byte area.

## Parts

- `crates/knx` (`procerion-knx`): addresses, cEMI telegrams, datapoint types (DPT), KNXnet/IP frames, the
  tunnel connection as a state machine without I/O, UDP clients and the lab tool `procerion-knx`.
- `crates/knx-gateway` (`procerion-knx-gateway`): the gateway between KNX and the signal bus, a process of
  its own on the PLC.

## The gateway

The gateway owns one input group on the [signal bus](SIGNALBUSS.md) (owner `edge.knx`) and reads one output
group another process owns, normally the runtime. The owner name uses `edge.<instance>` because the owner
list of bus format v1 is locked; the gateway is still a process of its own, not part of the edge gateway.

- **KNX → bus:** GroupValueWrite and GroupValueResponse on a configured group address become the signal's
  value in the input group, published at once. The group is refreshed every `period_ms` and gets the
  quality `Bad` when the KNX connection is down (the values are kept).
- **Bus → KNX:** the output group is read every 20 ms. When a signal changes, it is written to its group
  address. At start-up and after a reconnection all outputs are written. Nothing is written while the group
  is not `Good` (never written, bad or stale).
- `read_at_start` sends GroupValueRead when connecting. `answer_reads` answers GroupValueRead on an output
  address with the last value written. `repeat_s` writes the value again at a fixed interval.
- The datapoint type (`dpt`) decides the bytes on KNX; the signal's IEC type decides the value on the bus.
  1.x to `BOOL` (or a number), 5.001 as 0–100 (%), 9.x and 14.x to `REAL`, 7/8/12/13 to integers, 16.x to
  `STRING`, 10/11/232 as raw bytes to `UDINT`/`DWORD`.

```json
{
  "bus": { "dir": "/dev/shm/procerion-bus/main", "layout": "bus.json" },
  "knx": { "tunnel": "192.168.10.50" },
  "input_group": "KnxIn",
  "inputs": [
    { "signal": "RoomTemp", "address": "1/1/1", "dpt": "9.001", "read_at_start": true },
    { "signal": "Window", "address": "1/1/2", "dpt": "1.019" }
  ],
  "output_group": "KnxOut",
  "outputs": [
    { "signal": "Light", "address": "2/0/1", "dpt": "1.001", "answer_reads": true },
    { "signal": "Setpoint", "address": "2/0/2", "dpt": "9.001", "repeat_s": 600 }
  ]
}
```

`"knx": {"routing": "0.0.0.0"}` uses routing instead (the interface's IPv4 address, or `0.0.0.0`). Paths are
relative to the configuration file. `procerion-knx-gateway --config FILE [--create]`; `--create` creates the
bus regions from the layout (for a lab without the runtime).

When an interface answers "no free tunnel", the message explains the likely causes: another program holds the
tunnel, or a tunnel from an earlier gateway that the interface frees within two minutes.

## Setup in Studio

A device with the Procerion Runtime has a **KNX** row in the project tree. The tab has:

- **Connection:** tunnel (the IP address of the KNX IP interface, optionally with a port) or routing (network
  interface), name and update time of the input and output groups.
- **Point list:** signal name, group address, datapoint type (free text or a list of common types), IEC type
  (follows the datapoint type), direction (In = KNX → PLC, Out = PLC → KNX), options (read at start; answer
  reads and repeat for outputs) and a description.
- **Import from ETS…:** the group address export from ETS as CSV (comma, semicolon or tab) or XML. Names
  become signal names (non-ASCII letters written out), `DPST-9-1` becomes `9.001`. Main and middle groups,
  addresses already present and duplicates are skipped; addresses without a datapoint type are reported.
  Everything comes in as inputs; the direction is set afterwards.
- A list of problems that must be empty before the setup can be generated, and a preview of the generated
  files.
- **Insert into Main** puts the missing `Knx_*` variables into Main's VAR block (or a new one after the
  PROGRAM line), through the ST editor so Undo works.
- **Export setup…** writes to a folder:
  - `bus.json`: the KNX groups on the signal bus (in: owner `edge.knx`; out: `runtime`; `stale_ms` =
    3 × period, at least 3 runtime cycles).
  - `knx-gateway.json`: the setup of `procerion-knx-gateway`.
  - `runtime-bus.json`: the `bus` part of the runtime's configuration, with bindings to
    `MainInstance.Knx_<signal>` and quality and age for the input group.
  - `knx-main-var.st`: the declarations for Main's VAR block.

The setup is saved per device in the project file.

The bindings go to variables in Main, not to a GVL per group as [PLS-PROSESSER.md](PLS-PROSESSER.md)
describes, because STruC++ 0.7.0, which this was built with, left `VAR_GLOBAL` out of its variable table
(`debug-map.json`), so the runtime could not bind signals to global variables. The bindings to the program
instance are tested and have been kept.

## Deploy from Studio

1. **Build:** Studio stops the build with a clear message if the KNX setup has problems or Main lacks
   variables. Otherwise `bus.json`, `bus-bindings.json` and `knx-gateway.json` go with the build (plugin
   API v1.8), and the adapter puts them in the program package.
2. **Upload:** the runtime creates the bus regions, switches program and bus together and starts
   `procerion-knx-gateway` as a child process that dies with the runtime (see
   [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md)).

On the PLC, `procerion-knx-gateway` must lie beside `procerion-runtime`; the runtime package and an update
from Studio bring it along. An older adapter or runtime rejects the build or the package with a message to
update.

`scripts/procerion-pfc200-deploy.ps1 -Address <IP> [-Kbus]` cross-compiles the runtime and the gateway,
stops the running runtime, installs both and starts the runtime in the background.

## Gateway status in Studio

The KNX tab shows "KNX gateway on the PLC": running (with the number of restarts), restarting (with why it
stopped), stopped, not running (no KNX program uploaded) or unknown (not connected). The tab asks the runtime
for its status every 5 seconds while it is open, and a service that is not running is asked again in the
background with a growing interval, so "restarting" does not linger. The status bar warns when the gateway is
restarted. The runtime reports the state in its status (`services`, plugin API v1.9).

## Tested

- Unit tests for addresses, cEMI, DPT (2-byte floats against the specification's examples), KNXnet/IP frames
  and the tunnel (acknowledgement, repeat, heartbeat, reconnection, order).
- `crates/knx/tests/loopback.rs`: the UDP client against a simulated KNX IP interface.
- `crates/knx-gateway/tests/gateway.rs`: the gateway process against a simulated interface and a bus in a
  temporary folder (read at start, KNX writes onto the bus, changes out on KNX, answers to reads).
- Studio: the `knx_setup` tests (generation, problems, ETS import CSV/XML, export, drawing of the tab) and a
  contract test where `procerion-bus` and the gateway read what Studio generates. The end-to-end test of the
  Studio workflow has a KNX part (`plugins/procerion/tests/deploy.rs` and `workflow_tests.rs`).
- PFC200 (20 November 2026): the ARM binaries start, the gateway creates the bus regions and tries to connect.
  Not yet tested against real KNX equipment.

Windows: a blocking UDP read that times out leaves the socket in an undefined state, and a datagram arriving
at that moment can be lost. The client therefore uses non-blocking reads on Windows; on Linux it uses read
timeouts.

## Remaining

- A test against a real KNX IP interface or router (see the test plan for the PFC200).
- A GVL per group instead of variables in Main.
- Direct use of the 753-646/1646 modules.
