# The OpenPLC adapter

OpenPLC v4 is the alternative runtime for Procerion. Procerion never changes OpenPLC; it talks to an
unmodified OpenPLC runtime through an adapter of its own, `plugins/openplc` (`procerion-openplc`, package
`org.procerion.openplc`). The adapter is built and installed with `scripts/build-openplc.ps1`, which also
removes older adapter executables from the package folder.

## What it does

| Area | State |
|---|---|
| Connection | HTTPS to the OpenPLC REST API (`https://<host>:8443`), version check before login, login, first-time setup of the admin user |
| Control | Status, start and stop; the status is read back after start/stop, an HTTP 200 alone does not count as success |
| Build | The `openplc-v4` toolchain: the packaged build script (`build-openplc-test.ps1` with `compile-openplc.mjs`) compiles ST with STruC++ 0.7.0 in a separate process on a worker thread, so the adapter keeps answering. One build at a time. The script's stages and messages are translated in the adapter. |
| Deploy | `runtime.prepare`, `runtime.commit` and `runtime.operation` on top of OpenPLC's upload and compilation on the runtime. One deployment at a time; nothing is retried. |
| Watch | OpenPLC's debug commands (Socket.IO / Engine.IO v4) over a persistent, verified WebSocket: reading primitive variables |
| Subscription | `runtime.subscribe`: the adapter samples between requests (at least 50 ms, at most 8 subscriptions) with the shared `Sampler` from `plc-runtime-client` |
| Force | `runtime.write` with the modes force and release, one variable at a time. Plain write is not supported by OpenPLC. |
| HMI gateway | Works against OpenPLC through the adapter, as against the Procerion Runtime |
| Not available | Strings in Watch, scope and black box, notes, fieldbus devices (`fieldbus.json`, bus scan), updates, breakpoints and stepping |

OpenPLC drives its own I/O; the package declares `runtime_io = ["modbus"]`. Studio checks the build target:
what needs STruC++ 0.8.1 or the rewrite before STruC++ (classes, `REF()` of blocks, interface variables,
properties in interfaces, unions, libraries built for 0.8.1) stops an OpenPLC build with a message that it
needs the Procerion Runtime. See [IEC61131-3.md](IEC61131-3.md).

The OpenPLC debug documentation (`DEBUG_PROTOCOL.md`) is wrong about command 0x42; the C source is what
counts.

## Connecting

Install the adapter with `scripts/build-openplc.ps1`. Create a runtime instance and a user in OpenPLC
separately, or let Studio create the first admin user. Choose `https://<host>:8443` and add a trusted PEM CA
certificate if needed (it is stored in the project's connection profile). The certificate chain and the host
name are validated; there is no "ignore TLS errors" switch. A self-signed certificate must be issued for the
name in use.

The password is never a command-line argument; it comes from the dialog, an environment variable or the key
ring.

## Local test server

`procerion-api-fixture` is our own synthetic HTTP server, bound to loopback only. It imitates the API
endpoints and a STOPPED/RUNNING state. It runs no ST, no scan loop and no I/O, and it is not an OpenPLC
distribution. The version `v4.3.1-fixture` and `procerionTestServer=true` mark this clearly in Studio.

```powershell
.\scripts\start-openplc-test.ps1
```

The script builds the adapter and the fixture, installs the adapter in the package's `bin` folder and runs the
test server in the terminal (port 18080, `-Port` to change). Start Studio from another terminal:

```powershell
cargo run --locked --manifest-path crates/studio/Cargo.toml -- --open-runtime org.procerion.openplc --runtime-endpoint http://127.0.0.1:18080 --runtime-user test --allow-loopback-http
```

Type the test password `test` and choose Connect. The arguments only choose the view and the connection
options; they log in or start nothing by themselves. test/test is only for this local fixture.

## Process boundary and errors

JSON-RPC 2.0 over stdio with Content-Length in UTF-8 bytes, API major 1 and initialisation (see
[PLUGIN-API.md](PLUGIN-API.md)). At most 1 MiB per message, 8 KiB of header, bounded queues and a process
deadline. On a time-out or an error the adapter process is ended; Studio keeps text and layout. Secrets go
through the pipe, never in process arguments. No protocol messages or HTTP bodies are logged.

Studio's worker does network and process work outside the render thread. Start/stop is never retried
automatically, and HTTP redirects are not followed. If an answer is lost, the action may already have been
carried out; connect and read the status before trying again. A broken Studio connection does not stop the
runtime.

HTTP without TLS needs an explicit choice and is allowed only for loopback addresses. Connections do not use
the system proxy. HTTP answers are limited in size. Error texts never repeat passwords, tokens or raw server
bodies. An invalid or expired token needs a new login. Passwords and tokens are only in memory.

The catalog accepts relative executable paths inside the package's canonical root and chooses the binary per
operating system. The binary is started only on an explicit Connect, without a shell. This is a local trust
boundary, not an OS sandbox or signature check.

## Licence boundary

The adapter, the protocol host and the fixture are our own code under Procerion's licence ([LICENSING.md](../LICENSING.md)). No OpenPLC
source, editor, runtime binary or GPL library is copied in. Checked 28 October 2026: the upstream runtime is
MIT, while editor v4 is GPLv3; they are separate components. Before any bundling of a runtime, compiler or
standard library, the exact revision and all of the distribution's dependencies must be reviewed.

## Verification

- Integration tests start the real adapter binary as a child process and a local HTTP fixture: handshake,
  version, login, status, start/stop, deploy, wrong password, and that a failed new login drops the old
  session. Frame limits, UTF-8 and address rules are tested separately.
- Against a real OpenPLC v4.3.1 on Windows: TLS, first-time setup, build, upload, start/stop, Watch,
  subscription and force have passed lab tests.
- `the_build_scripts_lines_have_catalog_rows` checks that every message of the build script has a
  translation row.

## Upstream sources

- [Runtime licence](https://github.com/Autonomy-Logic/openplc-runtime/blob/main/LICENSE)
- [Editor licence](https://github.com/Autonomy-Logic/openplc-editor/blob/development/LICENSE)
- [Runtime README and program format](https://github.com/Autonomy-Logic/openplc-runtime/blob/main/README.md)
- [REST API](https://github.com/Autonomy-Logic/openplc-runtime/blob/main/docs/API.md)
- [GNU on separate programs](https://www.gnu.org/licenses/gpl-faq.en.html#MereAggregation)
