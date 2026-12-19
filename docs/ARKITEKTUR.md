# Architecture

Norsk: [ARKITEKTUR.nb.md](ARKITEKTUR.nb.md).

This page describes the IDE side and how it meets the runtimes. How the PLC
itself is split into processes (runtime, script engine, CNC/motion, HMI
gateway, edge gateway) is in [PLS-PROSESSER.md](PLS-PROSESSER.md); the runtime
itself is in [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md).

## Principles

- **No vendor code in Studio.** Products are connected through extensions:
  adapters, tools and content. See [INTEGRASJONER.md](INTEGRASJONER.md).
- **The IDE, the ST tool chain, the transport and the runtime are separate
  components.** Reading values from a device gives neither compilation nor
  program download. A compiler that emits ARM code does not by itself give a
  program that runs under an existing controller's scheduler and firmware ABI.
- **Offline work needs no runtime.** A project is edited, checked and built
  against a target profile; the connected instance is checked again before a
  deploy.
- **Capabilities decide, not names.** Studio shows what an adapter announces
  in its capabilities and never assumes a capability that is not announced.
  Unsupported functions are hidden or disabled with an explanation, and the
  same check is enforced again when building and deploying.

```mermaid
flowchart TB
    UI[Logic Studio, egui] --> App[Project model and services]
    CLI[CLI and CI] --> App
    App --> Lang[ST language service]
    App --> Build[Build and artifacts]
    App --> Host[Plugin host]
    Host --> RA[Runtime adapter]
    Host --> CA[Compiler adapter]
    Host --> DA[Device adapter]
    Host --> Tools[Tools with their own window]
    RA --> PR[Procerion Runtime]
    RA --> OP[OpenPLC]
    CA --> STruC[STruC++ and a C++ compiler]
    DA --> Dev[Devices that do not run our program]
```

Studio talks to adapters over the [plugin API](PLUGIN-API.md): JSON-RPC 2.0
over stdio, one process per adapter. Disk, network and compilation run outside
the render thread. The adapter for the Procerion Runtime talks to the runtime's
control port over TLS with the same JSON-RPC methods.

## Technology choices

- **GUI:** egui/eframe 0.31.1. The workspace is inspired by Blender
  (dockable areas, context properties, saved workspaces) and laid out like
  CODESYS; no Blender code or pixel copy. Panels are docked with egui_dock
  (`crates/studio/src/dock_layout.rs`); layouts are saved in an own format
  (splits and tab groups), not egui_dock's internal state, so saved layouts
  survive new versions. Built-in workspaces: Programming, Commissioning,
  Diagnostics, Devices.
- **ST editor:** an own editor surface on egui with a language service
  (`crates/st-language` for lexing, structure checks and completion, and a
  semantic check through the compiler's front end). It supports completion,
  hover, signature help, go to definition, references, rename, structure
  checks and snippets with fields to fill in.
- **Compiler:** [STruC++](https://github.com/Autonomy-Logic/STruCpp) translates
  ST to C++, which is compiled with Visual C++, g++ or Zig against a C ABI
  (`crates/procerion-runtime/abi/procerion_program.h`). Before STruC++, a
  rewrite step (`scripts/st-rewrite.mjs`) handles the IEC 61131-3:2025 forms
  STruC++ does not (classes, namespaces, VAR_CONFIG, SFC in text, unions and
  more) while keeping line numbers. FBD, LD and SFC are generated to ST. An own
  compiler in Rust can later replace STruC++ behind the same ABI.
- **Process isolation:** STruC++ is GPL-3.0 with a runtime library exception
  and runs as a separate tool; its output is linked with the exception's
  runtime headers.

## Build pipeline

Project validation → target capability check → generation of ST from FBD/LD/SFC
and configuration (alarms, recipes, data sources) → rewrite → STruC++ → C++
compiler → program package (`program.prcpkg`) with a symbol table.

The package carries the compiled program and, when used, files for the bus
layout, I/O sources, KNX gateway, HMI on the PLC, PLC services, black box,
alarms, recipes, symbol configuration and data sources. The runtime checks the
whole package before it replaces the running program and keeps the old program
if anything is wrong.

The last build is remembered per project file and device (keyed on the SHA-256
of the package), so Watch works without building again.

## Online functions

- **Watch** reads or subscribes (`runtime.subscribe`, gapless sequence numbers)
  and shows values with their age.
- **Force** is a separate privileged action with confirmation, a list of active
  forces, a warning on disconnect and an audit log in `.studio/audit/`.
- **Scope** records in the runtime, task-synchronous; see [SCOPE.md](SCOPE.md).
- Breakpoints and stepping (DAP) are not implemented. Stopping a task can
  affect the process, so breakpoints will be refused on physical I/O unless a
  target profile has a documented policy.

## The runtime

The runtime separates the scan (typed state, tasks, deadlines) from the I/O
adapters, clock, watchdog and storage. Scan: read inputs → run tasks → write
outputs. No unbounded allocation, network or plugin calls in the time-critical
loop; a control thread outside the loop handles deploy, diagnostics and
policy. Rust's memory safety is not a guarantee of deterministic timing or
functional safety: WCET, jitter, overruns, priorities and the watchdog are
measured on the target. RETAIN is stored atomically and only when changed.
