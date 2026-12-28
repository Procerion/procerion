# Processes on the PLC · target architecture and signal bus

Status: partly built. First draft 16 November 2026, revised 17 November 2026 after decisions by the project
owner, brought up to date 9 December 2026. The document describes how the PLC is split into separate
processes, and how they exchange data without anything being able to delay the real-time runtime. The
[status table](#status-today) says what exists; the [open questions](#open-questions) must be settled
before the parts they touch are built.

Related documents: [ARKITEKTUR.md](ARKITEKTUR.md) (the IDE side), [PLUGIN-API.md](PLUGIN-API.md) (the
contract between Studio and a runtime), [HMI-KOMMUNIKASJON.md](HMI-KOMMUNIKASJON.md) (the gateway and the
protocol to the HMIs), [PLATTFORMER.md](PLATTFORMER.md) (target platforms),
[PROCERION-RUNTIME.md](PROCERION-RUNTIME.md) (the runtime as built), [SIGNALBUSS.md](SIGNALBUSS.md) (the
bus format, *(nb)*).

## Our own runtime, OpenPLC as an alternative

Procerion has its **own runtime written in Rust**, for WAGO, Phoenix Contact and similar Linux-based PLCs.
The first target is the **WAGO PFC200**. The reason is to be free of OpenPLC's limits, and to be able to
build a freer ecosystem of processes, libraries and plugins around our own runtime.

**OpenPLC is an alternative runtime** and is never changed. It is supported through `plugins/openplc`:
build, deploy, Watch, subscriptions and the HMI gateway. The signal bus and the other processes in this
document are made for our own runtime. If OpenPLC is to reach the bus later, it must be through an
external bridge with no changes to OpenPLC. That is postponed.

## Why separate processes

A PLC runtime must hold its cycle time whatever happens around it. Work that waits for the network, the
disk, users or interpreted languages does not belong in the scan thread. Nor does it belong in an
external service on another machine. The price profile Studio once had (removed in 0.979.0) showed that a
Node service with a Modbus bridge outside the PLC is fragile, hard to run and has to be configured in
several places.

The answer is a PLC with several processes, each with one responsibility:

1. **PLC runtime:** real time, owns the process image and the scan.
2. **Script engine:** Python, for example electricity prices, weather and temperatures.
3. **CNC/motion engine:** path planning and control of spindles, servos and robots.
4. **Visu gateway:** operator panels for CNC, HMI for HVAC, lighting control and other plants.
5. **Edge gateway** (optional): TCP/UDP services and VPN to other networks and protocols.

Experience since the first draft has moved some of this into the runtime itself, in threads that never
touch the scan: fetching web services and MQTT (the data sources), the Modbus TCP server, the Modbus RTU
master, BACnet/IP, EtherNet/IP and the status page. Bus drivers that need raw Ethernet (EtherCAT,
PROFINET) and the KNX gateway are separate processes.

## Principles

- **The runtime never waits.** It reads and writes only memory it has reserved itself, never over the
  network, the disk or a lock another process can hold.
- **One owner per signal group.** Signals are gathered in groups. Each group has exactly one process that
  writes it. Everybody else can only read it. Conflicts are found when the project is built, not in
  operation.
- **Everything has a quality and an age.** A group from another process always has a quality and a time
  stamp. The ST program decides what happens when the data is too old, for example to use the last valid
  value or to go to a safe state.
- **A process can crash without taking the others along.** If the script engine falls out, its groups
  become `stale` within a fixed time. The runtime keeps running.
- **Bounded at every step.** Queues, messages, memory and CPU time have fixed limits. A slow consumer is
  disconnected or loses data. It is not allowed to build up a queue towards the runtime.
- **The architecture does not depend on the number of cores.** The process boundaries are the same on one
  core and on several. The distribution over cores and priorities is in the device profile, not in the code.
- **No hard-coded vendors.** The runtime, the motion engine and the I/O systems are connected through
  plugins with advertised capabilities.
- **One project, one place.** The Studio project describes all the processes, signals and configuration.
  It travels in the project package (`.procerionpkg`). Secrets such as VPN keys and API keys do not.

## Overview

```mermaid
flowchart LR
    subgraph PLC[PLC]
        SUP[Supervisor]
        RT[Procerion Runtime<br/>Rust, real time]
        MO[CNC/motion engine<br/>real time]
        SC[Script engine<br/>Python]
        GW[Visu gateway]
        EG[Edge gateway<br/>TCP/UDP, VPN]
        BUS[(Signal bus<br/>shared memory)]
        RT <--> BUS
        MO <--> BUS
        SC <--> BUS
        EG <--> BUS
        BUS --> GW
        SUP -. starts and watches .-> RT & MO & SC & GW & EG
    end
    IO[Local I/O<br/>WAGO K-bus] <--> RT
    Studio[Procerion Studio] -- plugin API: deploy, status --> SUP
    Panel[Operator panels] -- WebSocket --> GW
    Remote[Other networks and protocols] <-- VPN / TCP / UDP --> EG
    Net[Internet APIs] <--> SC
```

## Status today

| Part | State |
|---|---|
| Procerion Runtime | Built (`crates/procerion-runtime`, v0.68.0). Runs on PC and on the PFC200 (750-8212) with K-bus I/O, Modbus TCP couplers, fieldbus devices, tasks in their own threads, RETAIN, watchdog, RUN/STOP switch. See [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md). |
| Signal bus, cyclic data | Built (`crates/bus`, format v1 locked with contract tests). The runtime places the bus areas of a program package (`bus.json`, `bus-bindings.json`); the KNX gateway uses it. Run on Windows and on the PFC200. |
| Signal bus, messages | Format only, no transport yet. |
| Supervisor | Not a process of its own. The runtime starts its services (KNX gateway, HMI gateway) as child processes that die with it, and reports them in its status. |
| Visu gateway | Built (`procerion-hmi-gateway`). Runs on the PC or on the PLC, started by the runtime from the program package (`hmi.json`). Reads through the runtime's control port; writes only the commands and inputs the design declares, when writing is turned on. |
| KNX gateway | Built (`procerion-knx-gateway`), owns `edge.knx` on the bus. See [KNX.md](KNX.md). |
| Bus drivers | EtherCAT and PROFINET as separate processes under the driver contract, with a shared process image (`crates/driver`). See [FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md). |
| Script engine | Not built. Web services and MQTT are covered by the runtime's data sources, the price series by the `energy-prices` library. |
| Edge gateway | Not built. |
| CNC/motion engine | Built (`procerion-cnc-engine`, `cnc/engine`, package `org.procerion.cnc`): started by the runtime as a service of the extension, with acceleration and look-ahead, Enable, Feed hold and the override from the program, state, line and position back. The axes are simulated until the drives come (EtherCAT CSP). Jobs on a loopback job port. Not on the bus. |
| Signals page in Studio | Not built. The KNX setup generates its bus layout and bindings itself. |

## The processes

### 1. Procerion Runtime

- Runs the IEC 61131-3 program. The only process that can drive local I/O directly.
- Copies the signal bus into the process image at the start of each scan and publishes its own groups at
  the end. One scan sees a consistent picture, even if another process writes in the middle.
- Implements the plugin API (`runtime.read`, `runtime.subscribe`, `runtime.write`, deploy and the rest)
  over its control port, served between two scans. Studio and the gateway treat it the same way as
  OpenPLC.
- Local I/O is connected through an I/O adapter per platform: K-bus on WAGO, Axioline on PLCnext. See
  [Access to I/O on the target platforms](#access-to-io-on-the-target-platforms).
- Services that wait on the network run in their own threads in the runtime: data sources (HTTP, MQTT),
  the Modbus TCP server, the Modbus RTU master, BACnet/IP and EtherNet/IP. They exchange data with the
  scan through queues that are served between two scans, as the control port is.

### 2. Script engine (Python), planned

- Runs user-written Python scripts: fetching electricity prices and weather forecasts, computing forecasts,
  talking to cloud services.
- **One Python process for all scripts** in a project. Each script gets its own thread or task with a
  maximum run time. One interpreter saves memory; the PFC200 has 512 MB of RAM for everything.
- Each script declares in the project which groups it reads and writes, how often it runs (interval or
  event) and its maximum run time. The script reaches only those groups, through a small Procerion library
  (`procerion.bus`).
- Longer data such as a price series for the next day is published as a **table** with a fixed number of
  rows, each with valid from/to and a value.
- Runs without real-time priority (`SCHED_OTHER`, low priority) and with limits on memory and CPU (cgroup).
  If a script hangs it is stopped, and the groups it owns become `stale`. The other scripts go on. If the
  whole interpreter crashes, the supervisor starts it again.
- The Python environment and the scripts' dependencies are delivered as a locked package. Whether that is a
  Docker container (the PFC200 has "Docker-Ready" firmware) or an installation of its own is decided after
  measuring memory and start-up time on the lab unit.
- Secrets such as API keys come from the PLC's key store or environment variables. They are never in the
  project file, the script source, Git or the log.

What the first draft gave to the script engine as its first example (web data and electricity prices) is
now covered without Python: the runtime's **data sources** fetch JSON over HTTP(S) and subscribe to and
publish MQTT topics, with secrets stored on the PLC, and the `energy-prices` library turns a price series
into a charging plan in ST. The script engine remains for logic that does not fit there.

### 3. CNC/motion engine

- Interprets G-code, plans paths (acceleration, look-ahead) and sends set points to the drives.
- A process of its own with real-time priority, not inside the runtime. It can then have its own cycle,
  and a crash in the path planning does not stop the rest of the machine control.
- The runtime keeps the safety logic: release, emergency stop chain, doors and limit switches. It gives the
  motion engine permission through signals (`Enable`, `FeedHold`, `Override`) and reads status back
  (`InPosition`, `Fault`, active line). Real safety functions still need approved safety equipment. This is
  not a safety PLC.
- Jobs (a G-code program with a revision) are loaded as messages, not as signals: the panel stages them on
  the engine's job port (loopback only; an SSH tunnel from another computer).
- **Built (step 2 of the CNC plan):** `procerion-cnc-engine` in `cnc/engine`. The runtime starts it from the
  program package (`services.json`, the extension `org.procerion.cnc`, set up from the PLC's extension row in
  Studio). The plan gives each move a trapezoidal speed profile and passes corners after the junction
  deviation; the override changes the speed along the path, never the path, and half of the acceleration is
  kept for it, so a hold stops within the axes' acceleration. Feed hold goes on by itself when it is
  released; Enable removed (or the contact with the PLC lost) stops along the path and needs a resume. The
  motion thread reads the permits from the link's last values and never waits for the network; a separate
  thread writes the status. The panel's own simulation runs the same engine without a PLC.
- **Jog and the pendant (step 3):** the engine jogs one axis by a distance (`cnc.jog`) when no job runs,
  with Enable and contact; the axis follows its target with its acceleration and jog speed, never more than
  half a second of travel ahead and never outside its travel (soft limits in the engine's setup). The panel's
  own feed override (`cnc.override`) is multiplied with the program's. `procerion-cnc-panel` reads an XHC
  HB04 pendant on USB (Windows HID, Linux hidraw): the wheel jogs in MPG mode or changes the feed override,
  the keys start, pause and reset the job, and the pendant's display shows the position, the feed and the
  override. Jog and the pendant go straight to the engine, not through the HMI gateway. The pendant is never
  a safety device.
- On the PFC200 G2 it shares a core with the runtime (see [Cores and priorities](#cores-and-priorities)).
  There the motion engine suits drives that close the position loop themselves, with set points every few
  milliseconds. High-frequency step/dir pulses straight from the CPU are not realistic there.

### 4. Visu gateway

- A process of its own; it owns the alarm state and the alarm journal. See
  [HMI-KOMMUNIKASJON.md](HMI-KOMMUNIKASJON.md).
- Today it reads through the runtime plugin both against the Procerion Runtime and against OpenPLC, and it
  can run on the PLC itself, started by the runtime with a service login that may only read, write and
  subscribe. Reading straight from the signal bus, so it also sees the groups of the other processes, is a
  later step.
- Acknowledgements go to the owner (for example `Alarm_<Name>_Ack` in the program from the alarm
  configuration), never as a direct write on the bus.

### 5. Edge gateway, planned

The edge gateway does not implement fieldbus protocols. It gives the PLC program and the scripts **simple
TCP/UDP services**, and it can act as a **VPN gateway**, so that other protocols can be reached without
the gateway having to understand them.

- **TCP/UDP services.** ST blocks (for example `FB_TCP_CLIENT`, `FB_UDP_SEND`) and scripts ask the edge
  gateway to open, send on and close connections. The requests go as messages, and received data comes
  back as messages or groups. All network waiting happens in the edge gateway, never in the scan. Limits:
  maximum number of connections, maximum message size and timeout per connection, set in the project.
- **VPN gateway.** The PLC connects to a remote network through a tunnel. Equipment on the other side (a
  BACnet router, a KNX/IP gateway, another PLC) is then reached with its own protocol, for example from a
  Procerion plugin or a script, without the edge gateway implementing the protocol. The tunnel can also give
  service technicians remote access to the PLC.
- **Firewall by default.** No traffic between the tunnel and the PLC's other networks without explicit rules
  in the project (address, port, direction). The configuration is shown in Studio before deploy.
- VPN keys and certificates are in the PLC's key store. The project refers to them by name only, so they
  do not travel in the project package.
- Whether we use the VPN function in the WAGO firmware or our own (for example WireGuard) is decided after
  what the lab unit has. See [Open questions](#open-questions).

## The signal bus

The bus has three parts with different demands:

| Part | Used for | Transport | Who blocks |
|---|---|---|---|
| **Cyclic data** | Values that change all the time: measurements, set points, status | Shared memory on the PLC | Nobody |
| **Messages** | Events that must not be lost: acknowledgements, CNC jobs, TCP/UDP requests | Bounded queues, local socket | Only the sender, and it gets an error when the queue is full |
| **Control** | Start, stop, deploy, status, health | Plugin API (JSON-RPC) via the supervisor | Not real time |

### Signal groups

A **group** is a set of signals with the same owner that are updated together. For example `Prices` is
everything the price script publishes, and `Axis1` is the status of one axis. The group is the unit of
ownership, consistency, quality and age:

- The owner always writes the whole group at once. A reader never sees half old and half new.
- The group has one quality and one time stamp. That is enough in practice, because the signals of a group
  come from the same source at the same time. If two signals need different qualities, they belong in
  different groups.
- Each group has an expected update time and a limit for when it becomes `stale`.

### Cyclic data

- Each group has **its own memory area** with one sequence number. There is no common lock.
- The area has three slots, each with its own sequence number (seqlock). The writer fills a free slot and
  then points the readers to it. A reader that sees the sequence number change underway tries again or uses
  the previous copy. The reader never waits for the writer. The locked byte format is in
  [SIGNALBUSS.md](SIGNALBUSS.md): one file per group, a 128-byte header and three slots, only 32-bit
  atomics (safe on ARMv7), a writer lock on `<Group>.lock`.
- The types are the same IEC types the plugin API uses (`BOOL`, `INT`, `DINT`, `REAL`, `LREAL`, `STRING`
  with a fixed maximum length and so on), plus **tables** with a fixed number of rows.
- Studio builds the layout (which group and which signal lie where) together with the program and gives it
  an identity (hash), like the symbol table. A process whose layout differs from the bus's refuses to
  connect and reports it.

### Quality and age

| Quality | Meaning |
|---|---|
| `good` | The owner is alive and has updated the group within the limit. |
| `stale` | The owner has not updated the group within the limit, or has stopped. The values are the last valid ones. |
| `bad` | The owner itself reports that the values are wrong, for example because an API answered with an error or a sensor is broken. |
| `init` | The group has never been written since the area was created. The values are zeros (0, FALSE, empty string). |

The age is the time since the last update, in milliseconds, measured with the PLC's monotonic clock. The
validity of the content is something else. A price table can be `good` (the script is alive) and still have
prices only until midnight. That is expressed with valid from/to in the rows, not with the quality.

**The `stale` limit** (decided 17 November 2026) is set per group, with a default from the expected update
time:

> limit = 3 × expected update time, but never shorter than 3 runtime cycles

Three periods tolerate one or two late updates without the data being marked old. Studio fills in the
default and lets the user change it. Starting points per kind of source:

| Source | Typical update | Default limit | What the ST program should do when `stale` |
|---|---|---|---|
| Motion engine ↔ runtime | 1–4 ms | 3 cycles | Fault: stop the axes in a controlled way. Applies in the other direction too. |
| Edge gateway (TCP/UDP data) | 100 ms – 1 s | 3 × interval | Last value or a default, with a warning. |
| Measurement from another plant over VPN | 1–10 s | 3 × interval | Last value for a while, then a fallback value. |
| Script: weather, temperature forecast | 5–15 min | 3 × interval | Last value. A warning after the limit. |
| Script: electricity price (table) | 15–60 min | 3 × interval | Use the table as long as the rows are valid. Go to the fallback plan when they run out. |

The limit can only be set between 3 runtime cycles and 24 hours. Studio warns when a group that controls
motion has a limit above 100 ms.

### Signals in ST

Decided 17 November 2026: the PLC programmer declares groups on a **Signals** page in Studio (name, owner,
signals, types, update time and limit), not with new syntax in ST. Studio generates an ordinary GVL per
group, which is read like any other variables:

```iecst
(* Generated by Studio from the group Prices. Do not edit. *)
VAR_GLOBAL
    Prices : BUS_PRICES;          (* SpotPriceNow : REAL; Table : ARRAY[0..47] OF PRICE_ROW; *)
    Prices_Status : BUS_STATUS;   (* Quality, AgeMs, Sequence *)
END_VAR
```

```iecst
IF Prices_Status.Quality = BUS_GOOD THEN
    UsePrice := Prices.SpotPriceNow;
ELSE
    UsePrice := FALLBACK_PRICE;
END_IF;
```

Why:

- **Ordinary ST.** No pragmas or new addresses, so it works with any compiler and survives PLCopen export.
- **Studio already has the tools:** GVLs, types, Watch and build checks.
- **Ownership is enforced by Studio and the runtime, not by the syntax.** The build stops if the program
  writes to a group it does not own. The runtime ignores writes to other owners' groups and logs them.
- Groups the runtime owns itself (for example `HeatingDemand` for the scripts) are declared the same way,
  with the runtime as owner.

The alternatives were pragmas on variables (`{bus: owner := ...}`) or address areas of their own. Both need
support in the compiler and are lost in PLCopen export. They can be added later as a shortcut that Studio
translates to the same groups.

### Messages

- Have a fixed message type, sender, receiver and correlation ID. The receiver answers `accepted` or
  `rejected` with a reason.
- The queues have a fixed length. When a queue is full, the sender gets an error at once instead of waiting.
- The runtime handles incoming messages between two scans, with a fixed maximum per scan.

### Control and supervisor

- A **supervisor** starts the processes in the right order, watches heartbeats and restarts a process after a
  rule set in the project. The supervisor never restarts the runtime silently. That must be visible and
  logged.
- The supervisor gives each process its own user, priority and possibly core from the device profile (see
  below).
- Studio talks only to the supervisor for deploy and status, through the plugin API. A deploy sends one
  version of the whole project: program, bus layout, scripts, motion setup, visu and edge setup. The
  supervisor switches all the parts together, or none.

Today the runtime plays part of this role: a program package carries the program and the setup of its
services (bus areas, KNX gateway, HMI gateway, fieldbus, PLC services, alarms, recipes, data sources,
symbols), the runtime checks all of it before it switches, keeps the old program if anything does not fit,
and starts the services after the switch.

## Cores and priorities

The processes and the bus are the same whatever the hardware. What varies is how they are distributed.
That is in the device profile of each model.

**Rule:** the process with the shortest cycle gets the highest priority (rate-monotonic). The real-time
processes use `SCHED_FIFO`. All others use `SCHED_OTHER` with cgroup limits.

| Hardware | Distribution |
|---|---|
| **One core** (PFC200 G2: Cortex-A8 1 GHz, 512 MB RAM, PREEMPT_RT Linux) | Runtime and motion share the core with `SCHED_FIFO`; the one with the shorter cycle gets the higher priority. Script engine, gateways and supervisor get what is left. Studio should show the estimated CPU load per process and warn when the real-time part uses more than about 60 % of each cycle. |
| **Two cores** | Core 1 is isolated for real time (runtime and motion). Core 0 takes the rest. |
| **Four or more** | Runtime and motion each on an isolated core. The rest share the others. |

When runtime and motion have a core each, the cycles are synchronised through the bus. Motion writes its
group every motion cycle, and the runtime reads the latest picture at the start of its scan. Neither waits
for the other.

Measured on the 750-8212 (17 November 2026): with a 1 ms cycle and no overruns, 89–98 % of the scans
started less than 50 µs late; the tail of up to 0.7 ms came from threads with higher priority (K-bus 86,
CODESYS 81). The runtime's scan thread runs at priority 55: above the IRQ threads and WAGO's asynchronous
threads, below `DAL_TriggerWdg` (56). Since `sched_rt_runtime_us = -1` on the PFC200, the runtime has its
own guard that demotes a hanging scan thread and stops the program with its outputs off.

## Access to I/O on the target platforms

Reviewed 17 November 2026 in the vendors' own GitHub repositories. Both vendors document that a runtime
other than their own can drive local I/O, but in two different ways. The runtime therefore has an I/O
interface that fits both models.

### WAGO PFC200: we become the K-bus master ourselves

- **ADI/DAL** (Application Device Interface / Device Abstraction Layer) is WAGO's C interface for the K-bus.
  The example `HowTo_ADI-MyKBusApplikation` in [WAGO/pfc-howtos](https://github.com/WAGO/pfc-howtos) shows
  an application of its own that drives the K-bus and reads and writes process data. The PFC200 G2
  (750-8212 to 750-8216) is listed as compatible.
- **Only one master.** WAGO writes: "The ADI/DAL could only be used by one master, it could be the
  CoDeSys-Runtime or your own application." That is the intention: Procerion replaces CODESYS on the PFC.
  The firmware's own choice in the web interface works for this: "none" under PLC Runtime (WAGO's custom
  runtime) starts Procerion through an event hook, and CODESYS can be chosen again the same way.
- **We drive the cycle.** In the "running" mode data is only exchanged when the application calls
  `libpackbus_Push()`. Output modules switch their outputs off if more than 50 ms pass without a K-bus cycle.
  The DAL watchdog, however, only reports an event when the application hangs; the runtime's own guard
  switches the outputs off.
- **Rust bindings of our own.** The runtime uses the MIT crate `crates/wago-dal`, which declares the DAL
  table itself and loads `libdal.so.0` with `dlopen` at run time; no WAGO header is copied into the
  repository. The module table comes from `ldkc_KbusInfo_*`.
- **Cross-compilation** happens on Windows with Zig (`armv7-unknown-linux-gnueabihf.2.28`), not with WAGO's
  SDK. WAGO's [pfc-firmware-sdk-G2](https://github.com/WAGO/pfc-firmware-sdk-G2) (MPL-2.0) would build
  `.ipk` packages; it is not used.
- **Useful models:** `pfc-modbus-server` (the K-bus as a Modbus server in a Docker container) and
  `HowTo_AccessRetainVariables` (retain memory from C).
- **Node-RED and the K-bus over MQTT.** WAGO's Node-RED nodes
  [`@wago/node-red-io-api`](https://flows.nodered.org/node/@wago/node-red-io-api) (MIT) need an open K-bus
  API on the PFC: a daemon that reads and writes the K-bus and publishes process data as JSON over MQTT.
  The daemon itself, [wago-kbus-daemon](https://github.com/jessejamescox/wago-kbus-daemon), is C under
  **GPL-3.0**. It shows that the K-bus can be driven from a Linux process of its own on newer firmware. We
  may read it to understand, but never copy code from it into our MIT libraries.

### Phoenix Contact PLCnext: we become an app in their runtime system

- [PLCnext/SampleRuntime](https://github.com/PLCnext/SampleRuntime) (MIT, firmware and SDK 2026.0,
  AXC F 2152) is Phoenix Contact's own example of integrating another runtime. Such a runtime replaces the
  real-time parts of PLCnext (ESM and eCLR), as CODESYS does.
- **A process of its own, started by PLCnext.** The runtime is started by the PLCnext firmware, initialises
  the component framework with `ArpSystemModule_Load` and uses the components `Arp.Plc.AnsiC` and
  `Arp.Plc.DomainProxy`. The firmware (ARP) keeps running under us.
- **Axioline I/O through the Global Data Space.** The buffer of an I/O port is fetched with
  `ArpPlcIo_GetBufferPtrByPortName`. Inputs are read between `ArpPlcGds_BeginRead` and `ArpPlcGds_EndRead`,
  outputs written between `ArpPlcGds_BeginWrite` and `ArpPlcGds_EndWrite`. State changes (start, stop) come
  via `ArpPlcDomain_SetHandler`.
- **Real time.** The example runs the I/O cycle in a `SCHED_FIFO` thread with priority 80, within the
  67–82 the ESM tasks also use. The program file needs `setcap` after every deploy. Phoenix Contact
  recommends exchanging data with the Axioline buffer at most once per millisecond.
- **Rust:** [PLCnext/rust-sample-runtime](https://github.com/PLCnext/rust-sample-runtime) from 2019 is
  marked as early and "should not be used for production applications". We make our own bindings to the
  ANSI C library.
- **Distribution** can be as a PLCnext app. See
  [PLCnextAppExamples](https://github.com/PLCnext/PLCnextAppExamples) and
  [App-Info-Schema](https://github.com/PLCnext/App-Info-Schema).

### What it means for the runtime

| | WAGO PFC200 | Phoenix PLCnext |
|---|---|---|
| Who drives the bus | Procerion (K-bus master) | The PLCnext firmware; we read and write the buffers |
| Vendor's runtime | Not running (CODESYS deselected) | ESM/eCLR replaced, ARP keeps running |
| Who starts us | Init script / the firmware's event hook | The PLCnext firmware starts the runtime process |
| Cycle | We call `libpackbus_Push()` | We copy GDS buffers, at most once per ms |
| Watchdog | Outputs off after 50 ms without a K-bus cycle, and the runtime's own guard | Through the PLCnext states (to be verified) |
| Rust | `crates/wago-dal` (own declarations, `dlopen`) | Own FFI bindings to `Arp.Plc.AnsiC` |

The runtime therefore has an **I/O adapter trait** with two approaches behind it: "bus master" (WAGO),
where the adapter drives the cycle, and "host buffer" (PLCnext), where the adapter copies in and out of a
buffer someone else drives. The scan loop, the bus and the plugin API are the same on both. The first, K-bus,
is built; the second is not.

### Remaining risks on the PFC200

- **Memory.** 512 MB is shared between Linux, the runtime, the gateways, possibly Python and Docker. Python
  with typical HTTP and JSON libraries must be measured.
- **Real time under load.** Jitter with load from Python and the network at the same time is not measured.
- **Firmware updates.** What a firmware update does to the runtime's installation and to the event hook.
- **Variants.** Memory and performance vary between article numbers.

Sources: [WAGO PFC200 G2](https://www.wago.com/us/io-systems/pfc200),
[PFC200 Docker-Ready](https://www.wago.com/us/products/automation-technology/wireless-ethernet-gateway/pfc200-docker).

## Licences

The Procerion Runtime, Studio, the plugin API, the driver contract, the signal bus format and the platform
binding `crates/wago-dal` are under MIT or Apache-2.0, at your option; the ST libraries are under MIT. The whole model is in [LICENSING.md](../LICENSING.md). The vendors'
platforms have licences of their own, and we adapt to them where needed.

- **Vendor bindings are kept in libraries of their own.** Everything that ties us to a platform (FFI to
  WAGO's DAL, PLCnext's `Arp.Plc.AnsiC`) is in crates of its own per platform, such as `crates/wago-dal`.
  The core (runtime, bus) depends only on our own I/O interface and builds without any vendor SDK.
- **Our ST libraries and platform bindings are MIT**, as far as the vendor's licence allows. Vendor
  headers, libraries and tool chains are not put in our repository unless their licence allows it; the
  WAGO binding declares what it needs itself and loads the library at run time.
- **A licence conflict is solved with libraries of our own.** If something cannot be combined with our licences,
  we write an implementation of our own of what we need instead of pulling a foreign licence into our code. GPL code
  (for example `wago-kbus-daemon`) is only a source of knowledge, never copied.
- **Linking with the vendor's library** happens on the target platform at run time. What their licence asks
  of us when distributing finished binaries is checked per platform before the first release.
- **Python packages and other dependencies** in the script engine will be listed with their licences in the
  locked package, so the project knows what it distributes.

## Security

- The bus is **local**: shared memory and Unix sockets on the PLC, no TCP port. Access is controlled with
  file permissions per process user.
- Only the processes that need it get network access. The firewall on the PLC is set up accordingly.
- The edge gateway will be the most exposed process. It runs as its own user without access to the bus's
  write areas for runtime and motion, and a tunnel lets nothing through that the project does not allow.
- The script engine runs scripts with limited access to the file system and the network. Which hosts a
  script can reach can be limited per script in the project.
- Passwords, tokens and VPN keys follow the same rule as everywhere in Procerion: environment variable or key
  store, never in arguments, files in the project or the log. The runtime keeps secrets for its data sources
  in its own file with mode 0600, set from Studio and never sent back.

## Order

1. ✅ **Lock the bus data format** (groups, types, quality, messages) in a schema with contract tests, the same
   method as the plugin API. Done 17 November 2026: [SIGNALBUSS.md](SIGNALBUSS.md) and
   [`bus/v1/`](bus/v1/).
2. ✅ **Bus library in Rust** (`crates/bus`): layout, shared memory, seqlock slots, quality, heartbeat.
   Tested with several processes and a writer that crashes in the middle of an update. The message
   transport comes when the first process needs it.
3. ✅ **Procerion Runtime on the PC** (`crates/procerion-runtime`): program interface
   (`abi/procerion_program.h`), STruC++ to native library, scan loop, process image, simulated I/O, bus
   bindings, control port with TLS, the adapter `plugins/procerion`, build and deploy from Studio. See
   [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md).
4. **Signals page in Studio:** groups, owners, limits, generated GVL, build checks, quality and age in Watch.
5. **Script engine, first version:** Python, interval scripts, groups and tables. Web data and prices are
   covered by the data sources meanwhile.
6. ✅ **The PFC200** (from 17 November 2026): cross-compiled runtime and programs, K-bus through
   `crates/wago-dal` with CODESYS deselected, jitter measured, watchdog with outputs off, RUN/STOP switch,
   update from Studio, the HMI and KNX gateways on the PLC. Remaining: memory under load, and whether Python
   runs in Docker or directly.
7. **Supervisor and combined deploy** from Studio. Partly in the runtime (see
   [Control and supervisor](#control-and-supervisor)).
8. **The visu gateway reads from the bus** when the source is our own runtime.
9. **Edge gateway:** TCP/UDP services first, then VPN.
10. **CNC/motion engine** on the bus, with the simulator as the first source.
11. **PLCnext:** an I/O adapter of the "host buffer" kind for `Arp.Plc.AnsiC`, with SampleRuntime as the
    model, delivered as a PLCnext app.

## Open questions

| # | Question | Status |
|---|---|---|
| 2 | Python in Docker or installed directly on the PFC200? | Decided after measuring. |
| 3 | VPN: the WAGO firmware's own VPN support or our own (for example WireGuard)? | Decided after what the lab unit has. |
| 4 | Which firmware do the lab units 750-8212 and 750-8214 have? | **Answered for the 750-8212:** FW26 (04.04.03), kernel 5.15 PREEMPT_RT, glibc 2.35. The 750-8214 has not been read. |
| 5 | What do the licences of WAGO's DAL and the PLCnext ANSI C library require when we publish MIT bindings and finished binaries? | The WAGO binding copies no header and loads the library at run time; the distribution terms are checked before the first release. |

## Decisions

| Date | Decision |
|---|---|
| 28 Dec 2026 | Licence: everything under **MIT or Apache-2.0**, at your option, the ST libraries, templates and examples under MIT, contributions under the same licences without a CLA. Replaces the model of 9 Dec. See [LICENSING.md](../LICENSING.md). |
| 9 Dec 2026 | (Replaced 28 Dec 2026.) Licence model: Studio and the runtime under the **Sustainable Use License 1.0**, the ST libraries and the parts others build on (plugin API, driver contract, signal bus, `abi/`, `wago-dal`) under **MIT**, contributions under the Harmony CLA (Option Five). Replaces the decision of 17 Nov. See [LICENSING.md](../LICENSING.md). |
| 9 Dec 2026 | Web services and MQTT are fetched by **threads in the runtime** (the data sources), not by a separate edge process. Secrets are stored on the PLC and set from Studio. |
| 20 Nov 2026 | KNX goes over **KNXnet/IP** with a gateway process of its own (`procerion-knx-gateway`) on the signal bus, owning `edge.knx` (the owner list in bus format v1 is locked). Direct use of WAGO 753-646/1646 ("Mailbox 2.0", not public) is examined later. See [KNX.md](KNX.md). |
| 17 Nov 2026 | Execution engine: **STruC++ now, our own ST compiler in Rust later**, both against the same program interface (`abi/procerion_program.h`). |
| 17 Nov 2026 | Signal groups are declared on a **Signals page in Studio**, which generates **one GVL per group**. No new ST syntax. |
| 17 Nov 2026 | The `stale` limit is **3 × the expected update time, at least 3 runtime cycles**, per group and changeable. |
| 17 Nov 2026 | (Replaced 9 Dec 2026.) The runtime is **open source (MIT)** and stays so. Platform bindings are in libraries of their own, and licence conflicts are solved with MIT libraries of our own (see [Licences](#licences)). |
| 17 Nov 2026 | Lab: **WAGO 750-8212 and 750-8214**. For PLCnext the **AXC F 2152** is the starting point (not bought). |
| 17 Nov 2026 | Procerion replaces the vendor's runtime (CODESYS on WAGO, ESM/eCLR on PLCnext). That is the intention. |
| 17 Nov 2026 | Procerion writes **its own runtime in Rust** for WAGO, Phoenix Contact and similar. OpenPLC is an alternative runtime and is not changed. |
| 17 Nov 2026 | The first target platform for our own runtime is the **WAGO PFC200**. |
| 17 Nov 2026 | The script engine uses **Python**. |
| 17 Nov 2026 | Bus access for OpenPLC (a bridge) is **postponed**. |
| 17 Nov 2026 | Distribution over cores follows the architecture: the same processes everywhere, cores of their own for real time where the hardware has them. The PFC200 G2 has one core, so there runtime and motion share by priority. |
| 17 Nov 2026 | The edge gateway gives **simple TCP/UDP services** first, and shall be able to act as a **VPN gateway** so other protocols can be reached without being implemented in it. |
| 16 Nov 2026 | The PLC runs runtime, script engine, CNC/motion engine, visu gateway and possibly edge gateway as separate processes. The price profile in Studio is removed (0.979.0). |
| 15 Nov 2026 | The visu gateway is always a process of its own ([HMI-KOMMUNIKASJON.md](HMI-KOMMUNIKASJON.md)). |
