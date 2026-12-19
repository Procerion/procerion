# Technology sources

The libraries, tools and specifications Procerion builds on, and the candidates that were
looked at. The Norwegian original (checked 27 October 2026) is [KILDER.nb.md](KILDER.nb.md).
Vendor sources and what they support are listed in [PLATTFORMER.md](PLATTFORMER.md).

## In use

- [egui](https://docs.rs/egui/latest/egui/) and [eframe](https://docs.rs/eframe/latest/eframe/):
  the native GUI of Studio, Visu and the panel programs (0.31.1).
- [egui_dock](https://docs.rs/egui_dock/latest/egui_dock/): the dockable panes of Studio.
- [STruC++](https://github.com/Autonomy-Logic/STruCpp): the IEC 61131-3 ST compiler (to C++)
  used for the Procerion Runtime (0.8.1) and OpenPLC builds (0.7.0), and for the analysis in
  the language service.
- [OpenPLC Runtime v4](https://github.com/Autonomy-Logic/openplc-runtime): the alternative runtime,
  used unchanged through its adapter.
- [Zig](https://ziglang.org/) and [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild):
  cross-compiling the runtime and the programs for ARM (WAGO PFC200) from Windows.
- [IEC 61131-3:2025](https://webstore.iec.ch/en/publication/68533): the language standard; see
  [IEC61131-3.md](IEC61131-3.md) for what is supported.
- [PLCopen TC6 XML](https://plcopen.org/technical-activities/xml-exchange): exchange of ST, FBD,
  LD and SFC.
- [Model Context Protocol](https://modelcontextprotocol.io/): the `procerion-mcp` server.

## Candidates looked at

- [IronPLC](https://github.com/ironplc/ironplc): compiler and VM candidate, with early debug
  support ([debugging](https://www.ironplc.com/reference/editor/debugging.html)).
- [RuSTy](https://github.com/PLC-lang/rusty): ST compiler on LLVM.
- [LSP 3.17](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/)
  and the [Debug Adapter Protocol](https://microsoft.github.io/debug-adapter-protocol/): the
  language service and the runtime plugins use their own JSON protocols today
  ([PLUGIN-API.md](PLUGIN-API.md)).

An own Rust compiler against the same C ABI is planned for later
([PROCERION-RUNTIME.md](PROCERION-RUNTIME.md)).
