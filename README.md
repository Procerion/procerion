# Procerion

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="branding/Procerion-Ladder.svg">
  <img src="branding/Procerion-Ladder-on-light.svg" alt="Procerion" width="520">
</picture>

Procerion is a PLC programming environment written in Rust: an IEC 61131-3
IDE (**Procerion Logic Studio**) and its own PLC runtime (**Procerion
Runtime**), with HMI, scope, fieldbus drivers and tools around them. The aim is
to give working controllers a longer life and to let one project move between
runtimes without changing tools.

The first hardware target for the runtime is the WAGO PFC200 (ARMv7 Linux).
The runtime also runs on Windows, Linux and macOS PCs, which is how Studio's
**Simulate** button works. OpenPLC is supported as an alternative runtime
through its own adapter and is never modified.

> **Status: alpha.** Most of what is described here works and is covered by
> tests, but a lot has only been checked against simulated devices, not yet in
> a lab. File formats can still change. Do not use it to control machines
> where a fault can hurt people or equipment.

![A function block diagram with online values, Watch and the project tree](screenshots/function_block_diagram.png)

![The start window with the project templates](screenshots/templates.png)

<details>
<summary><b>More screenshots</b></summary>

Structured Text with online values

![Structured Text](screenshots/structured_text.png)

Ladder Diagram

![Ladder Diagram](screenshots/ladder_diagram.png)

Sequential Function Chart with the active step

![Sequential Function Chart](screenshots/sequential_function_chart.png)

The HMI designer

![HMI designer](screenshots/hmi.png)

The alarm configuration and the recipes of the home brewery template

![Alarm configuration](screenshots/alarm_configuration.png)

![Recipes](screenshots/recipes.png)

The device view: a PFC200 with its K-bus modules and the I/O addresses

![Device view](screenshots/device_view.png)

The network view: the controller, a Modbus TCP coupler and an EtherCAT coupler

![Network view](screenshots/network_view.png)

The runtime connection: version, bus drivers, helper processes, users and certificates

![Runtime connection](screenshots/runtime.png)

The scope: a recording from the PLC, and its spectrum

![Scope](screenshots/scope.png)

![Scope spectrum](screenshots/scope_fft.png)

Views by field of work in the scope: the menu, and the phasors of a three-phase network

![The menu of scope views](screenshots/scope_views.png)

![Phasors and sequence components](screenshots/scope_phasors.png)

</details>

## What is in it

**Logic Studio (the IDE)**

- Structured Text with a language service (completion, signature help,
  diagnostics, go to definition, rename), Function Block Diagram, Ladder
  Diagram and Sequential Function Chart editors. LD and FBD support jumps,
  return, EN/ENO and function blocks of the project; SFC has macro steps,
  parallel branches and a reset.
- Object-oriented ST: interfaces, methods, properties, classes, namespaces,
  and most of IEC 61131-3:2025 through a rewrite before compilation (see
  [IEC 61131-3 conformance](docs/IEC61131-3.md)).
- Multiple tasks (cyclic, event, freewheeling), each on its own thread in the
  Procerion Runtime, with a chosen bus-cycle task.
- Device view in the style of TIA Portal: stations, racks, modules, fixed I/O
  addresses, "read from the device", network view.
- Watch and force, trend, and **Procerion Scope**: recording in the runtime,
  triggers, black box on faults and alarms, math channels, FFT, spectrogram,
  harmonics and power quality (THD, flicker), events and notes.
- Visualisation designer and HMI: native viewer, web page served by the HMI
  gateway on the PLC, commands and set points, alarms with history,
  recipes, multiple languages.
- Alarm configuration, recipe manager, symbol configuration, traces, data
  sources (HTTP and MQTT) — all generated into the PLC program or the program
  package, no hidden runtime magic.
- Libraries as versioned packages (ST source with a manifest), upgrade in
  place; bundled libraries for control, signal processing, energy prices,
  WAGO special modules and more.
- Project files are one TOML file that can be kept in Git; a project package
  carries the Git history. Project and I/O reports as HTML, PDF and CSV.
- Import from PLCopen XML and from CODESYS projects (through a local CODESYS
  installation), export to PLCopen XML.
- A command line, `procerion-cli`, that makes, checks, builds and tests projects
  for scripts, CI and agents ([docs/CLI.md](docs/CLI.md)).
- Built-in help in English, Norwegian, German and French, MCP servers for
  the help and the project ([docs/MCP.md](docs/MCP.md)): with one of them an AI
  assistant can make, build, test and simulate a whole project; and an optional chat assistant (Claude or a local
  Ollama model).
- User interface in English, Norwegian (bokmål), German and French.

**Procerion Runtime**

- Runs programs compiled from ST to C++ with
  [STruC++](https://github.com/Autonomy-Logic/STruCpp) and a C ABI, so a native
  Rust compiler can replace it later.
- Real-time scan with `SCHED_FIFO`, absolute deadlines, jitter statistics,
  watchdog that switches the outputs off, RETAIN/PERSISTENT variables.
- Control port with JSON-RPC over TLS, user and service roles, program upload
  while running, update of the runtime itself from Studio.
- I/O: WAGO K-bus (PFC200), Modbus TCP couplers, Modbus TCP/RTU field devices,
  BACnet/IP, EtherNet/IP scanner, EtherCAT and PROFINET (as separate driver
  processes), KNXnet/IP gateway, Modbus TCP server, status page.
- Optional services started by the runtime: HMI gateway, KNX gateway, data
  sources, alarm history, recipes.

## Download

The [latest release](https://github.com/Procerion/procerion/releases/latest) has:

| File | For |
|---|---|
| `procerion-<version>-setup.exe` | Windows: the installer; choose the runtimes, function block libraries and extensions |
| `procerion-<version>-windows-x86_64.zip` | Windows, portable: unzip and start `procerion.exe` |
| `procerion-<version>-linux-x86_64.tar.gz` | Linux (x86-64, glibc 2.35 or later): unpack and start `procerion` |
| `procerion-<version>-macos-aarch64.tar.gz` | macOS on Apple Silicon: unpack and start `procerion` |
| `procerion-runtime_<version>_armhf.ipk` | WAGO PFC200: the first installation from its web-based management |
| `procerion-runtime-<version>-linux-arm.zip` | WAGO PFC200: the runtime update package Studio offers over the control port |

Studio fetches the compilers (STruC++ and Zig) and checks them on the first
build, and on Windows also Node.js when the PC has none. On Linux and macOS,
Node.js 22 or later with npm must be installed. The files are
not code-signed yet: Windows SmartScreen may warn, and on macOS run
`xattr -dr com.apple.quarantine <folder>` once when the archive was opened in
Safari or Finder. Extensions and CNC come as packages from their own releases
([extensions](https://github.com/Procerion/procerion-extensions/releases),
[CNC](https://github.com/Procerion/procerion-cnc/releases)), each zip for
Windows, Linux, macOS and the PFC200. `SHA256SUMS` is signed; check it with
`procerion-runtime verify-sums <folder>`.

## Repositories

| Repository | What it holds |
|---|---|
| [procerion](https://github.com/Procerion/procerion) | Logic Studio, Procerion Runtime, runtime adapters, fieldbus drivers, help, templates (this one) |
| [procerion-libraries](https://github.com/Procerion/procerion-libraries) | the ST libraries; the submodule `libraries/` here |
| [procerion-extensions](https://github.com/Procerion/procerion-extensions) | PLC extensions: OCPP central system, Apple Home bridge, Home Assistant |
| [procerion-cnc](https://github.com/Procerion/procerion-cnc) | CNC engine, CNC tool and operator panel |
| [procerion-devices](https://github.com/Procerion/procerion-devices) | the device catalogue Studio downloads |

Clone with the libraries:

```sh
git clone --recursive https://github.com/Procerion/procerion.git
```

## Building

You need Rust stable. Studio (`crates/studio`) is a separate workspace with
its own `Cargo.lock`; everything else is in the root workspace.

```sh
# Runtime, adapters, drivers, libraries of the root workspace
cargo test --locked --workspace
cargo build --locked --release -p procerion-runtime

# Logic Studio
cargo run --locked --manifest-path crates/studio/Cargo.toml --release
```

Building PLC programs for the Procerion Runtime needs Node.js and STruC++
and a C++ compiler: Zig, for the PC itself and for cross-compiling to the PFC200
(Studio installs both on first use: `scripts/install-strucpp.ps1` and
`scripts/install-zig.ps1` on Windows, `scripts/install-toolchain.mjs` on Linux
and macOS), or g++ when `PROCERION_CXX` names it. Cross-building the runtime for the PFC200 uses
`cargo-zigbuild`; see [Procerion Runtime](docs/PROCERION-RUNTIME.md).

The HMI gateway builds without the desktop parts:

```sh
cargo build --release --manifest-path crates/studio/Cargo.toml \
  --no-default-features --bin procerion-hmi-gateway
```

## Repository layout

```text
crates/studio/            Logic Studio (GUI), visualisation, HMI gateway
crates/procerion-runtime/ Procerion Runtime
crates/runtime/           plugin API types and client (JSON-RPC over stdio)
crates/st-language/       ST lexer, structure checks, completion
crates/catalog/           package and device catalog
crates/help/              help pages in four languages and their examples
crates/i18n/              translation catalogues
crates/ui/                the look Studio shares with setup tools and Visu
crates/bus/               shared-memory signal bus
crates/driver/            contract for fieldbus driver processes
crates/knx, knx-gateway/  KNXnet/IP library and gateway
crates/mcp/               MCP server for help and projects
crates/wago-dal/          bindings to WAGO's device abstraction layer
drivers/                  EtherCAT and PROFINET drivers
plugins/                  runtime adapters (Procerion Runtime, OpenPLC)
libraries/                ST libraries
templates/                project templates
examples/                 example programs and packages
docs/                     documentation
```

## Documentation

Start with [the documentation index](docs/README.md). The most used pages:

- [Architecture](docs/ARKITEKTUR.md) and [processes on the PLC](docs/PLS-PROSESSER.md)
- [Procerion Runtime](docs/PROCERION-RUNTIME.md)
- [Plugin API](docs/PLUGIN-API.md)
- [Writing an extension](docs/WRITING-AN-EXTENSION.md)
- [Integrations and extensions](docs/INTEGRASJONER.md)
- [Device view](docs/DEVICE-VIEW.md), [fieldbuses and device packages](docs/FELTBUSS-OG-ENHETSPAKKER.md)
- [Scope](docs/SCOPE.md), [SFC](docs/SFC.md), [Ladder](docs/LADDER.md), [PLCopen XML](docs/PLCOPEN-XML.md)
- [Roadmap](docs/ROADMAP.md)

Where both exist, `NAME.md` is English and `NAME.nb.md` is Norwegian.

## Contributing and licence

Procerion is open source, under the MIT License ([LICENSE-MIT](LICENSE-MIT)) or
the Apache License 2.0 ([LICENSE-APACHE](LICENSE-APACHE)), at your option. The ST
libraries, templates and examples are under the MIT License alone. You may use it in
commercial and closed products; keep the copyright line and the licence text. Your
own PLC programs and projects are yours.

If you build a product on Procerion, we would be glad if you mentioned it where your
users see it, for example "Based on Procerion". A changed version needs a name of its
own. See [LICENSING.md](LICENSING.md).

Contributions are welcome under the same licences, without a separate agreement; see
[CONTRIBUTING.md](CONTRIBUTING.md). External runtimes, compilers, libraries and
packages keep their own licences. No OpenPLC runtime or vendor software is
distributed with Studio, and vendor headers are not copied: bindings to vendor
libraries are written from public documentation.

New integrations need the model, firmware, sources, test date and repeatable
tests before support is claimed.

WAGO, Beckhoff, Belimo, Phoenix Contact, Siemens, Weidmüller, CODESYS and the
other product and protocol names are trademarks of their owners; EtherCAT® is
a registered trademark licensed by Beckhoff Automation GmbH, Germany.
Procerion is not affiliated with or endorsed by them. See
[LICENSING.md](LICENSING.md#trademarks).

Norsk: [README.nb.md](README.nb.md).
