# OpenPLC

Package ID: `org.procerion.openplc`. OpenPLC Runtime v4 is Procerion's alternative runtime,
used unchanged. The Norwegian original (28 October – 1 November 2026, from before build and
deploy existed) is [README.nb.md](README.nb.md).

The adapter is in [plugins/openplc](../../plugins/openplc), the plugin host in
[crates/runtime](../../crates/runtime), and the package in
[packages/org.procerion.openplc](../../packages/org.procerion.openplc). How it works today is
described in [docs/OPENPLC.md](../../docs/OPENPLC.md):

- connection over HTTPS with login (password from an environment variable or the key ring),
  status, start and stop;
- build of ST, FBD and Ladder with STruC++ 0.7.0 (`openplc-v4` build chain), upload of the
  program package, and runtime Modbus I/O in the build;
- Watch over the debug socket, subscriptions and force (write is not supported by OpenPLC).

The adapter is distributed apart from the runtime and Studio; OpenPLC itself is installed
separately. See the [protocol note](PROTOKOLLER.md).

Lab, 1 November 2026: OpenPLC v4.3.1 ran a blink program with OpenPLC's `modbus_master` plugin
against a WAGO 750-362; see [examples/openplc/wago-blink](../../examples/openplc/wago-blink/README.md).
Later lab tests (5 November 2026) passed a physical input through ST, FBD and Ladder to an
output, see [wago-acceptance](../../examples/openplc/wago-acceptance/README.md).
