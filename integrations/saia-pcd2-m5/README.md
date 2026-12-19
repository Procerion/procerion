# SAIA Burgess PCD2.M5

Proposed package ID: `org.procerion.saia-pcd2-m5`. Status: planned, no driver code. The
Norwegian original is [README.nb.md](README.nb.md).

The lab target is the PCD2.M5 family; the full model code, firmware and mounted modules are
still open.

First adapter goal: identity, status and reading one known point. The S-Bus transport is chosen
from the model and the interface actually configured. Components can be shared with the PCD1,
but capabilities and test evidence stay model-specific.

GUI needs: CPU identity, connection, module and I/O setup, media and symbol mapping, data types
and diagnostics. No program download, ST/FBD compiling, forcing or debugging is implemented.

The first lab report is to link the full CPU code and firmware to the right manual, name the
existing PG5 project and tool version and compare a known read point. Expansion modules and
addressing must be recorded before the rack and channel model is fixed.

See [protocols](PROTOKOLLER.md).
