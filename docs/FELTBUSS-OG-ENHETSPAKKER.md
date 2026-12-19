# Fieldbuses and device packages

Norsk: [FELTBUSS-OG-ENHETSPAKKER.nb.md](FELTBUSS-OG-ENHETSPAKKER.nb.md).

The goal is that Procerion can use I/O and field devices from many vendors over
many protocols (Modbus TCP/RTU, EtherCAT, EtherNet/IP, BACnet, PROFINET, later
IO-Link and others), chosen from a catalog, scanned and compared with the project
the way the WAGO 750-362 and the K-bus work. The foundation came first; the
protocols came after. The plan (phases F0–F5) is in the roadmap.

This document builds on [INTEGRASJONER.md](INTEGRASJONER.md) (no vendor code in
Studio), [ENHETSKATALOG.md](ENHETSKATALOG.md) (catalog format 2: buses, ports,
roles), [SIGNALBUSS.md](SIGNALBUSS.md), [PLS-PROSESSER.md](PLS-PROSESSER.md) and
[PLUGIN-API.md](PLUGIN-API.md).

## Starting point

What works well with WAGO, and should apply to all:

1. The device is chosen from the catalog and placed in the device view with
   modules in slots.
2. The runtime scans the bus (K-bus, the 750-362's module list) and Studio
   compares with the project.
3. The channels get PLC addresses and variables in a GVL; Watch, force and the
   HMI use them.
4. The runtime owns the bus: cyclic exchange, watchdog, outputs off when
   something stops, status.

Before this plan, points 2 and 4 were WAGO code in the runtime (`kbus.rs`,
`modbus_io.rs`) and parts of points 1 and 3 WAGO tables in Studio
(`io_addresses`). The catalog (format 2) already knew buses such as EtherCAT,
Modbus TCP, Weidmüller u-remote and Phoenix Inline, but only described how
devices connect, not how to talk to them.

## Three building blocks

| Building block | What it is | Code? | Example |
|---|---|---|---|
| **Device description** | Data about one device: identity, ports, process image, modules, parameters, diagnosis, how a scan recognises it | No | Beckhoff EK1100, Omron NX-ECC203, WAGO 750-362, a heat pump with a register list |
| **Bus driver** | The program on the PLC that speaks the protocol: scans, exchanges data cyclically or per point, reports status | Yes (own process or in the runtime) | `procerion-ethercat`, `procerion-profinet` |
| **Device package** | What is installed: descriptions for a vendor or product family, perhaps a bus driver and help pages | Can contain a driver | `org.procerion.ethercat` (driver + general descriptions), `com.example.io` (data only) |

A device package is an ordinary package
([PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md)) with `kind = "device"`.
Descriptions are always data and never run. Drivers are separate programs the
runtime starts, the way it starts the KNX gateway (`services.rs`).

## The device description (catalog format 3)

Format 3 extends format 2. Everything that was there (ports, roles, drawing,
description, blocks) stays. New is a section per protocol the device speaks:

```toml
article = "EK1100"
name = "EtherCAT Coupler"
category = "coupler"

[[port]]
bus = "ethercat"
role = "slave"
[[port]]
bus = "beckhoff-ebus"
role = "head"

[identity.ethercat]            # how the scan recognises it
vendor_id = 0x00000002
product_code = 0x044c2c52
revision = "any"

[process]                      # where the data is
layout = "modules"             # the modules in the slots decide the image

[diagnostics]
state = "ethercat-al"          # INIT/PREOP/SAFEOP/OP become quality and status
```

A module (an EL terminal, a 750 module, a u-remote module) describes its
channels:

```toml
article = "EL1008"
category = "module"
[[port]]
bus = "beckhoff-ebus"
role = "module"

[identity.ethercat]
vendor_id = 0x00000002
product_code = 0x03f03052

[[channel]]                    # the same channel model for all vendors
name = "DI{n}"
count = 8
direction = "input"
type = "BOOL"
[channel.ethercat]
pdo = 0x1a00
entry = "0x6000:{n}"
```

A field device with a register list (heat pump, air handling unit, energy meter)
describes points instead of modules:

```toml
article = "HP-100"
name = "Ground source heat pump"
category = "field-device"
[[port]]
bus = "modbus-tcp"
role = "server"

[identity.modbus]
probe = { function = "input", address = 0, expect = "…" }   # optional fingerprint

[[point]]
name = "SupplyTemp"
description = "Supply water temperature BT2"
direction = "input"
type = "REAL"
unit = "°C"
[point.modbus]
function = "input"            # coil, discrete, input, holding
address = 5
format = "int16"              # int16, uint16, int32, uint32, float32
word_order = "big"
scale = 0.1
```

Common to all protocols:

- **The channel model** (name, direction, IEC type, unit, scaling, read/write) is
  the same. Studio makes addresses, GVL variables, Watch and the HMI from it
  without knowing the protocol.
- **Identity** is what the scan compares with. Each protocol has its own key:
  EtherCAT `vendor_id`/`product_code`/`revision`, EtherNet/IP
  `vendor_id`/`device_type`/`product_code`, BACnet `vendor_id`/`model_name`,
  PROFINET `vendor_id`/`device_id`, Modbus an optional fingerprint or the vendor's
  module list (750-362: 0x2030).
- **The protocol section** (`[channel.ethercat]`, `[point.modbus]`,
  `[point.bacnet]`) is the only thing the bus driver needs beyond the channel
  model. Studio passes it on without interpreting it.

The format is described in `FORMAT.md` in the catalog repository
`procerion-devices`.

## Import from the vendors' standard files

Vendors describe their devices in standardised formats. Studio has an importer per
format that makes format 3 descriptions in a local catalog the user owns. The files
are read as data and never run; they are not redistributed unless the licence
allows it.

| Protocol | Standard file | Content we use | Status |
|---|---|---|---|
| EtherCAT | ESI (XML, ETG.2000) | Identity, PDOs (start-up parameters later) | Done (Studio 0.999.245) |
| EtherNet/IP | EDS (ODVA) | Identity, assemblies (in/out/config), connections | Done (Studio 0.999.237) |
| PROFINET | GSDML (XML) | Identity, modules and submodules, parameters | Done in the driver (see [PROFINET.md](PROFINET.md)) |
| BACnet | EDE (CSV spreadsheet) | Objects, types, units | Done (Studio 0.999.232) |
| IO-Link | IODD (XML) | Process data, parameters | Later |
| Modbus | The vendor's register list (CSV) | Points | Done (Studio 0.999.229) |

## The bus drivers

Each protocol gets a driver the runtime starts or runs when the program package
needs it:

| Driver | Mode | Data to the program | Note |
|---|---|---|---|
| Modbus (in the runtime) | Client, cyclic or per point | Process image (couplers and field devices) | The 750-362 is a coupler profile, not special code |
| EtherCAT (`procerion-ethercat`) | Master, cyclic at a fixed rate | Process image in shared memory | Own network port, raw Ethernet (CAP_NET_RAW). Own master in Rust (`drivers/ethercat`), no dependencies beyond libc |
| PROFINET (`procerion-profinet`) | IO controller | Process image in shared memory | See [PROFINET.md](PROFINET.md) |
| EtherNet/IP (in the runtime) | Scanner, implicit I/O (class 1) | Process image | ListIdentity for scanning |
| BACnet/IP (in the runtime) | Client: Who-Is, ReadPropertyMultiple, WriteProperty, COV | Process image | Own implementation in Rust |
| K-bus (in the runtime) | The platform's own bus | Process image | Stays in the runtime for the PFC200 |

The original plan put point data (BACnet, Modbus field devices) on the signal bus.
In the implementation the runtime runs Modbus field devices, BACnet/IP and
EtherNet/IP itself, and their points lie in the device's address area of the
process image. That gives fixed addresses in the program, Watch, force and scope
without a separate process.

Common contract between the runtime and a driver:

1. **Set-up** comes from the program package (`fieldbus.json`, replacing
   `io.json`): the buses, the devices with the descriptions they use, and where the
   data goes (image offset).
2. **Cyclic data** goes through a region in shared memory with the same pattern as
   the signal bus (`crates/bus`); the scan loop copies it in before the task and out
   after, as it does with the K-bus.
3. **Scanning**: the driver answers "what hangs on the bus?" with identities.
4. **Status and diagnosis** per device (connected, state, faults) are reported to
   the runtime and on in `Snapshot.io` (plugin API).
5. **Safety**: when the driver loses contact or the runtime stops, outputs are
   switched off where the protocol has a mechanism for it (watchdog, EtherCAT
   SAFEOP, an EtherNet/IP connection).

Licence: the drivers are our own code in Rust, under the Sustainable Use License like the runtime;
the driver contract (`crates/driver`) is MIT, so others can write drivers ([LICENSING.md](../LICENSING.md)). GPL stacks (for example SOEM)
are only used as a source of knowledge, never as code.

### The driver contract (`crates/driver`, `procerion-driver`, runtime v0.12.0)

- **Installation**: `<drivers>/<name>/driver.toml` (`name`, `version`,
  `contract = 1`, `executable`, `protocols`, optionally `actions`) next to the
  program file. `drivers_dir` in the runtime configuration, default `drivers` next
  to the configuration. The runtime reports the drivers' protocols in
  `capabilities.fieldbus`.
- **Messages**: one JSON line per message. The runtime writes `scan`, `start`,
  `stop` (and `configure` for drivers with `actions = ["configure"]`) on the
  driver's stdin; the driver answers `hello` (first), `scanned`, `status`,
  `configured` and `error` on stdout. Stderr is the driver's log and goes to the
  runtime's log. Since runtime v0.48.0 a running bus can also send
  `{"op":"alarm","device":…,"text":…,"raised":…}` (PROFINET alarms); the runtime
  logs it and puts an alarm mark in the scope. Older runtimes only log that the
  line was unknown.
- **Process image**: a memory-mapped file per bus
  (`procerion_driver::image::SharedImage`) with an input and an output area, each
  with a sequence lock and atomic 32-bit words (the same pattern as the signal
  bus). The driver writes inputs and counts cycles with a state; the runtime writes
  outputs.
- **Environment**: the driver gets a clean environment, only `PATH`, what Windows
  needs, and its own `PROCERION_<NAME>_*` variables. The runtime's passwords and
  keys never follow.

## Scanning and comparison

Scanning happens where the bus is, on the PLC, through the runtime:

- Plugin API v1.14: `bus.scan` gives a list of identities and positions (EtherCAT:
  order on the line; EtherNet/IP, BACnet and PROFINET: address or station name;
  Modbus: address and unit).
- Studio looks the identities up in the catalog and shows the result as for WAGO:
  "in the project", "missing in the project", "another model", with "Add to the
  project".
- Unknown devices are shown with their identity, so the user can import the
  description (ESI, EDS, GSDML …).

## In Studio

- **The device view** is generic: "+ Device …" shows what the catalog offers for
  the chosen network (EtherCAT master: EtherCAT slaves; Modbus TCP client: Modbus
  servers and so on), with a line per network in the network view.
- **Channels and points** are shown the same way for all protocols, with address,
  type, unit and variable. "Insert into GVL" makes the variables.
- **Bus set-up** (rate, network port, address, unit, watchdog) comes from the
  description and the bus's own fields, not from code in Studio.

## Phases

| Phase | Content |
|---|---|
| **F0 Foundation** | Catalog format 3, `fieldbus.json` in the program package, the driver contract in the runtime, plugin API v1.14 `bus.scan` and a generalised `Snapshot.io`, a generic "+ Device …" in Studio. The WAGO 750-362 and K-bus expressed as descriptions and a profile, without changed behaviour |
| **F1 Modbus** | Coupler profiles (750-362, Weidmüller UR20-FBC-MOD-TCP) and field devices with point maps over TCP and RTU; CSV import of register lists |
| **F2 EtherCAT** | `procerion-ethercat` (master on Linux, own port), ESI import, scanning, PDOs and start-up parameters |
| **F3 EtherNet/IP** | Scanner with implicit I/O, EDS import, ListIdentity scanning |
| **F4 BACnet/IP** | Client with Who-Is, ReadPropertyMultiple, WriteProperty and COV, EDE import |
| **F5 PROFINET** | IO controller with DCP, GSDML, cyclic RT data, alarms (see [PROFINET.md](PROFINET.md)) |
| Later | IO-Link (IODD), OPC UA |

### Status F0 (done)

| Step | Content | Version |
|---|---|---|
| 1 | Catalog format 3 in Studio (`device_catalog.rs`: `identity`, `communication`, `Channel`, `diagnostics`) and in `procerion-devices` v3.0.0; the 750-362 with the registers the runtime uses as data; Beckhoff with E-bus, K-bus and the EK1100 | Studio 0.999.77 |
| 2 | `fieldbus.json` in the program package (`fieldbus.rs`): buses and devices with vendor, article and `communication` from the description; `io.json` is still read, and a package has one of them. Modbus couplers run with the profile from the description (`modbus_io::Profile`, 750-362 by default); a protocol or device kind without a driver is refused at upload with a reason | Runtime v0.10.0 |
| 3 | Plugin API v1.14 (`crates/runtime/src/bus.rs`): `bus.scan` with `ScanRequest` (protocol, address, unit, interface, `communication`) and `ScanResult` (devices with position, address, identity and modules); the capabilities `fieldbus` and `scan`; `IoBus.name/state/message`. The runtime scans a Modbus coupler; the adapter passes the call on | Runtime v0.11.0 |
| 4a | "+ Device …" in the device view with the catalog's couplers, by vendor. A coupler in the project names its description (`definition` = `org.procerion.<vendor>.<article>`). Studio makes `fieldbus.json` and sends it to a runtime that reports `capabilities.fieldbus`; otherwise `io.json` as before. The device view warns when the connected runtime lacks a driver for a protocol. "Read through the runtime" uses `bus.scan` when the runtime can | Studio 0.999.78 |
| 4b | The direct reading ("Read from the coupler") reads the registers the description gives (`io_addresses::CouplerRegisters` from `[communication.modbus]`), so any Modbus coupler with a process image in the catalog can be read | Studio 0.999.79 |

### Status F1 (done, the UR20 not lab-verified)

Deviation from the plan: the runtime runs the Modbus field devices itself (in its
process, like the couplers), and the points lie in the device's address area in
the process image, not on the signal bus. A separate driver can come later if many
devices or RTU lines need it.

| Step | Content | Version |
|---|---|---|
| 1 | Field devices with points: a catalog entry with `[[point]]` and a `modbus-tcp` port can be added with "+ Device …". Studio places the points in the device's area (each value at a multiple of its size, BOOL as bits in their own bytes, `inout` = input and output with the same name; STRING/ARRAY/TIME left out with a warning), shows them as rows with addresses (%IX/%IB/%IW/%ID/%IL) in the device view, and sends them with place, scale and `[point.modbus]` in `fieldbus.json`. The area must start at a multiple of 8. The runtime (`modbus_points.rs`) reads the inputs in blocks per function (`max_registers` ≤ 120, `max_gap`), writes outputs only when they differ from what the device holds (read back at each connection; no periodic writing, to spare the device's EEPROM), holds the outputs at stop, and reports online/lost/error. Formats bool, int16, uint16, int32, uint32, float32, word order big/little, bit in a register | Runtime v0.52.0, Studio 0.999.228 |
| 2 | Own register list: "Generic → Modbus TCP device (own register list)" under "+ Device …" (without a catalog), and "Import register list (CSV) …" in the device view (`field_list.rs`). The import knows common column names (Norwegian and English) and values (holding/4x/HR/FC 3, S16/U32 CDAB, R/W, scale as 0.1 or 1/10), Modicon addresses (40001 = holding 0) and lists counting from 1, gives IEC names and checks the points with the runtime's rules (line numbers on errors). The list and the reading settings are stored on the device in the project; export as CSV and as the catalog's `[[point]]` tables | Studio 0.999.229 |
| 3 | Modbus RTU field devices: "Generic → Modbus RTU device (own register list)" with serial port, unit, baud, parity and stop bits in the device view (changed line settings follow the other devices on the port). `fieldbus.json` gets a bus `modbus-rtu` with `address` = the port and `line`; Studio refuses different settings or the same unit on one port. In the runtime the devices on one port share one open port and take one request at a time; a silent device becomes `lost` without closing the port, a port error opens it again; a port cannot both be an RTU line in the PLC services and have field devices | Runtime v0.53.0, Studio 0.999.230 |
| 4 | Weidmüller UR20-FBC-MOD-TCP (and -V2) as a coupler profile, from the u-remote manual. Catalog v3.5.0 has the coupler and 81 modules. `[communication.modbus]` has new keys: `packing = "slot-order"`, `image_sizes`, `watchdog = { kind = "timer", … }`, `module_list = { kind = "identifiers", … }`. Studio places the modules in slot order, byte by byte, a module of two bytes or more on a whole register, and "Read from the coupler"/"Read through the runtime" compares the module ids and offsets the coupler reports with the project. The runtime keeps the coupler's timer watchdog alive with a rising edge, restarts an expired watchdog, and sets the time to 0 at stop. Assumed: how an expired watchdog answers a write, and that a 1-byte module can take a free byte after a module with an odd number of bytes | Runtime v0.54.0, Studio 0.999.231 |

### Status F2

| Step | Content | Status |
|---|---|---|
| 1 | The driver contract and `procerion-ethercat` with scanning: own EtherCAT master (frames and datagrams, raw socket on Linux, a simulated line `simulated`) that counts the slaves, gives them station addresses and reads vendor, product code, revision, serial number and AL state from the SII EEPROM. The runtime finds the drivers, reports the protocols and passes `bus.scan` on; Studio shows what the scan found with names from the catalog | Done (runtime v0.12.0) |
| 2 | The terminal list behind a BK1120: mailbox (SM0/SM1 from the SII) and CoE SDO upload of 0xF050 in PREOP; the terminals are reported as modules | Done (runtime v0.12.0) |
| 3 | Cyclic process data: the driver checks the line against the project (vendor and product code from the catalog, in order), reads the PDO assignment over CoE (0x1C12/0x1C13), sets SM2/SM3 and FMMUs, takes the slaves INIT→PREOP→SAFEOP→OP with valid outputs before OP, and runs one LRW per cycle between the logical image and the shared process image. The working counter decides `online`/`lost`; a line gone for 2 s is set up again. Studio sends the identity and the network interface ("Network interface" on the EtherCAT coupler) | Done (runtime v0.12.0) |
| 4 | Addresses behind a BK1120 in Studio (layout `beckhoff-bk`), after the lab has shown the order in the BK1120's process image. Beckhoff's ESI shows the order (the coupler's status/control word, complex terminals in slot order, then digital bits packed) but not the alignment between the groups | Waiting for the lab |
| 5 | ESI import and EL terminals behind an EK1100: Studio reads ESI files (`esi.rs`: devices with identity, the newest revision per article, the default PDOs and their entries in order) and saves chosen devices as catalog entries ("Import ESI file …" on an EtherCAT coupler). The EK1100 has `packing = "line-order"`: the terminals in slot order, each from the next multiple of its alignment, one row per PDO entry (`io_addresses::ethercat_layout`); `fieldbus.json` gets the terminals with identity, byte and alignment. Driver 0.2.0 checks the terminals behind each device and takes process data from the SyncM type in the SII (terminals without a mailbox have it on SM0/SM1). An EK1100 with terminals must be alone on the line for now. Catalog v3.6.0: EL1004, EL1008, EL1809, EL2004, EL2008, EL2809, EL3062, EL3064, EL4002, EL4004. Start-up parameters (InitCmd) are not read yet | Done (Studio 0.999.245, runtime v0.62.0), not lab-verified |

### Lab test F2 (BK1120 with KL terminals)

1. **The PFC:** X2 must be its own network interface (separate mode in the WBM,
   not bridged with X1); the EtherCAT line connects to X2.
   `.\scripts\procerion-pfc200-deploy.ps1 -Address 192.168.10.90 -Kbus` installs
   the runtime and the driver in `/home/procerion/drivers/ethercat/` and shows the
   network interfaces and bridges (X2 is typically `ethX2`).
2. **The log** should show `drivers: ethercat … for ethercat`.
3. **Scanning:** the BK1120 coupler in Studio, "Network interface" = the name of
   X2, "Read through the runtime". Expected: the BK1120 in INIT with the KL
   terminals from 0xF050.
4. **Cyclic:** a program with the BK1120 in its own address area (for example
   %IB2000/%QB2000), uploaded. The log shows `driver ethercat: online: … slaves in
   OP, N bytes in, M bytes out`. Read %IB2000… in Watch and set outputs; note the
   order in the BK1120's image for step 4.
5. **Break:** pull the cable: `lost` in the status, the inputs keep their last
   value; plug it back: `online` again within a few seconds.

### Status F3 (done, not lab-verified)

As in F1 and F4 the runtime runs the adapters itself, and the assemblies lie in
the device's area in the process image.

| Step | Content | Version |
|---|---|---|
| 1 | EtherNet/IP scanner in the runtime (`eip.rs`): RegisterSession, Forward_Open/Forward_Close, class 1 data over UDP 2222 with a run/idle header, a timeout after RPI × (4 << multiplier) and a new connection, electronic key, CIP statuses in plain text, ListIdentity in `bus.scan`. Studio: Generic → EtherNet/IP device with assembly instances and sizes, RPI, timeout, run/idle, priority and key; the rows In/Out as ARRAY OF BYTE; ListIdentity through the runtime with "Use" and "Key" | Runtime v0.57.0, Studio 0.999.235 |
| 2 | EDS import (`eds.rs`): the identity in `[Device]` and the connections in `[Connection Manager]` with instances from the path (also symbolic `AssemN`/`ParamN`), sizes, configuration data, run/idle, priority and RPI. Connections the runtime cannot open (multicast T→O, not class 1) are marked. "Use" fills in the settings with the product as the electronic key; export to the catalog. The runtime: configuration instance 0 = no configuration segment (Input Only) | Studio 0.999.237, runtime v0.58.0 |
| 3 | Catalog devices with `[identity.ethernetip]` are recognised in the ListIdentity answer; a catalog device with an `ethernet-ip` port as `adapter` and `[communication.ethernetip]` is offered under "+ Device …". No real adapter is described in the catalog yet | Studio 0.999.238 |

### Status F4 (done, not lab-verified)

As in F1 the runtime runs the BACnet devices itself, and the points lie in the
device's area in the process image.

| Step | Content | Version |
|---|---|---|
| 1 | BACnet/IP client in the runtime (`bacnet.rs`): BVLC/NPDU/APDU by ASHRAE 135, ReadPropertyMultiple with ReadProperty as a fallback and halving on too-long answers, WriteProperty with priority (default 16), hold or relinquish at stop, routed devices (network and MAC), Who-Is/I-Am in `bus.scan` with name, vendor and model. Studio: Generic → BACnet/IP device, EDE import and export, export to the catalog (`[point.bacnet]`), settings and Who-Is through the runtime | Runtime v0.55.0, Studio 0.999.232 |
| 2 | COV subscriptions: SubscribeCOV with unconfirmed notifications, lifetime (default 300 s) renewed at half time, notifications straight into the inputs also between cycles, a full read every 10 s, objects without COV read each cycle, subscriptions taken again after a lost connection and cancelled at stop. Status flags as a BYTE (alarm/fault/overridden/out of service); fault or out of service gives the state `error`. Studio: "Values on change (COV)" with lifetime, "Add status flags" | Runtime v0.56.0, Studio 0.999.233 |
| 3 | Catalog devices with `[point.bacnet]` and `[identity.bacnet]` (`vendor_id` and `model_name`). The Who-Is table shows the catalog device that answered, "Take the points" gives a generic device the catalog's object list, and for a catalog device a different vendor id or model is reported. No real BACnet device is described yet | Studio 0.999.234 |

## Open questions

- EtherCAT needs its own network port. The PFC200 750-8212 has two ports (X1/X2),
  which can be in switch or separate mode; one of them must be the EtherCAT port.
  On Windows the driver has only the simulated line (`simulated`); real EtherCAT on
  Windows would need Npcap.
- Where vendor descriptions should live: in the open catalog (`procerion-devices`)
  where the licence allows it, otherwise in the user's local catalog after import.
