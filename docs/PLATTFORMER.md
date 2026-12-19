# Target platforms and capabilities

Norsk: [PLATTFORMER.nb.md](PLATTFORMER.nb.md).

Vendor documentation describes the vendors' products; it does not prove that
Procerion can program them. Support is claimed per model and firmware, with a
test date and repeatable tests.

## Procerion Runtime

| Platform | Status |
|---|---|
| Windows x64 PC | Runs, used by Studio's Simulate button and the tests. Simulated I/O and network I/O (Modbus, BACnet/IP, EtherNet/IP, KNXnet/IP). |
| Linux x64 PC | Runs, same I/O as Windows; EtherCAT and PROFINET drivers need a raw socket (`CAP_NET_RAW`). |
| WAGO PFC200 (ARMv7, e.g. 750-8212) | First hardware target. Cross-built with Zig (`armv7-unknown-linux-gnueabihf`, glibc ≤ 2.28). K-bus through WAGO's device abstraction layer, real-time scan with `SCHED_FIFO`, RUN/STOP switch, choice in the web-based management as the custom runtime. |
| Phoenix Contact PLCnext (e.g. AXC F 2152) | Planned. Phoenix Contact documents other runtimes as apps through its ANSI-C interface. |
| Raspberry Pi and other ARM Linux boards | Planned with the release packages (network I/O only). |

### WAGO PFC200

The second generation (for example 750-8212) has one Cortex-A8 core at 1 GHz,
512 MB RAM, 4 GB flash and real-time Linux with PREEMPT_RT. WAGO documents
K-bus access from own applications through ADI/DAL when CODESYS is stopped (only
one bus master). The bindings in `crates/wago-dal` are declared from public
documentation and loaded with `dlopen`; no WAGO header is copied.

Measured on a 750-8212 (firmware 26): 1 ms cycle without overruns, most scans
within 50 µs of their deadline, a tail of up to 0.7 ms from threads with a
higher priority (K-bus, CODESYS, Ethernet). See
[PROCERION-RUNTIME.md](PROCERION-RUNTIME.md).

## OpenPLC

OpenPLC is supported as an alternative runtime through `plugins/openplc`
(build, upload, start/stop, Watch, force). It is never modified, and Studio
does not distribute it. Programs for OpenPLC are compiled with STruC++ 0.7.0,
so some newer language forms are refused for that target with an
explanation.

## Other controllers

Controllers that do not run a Procerion program can be reached through
extensions: a device adapter for reading points (and later writing), a tool
for administration, and later a compiler adapter where the platform allows it.
See [INTEGRASJONER.md](INTEGRASJONER.md).

## Capability model

A target profile holds at least vendor, model ID, hardware revision, firmware
range, transport, authentication, byte order, memory limits and the status of:
identify, read, subscribe, write, compile, deploy, start/stop, watch, force,
breakpoints, step, retain, rollback and runtime replacement.

The status is "implemented and tested", "planned", "unknown" or "not
supported", with a test date and a link to the evidence. There is no single
boolean `supports_plc`, and a family does not inherit promises from one model.
Studio hides or disables actions with an explanation; the host enforces the
same check.
