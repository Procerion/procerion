# Roadmap

This is a short public roadmap. It describes direction and order of work, not delivery dates.
"Done" means implemented and covered by automated tests; many parts are not yet verified on
physical hardware, and those are marked as such.

## Current priority

Studio should work completely, visually and functionally, against the Procerion runtime before
new vendor integrations are added.

- The whole workflow against the own runtime without errors: new project or template, the ST,
  FBD, Ladder and SFC editors, build, upload, Watch, force, I/O and the device view, KNX and HMI.
  Most of it is covered by end-to-end tests against a real runtime process.
- A visual review of all tabs and dialogs: layout, light and dark theme, scaling, cut-off text
  and all four languages (English, Norwegian, German, French).
- Lab verification on a WAGO PFC200 with couplers and the field bus devices described below.
- Bugs found along the way are fixed before new features.

## Next

Ease of use and the look of Studio come first and go on beside the rest. The five points below are wishes
without a finished plan yet.

- **KNX configuration** in the way of ETS: topology, group addresses, devices and bus monitor. Today Studio
  imports group addresses and runs a KNX/IP gateway on the PLC. What is possible with the makers' product files
  has to be found out first.
- **DALI configuration:** find and address luminaires, groups, scenes, levels and faults. Today there is a
  function block for a line that is already addressed.
- **More AI providers to choose from** in Studio's assistant, such as OpenAI and Grok, with the same tools and the
  same draft for all. Today: Claude and local models through Ollama, and an MCP server for other agents.
- **A command line inside Studio** that follows the place in the project tree, with commands such as
  `add POU name Vent type ST`, sharing its words and its code with `procerion-cli`.
- **Nothing to install beside Studio:** packages for Linux (`.deb` and `.rpm`) that bring what a build needs, Node.js
  fetched on macOS and Linux as on Windows, and builds without the internet right after installation.

## Maintenance of running plants

The next work, before new languages and protocols: functions that save time when a plant is
commissioned, debugged and kept running for years.

| Step | Area | State |
| --- | --- | --- |
| 1 | Online change: an upload to a running PLC keeps the values of all variables with the same path and type, and Studio shows beforehand what is kept and what starts from its initial value | Done in 0.999.330 (runtime v0.87.0); later: changed initial values, data migration |
| 2 | Compare with the PLC: the upload carries a copy of the project, and Studio shows what differs from the project open | Done in 0.999.331 (runtime v0.88.0) |
| 3 | Cross reference over the whole project: declarations, reads, writes and calls in all languages, and the bindings of the HMI, alarms, MQTT, OPC UA and extensions | Done in 0.999.332; later: from a scope event to the writer |
| 4 | Static analysis: a set of rules (writes from several tasks, several writers to one output, unused variables, division by zero, CASE without ELSE, and more) | Done in 0.999.333 |
| 5 | Test manager: tests of your own POUs in the simulation, with inputs and expected outputs over time | Done in 0.999.334 (runtime v0.89.0) |
| 6 | Time per POU and function block, next to the scope | Done in 0.999.335 (runtime v0.90.0) |
| 7 | Debugger with breakpoints, stepping and a call stack | Done in 0.999.336 (runtime v0.91.0) for ST; conditions, hit counts and breakpoints on FBD/LD networks and SFC steps in 0.999.337 (runtime v0.92.0) |

## Before the first public release

| Area | State |
| --- | --- |
| Users and roles on the runtime (viewer, operator, engineer, administrator) | Done; lab test remaining |
| Certificate store on the PLC, managed from Studio (renewal, signing requests, trust lists) | Done; lab test remaining |
| TLS for the HMI gateway and the status page from the certificate store | Done; lab test remaining |
| OPC UA server on the PLC (separate process, logins as runtime users with their roles, limited by the symbol configuration) | Done; lab test remaining |
| Signed runtime updates and signed release checksums | Done (runtime v0.74.0) |
| Operator login on the HMI panels (runtime users and roles, role per command and page, PIN codes, automatic logout, journal) | Done: role per page, PIN codes for touch panels, preview as a role (Studio 0.999.274); lab test pending |

## Runtime and PLC processes

See [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md) and [PLS-PROSESSER.md](PLS-PROSESSER.md).

| Area | State |
| --- | --- |
| Own runtime in Rust (Linux, WAGO PFC200 first) | Done; first runs on a PFC200 |
| Several tasks with priorities, event and freewheeling tasks | Done; lab test remaining |
| RETAIN/PERSISTENT, Modbus TCP server, Modbus RTU master, status page | Done; lab checklists in the runtime document |
| Update of the runtime from Studio | Done |
| HMI gateway on the PLC | Done; lab test remaining |
| Data sources (HTTP, MQTT subscribe and publish), price series | Done; lab test remaining |
| CNC engine as its own process beside the runtime (planning with acceleration and look-ahead, Enable, Feed hold and override from the program) | Done with simulated axes; drives (EtherCAT CSP) and lab test remaining |
| CNC operator panel with a USB pendant (jog, feed override, start/pause/reset, display) | Done (XHC HB04) |
| Script engine (Python), edge gateway as own processes | Planned |
| Phoenix Contact PLCnext as second target | Planned |

## Field buses and device packages

Vendor-independent I/O, chosen from a device catalog, scanned and compared with the project.
Architecture: [FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md).

| Step | State |
| --- | --- |
| F0 Foundation: catalog format 3, `fieldbus.json`, driver contract, `bus.scan` | Done |
| F1 Modbus: coupler profiles, field devices with points, CSV import, RTU | Done; Weidmüller UR20 not lab-verified |
| F2 EtherCAT: own master, ESI import, scanning, cyclic data | Mostly done; start-up parameters (InitCmd/CoE) and several couplers on one line remaining |
| F3 EtherNet/IP scanner, EDS import | Done; real adapters in the catalog and lab test remaining |
| F4 BACnet/IP client with COV, EDE import | Done; real devices in the catalog and lab test remaining |
| F5 PROFINET IO controller (DCP, GSDML, cyclic RT, alarms) | Done against simulated devices; lab test remaining ([PROFINET.md](PROFINET.md)) |
| IO-Link (IODD), OPC UA client | Later |

## Studio

- **Visualisation (HMI):** operator commands, set points, animation, alarms, alarm history and
  recipes are done. Remaining: the life indicator along the HMI edge (LifeEdge) beyond the
  first steps, settings for it in Studio, and an operator evaluation in the lab.
- **IEC 61131-3:2025:** a conformance statement per table is in [IEC61131-3.md](IEC61131-3.md).
  Remaining: a statement on element level (needs the standard's tables) and generic `ANY_*`
  parameters in own POUs.
- **Electrical design:** a first import of I/O cards, channels, names and texts from an
  electrical design tool, with a preview, from OpenECraft through a package. The other way, the
  program's diagrams are written as pages with permanent IDs ([DIAGRAM-EXPORT.md](DIAGRAM-EXPORT.md)).
  Remaining: showing them in the design tool, the same for device settings, trying the import
  on real installations, and other design tools as packages of their own.
- **Engineering API:** extensions read the open project, follow its changes and propose changes the
  user takes in, and can bring devices that are set up rather than programmed, such as
  protection relays, into the project ([WRITING-AN-EXTENSION.md](WRITING-AN-EXTENSION.md)). The
  first version is new and may change until extensions outside this project use it. Remaining:
  changes to diagrams, tasks and the device view, and
  permissions and signatures for packages.
- **Extensions and settings:** a page with a signed catalog to install, update and remove extensions
  from, and one window for Studio's settings ([UTVIDELSER.md](UTVIDELSER.md)). Remaining: several
  versions side by side, permissions, and signatures of other publishers.
- **Scope:** done in several phases (triggers, black box, analysis, harmonics, flicker); see
  [SCOPE.md](SCOPE.md).
- **Assistant and MCP:** an MCP server that makes, checks, builds and tests a project, with diagrams, HMI
  and scope views, one that only reads, and a chat assistant that works on a draft with the same tools exist; see [MCP.md](MCP.md) and [ASSISTENT.md](ASSISTENT.md). The command line `procerion-cli` ([CLI.md](CLI.md)) makes, checks,
  builds and tests projects with Studio's own code. It can also simulate the program and read the recordings back, through the
  scope's analyses too. The templates [Power quality in a switchboard](../templates/16-power-quality/README.md), [Demand-controlled ventilation](../templates/17-demand-ventilation/README.md), [Hydronic heating with a heat pump](../templates/18-hydronic-heating/README.md), [Bottling line](../templates/19-bottling-line/README.md), [Traffic lights at a junction](../templates/20-traffic-lights/README.md) and [Model railway](../templates/21-model-railway/README.md) were made whole by it. Further: pictures of the HMI and the diagrams for the agent. No password, token or key is ever sent to the assistant.
- **Versions (Git):** a simple Versions window (save a version, compare, synchronize, open an
  old version as a copy); branches and the server setup are under Advanced.
- **Language service:** a full LSP, safe refactoring across the project and a parser-based
  formatter are long-term goals.
- **Debugging:** breakpoints and stepping where the runtime supports it.

## Packages and ecosystem

See [PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md) and [UTVIDELSER.md](UTVIDELSER.md).

Done: packages install into the user's own package folder, and
[WRITING-AN-EXTENSION.md](WRITING-AN-EXTENSION.md) goes from a working MIT example (a device
adapter, a tool and a host test) to an installable package.

- A local package database with several versions, update, uninstall and rollback.
- A project lock on package version and hash, with an offline view when a package is missing.
- The plugin API crates published on crates.io as a versioned SDK.
- Later: a searchable catalog (publisher, version, licence, platforms, test status), signing,
  key rotation and revocation. A template store would be a register of template packages.

## Long term

Replace existing PLC runtimes with the Procerion runtime on more hardware, while keeping
OpenPLC as an unmodified alternative runtime.
