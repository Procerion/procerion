# Procerion Runtime

Norsk: [PROCERION-RUNTIME.nb.md](PROCERION-RUNTIME.nb.md).

The code is in `crates/procerion-runtime`, the adapter in `plugins/procerion`.
Studio builds, uploads and monitors programs. The architecture is in
[PLS-PROSESSER.md](PLS-PROSESSER.md), the signal bus in
[SIGNALBUSS.md](SIGNALBUSS.md).

## Execution engine: STruC++ now, an own compiler later

The runtime runs ST programs that STruC++ has translated to C++. Procerion's
own ST compiler in Rust will be developed later against **the same program
interface** and take over when it covers enough of ST. The scan loop, the
process image, the bus and the plugin API only see the interface and need no
change when the compiler is replaced.

Alternatives considered: IronPLC could not yet run programs; RuSTy needs LLVM
and has LGPL/GPL licences.

## The program interface

A compiled program is a shared library (`program.dll` / `libprogram.so`) that
exports the C functions in
[`abi/procerion_program.h`](../crates/procerion-runtime/abi/procerion_program.h)
(MIT, ABI version 1):

| Function | What |
|---|---|
| `procerion_program_abi` | Must return 1. The runtime refuses other versions. |
| `procerion_program_identity` | The build's identity. Must match the variable table. |
| `procerion_task_count`, `_info`, `_run` | The tasks with name and interval. Run one task. |
| `procerion_threaded`, `procerion_task_priority`, `_run_at`, `_located` | Optional (v0.18.0): built for several threads, the task's priority, run with TIME() set, the task's located variables. |
| `procerion_event_tasks` | Optional (v0.20.0): `TASK=VARIABLE;` for each task declared with `SINGLE := VARIABLE`. The tool chain reads the TASK declarations (STruC++ accepts SINGLE but does not use it) and checks against the variable table that the variable exists and is a BOOL. |
| `procerion_bus_task` | Optional (v0.19.0): the name of the bus-cycle task. The tool chain adds it when the source has the line `// procerion:bus_task NAME` (Studio writes it before CONFIGURATION). |
| `procerion_located_count`, `_info` | Variables with `AT %I…/%Q…/%M…`, with a pointer to their storage. |
| `procerion_variable_read`, `_write` | Read and write a variable by (table, element) in the variable table. |
| `procerion_take_fault` | Optional (v0.38.0): the message of a C++ exception caught in a task. |
| `procerion_sync_threads` | Optional (v0.32.0): the number of task threads, for the mutex and semaphore library. |

Without several threads all calls come from the scan thread; with one thread
per task each task is only called from its own thread (see below). For
STruC++ the library is made from the generated sources plus
[`abi/strucpp_glue.cpp`](../crates/procerion-runtime/abi/strucpp_glue.cpp) and
[`abi/procerion_std.hpp`](../crates/procerion-runtime/abi/procerion_std.hpp),
and the variable table is STruC++'s `debug-map.json`.

**Licence.** STruC++ is GPL-3.0, but is used only as a build tool in its own
process. The runtime headers that end up in the program carry the STruC++
Runtime Library Exception, so the program library can have any licence. The
glue code and the headers in `abi/` are under MIT or Apache-2.0, like the runtime
(see [LICENSING.md](../LICENSING.md)), and none of them link against STruC++. Zig (MIT)
is the build tool for Linux targets. libc++ and libunwind, which Zig links
statically into the program library, are Apache-2.0 with the LLVM exception,
which asks nothing when distributing finished binaries. rcgen
(MIT/Apache-2.0) makes the TLS certificates.

## Building a program

`toolchain::Toolchain::build` does this:

1. `node scripts/compile-openplc.mjs` with STruC++ makes C++ and
   `debug-map.json`, with the same task and configuration set-up as for
   OpenPLC. Before STruC++, `scripts/st-rewrite.mjs` rewrites the
   IEC 61131-3:2025 forms STruC++ does not handle, keeping line numbers (see
   [IEC61131-3.md](IEC61131-3.md)), and `src/std_calls.rs` rewrites named
   arguments of the date and time functions.
2. The interface header, the standard functions header and the glue code are
   added.
3. A C++ compiler makes the library:
   - **Windows:** `zig c++` (Zig 0.17.1) with the target
     `x86_64-windows-gnu` (runtime v0.69.0, adapter 0.10.0). The library
     exports only C functions, so the runtime loads it like any DLL. Visual
     C++ is used only when `PROCERION_VCVARS` names its `vcvars64.bat`
     (`cl /std:c++17 /O2 /EHsc /LD /utf-8`): it is not GPL-compatible, and
     whether the STruC++ Runtime Library Exception covers a program built
     with it is for your own counsel to judge before you pass it on (see
     [LICENSING.md](../LICENSING.md)). The MSYS
     g++ in an OpenPLC installation gives DLLs that depend on `msys-2.0.dll`
     and is not used.
   - **Linux on the machine itself:** `g++ -std=c++17 -O2 -shared -fPIC`
     (`PROCERION_CXX`).
   - **PFC200 and other Linux targets from Windows:** `zig c++` (Zig 0.17.1,
     MIT) with the target `arm-linux-gnueabihf.2.28` and ARMv7-A with
     VFPv3/NEON. libc++ is linked statically, so the library needs only glibc
     2.16 or newer on the device. See "WAGO PFC200".

## The scan loop

Each scan, on a fixed cycle with absolute deadlines:

1. The I/O adapter fills the input area of the process image.
2. Bus groups the runtime reads are copied into the program variables,
   together with quality, age and generation when bound.
3. Tasks due in this scan: inputs and markers are copied to the program's
   located variables, the task runs, and outputs and markers are copied back.
4. The I/O adapter gets the output area.
5. Groups the runtime owns are published when a value has changed or the
   period has passed.

The base cycle is the shortest task interval (or `cycle_ms`), and each task
runs every n-th scan according to its interval. A scan that exceeds the cycle
counts as an overrun, and the next starts at once. Status: number of scans,
overruns, last and longest scan time, largest delay at start (jitter), and each
task with the interval the program asks for and how often it runs (`tasks`:
`interval_ns`, `every`). `cycle_ns` is the base cycle, not the task's interval.
**TIME()** (v0.18.0): the task gets the time since the program was loaded, set
when it is released (`procerion_task_run_at`), so TON, TOF and TP work.

### One thread per task (v0.18.0)

A program with several tasks, built with `STRUCPP_THREADED` (all builds from
v0.18.0: one lock per global variable, TIME() per thread), gets one thread per
task, as in CODESYS:

- Each thread waits for its own deadline with its own interval. On Linux it
  gets `SCHED_FIFO` `realtime_priority` minus the task's `PRIORITY` (0 is the
  most urgent; 55 and P0/P5 give 55/50), so a fast task interrupts a slow one
  also on a single core.
- **The bus-cycle task** is the one Studio has chosen (v0.19.0,
  `procerion_bus_task`), otherwise the one with the shortest interval (then the
  most urgent, then the first), as when CODESYS has not been given one. It
  reads the inputs and the bus before its run, writes the outputs and the bus
  after, and answers reads and writes (Watch, force, HMI).
- The process image is shared under a short lock. Before a run the task takes
  the inputs and markers for its own located variables and the globals
  (`VAR_GLOBAL … AT`); after the run it puts back its outputs, and only the
  markers and globals it has changed, so two tasks do not overwrite each
  other. The program runs without the runtime's lock.
- **Priority inheritance** (v0.19.0): on Linux the lock is a pthread mutex with
  `PTHREAD_PRIO_INHERIT`. A slow task that holds it while a fast one waits runs
  with the fast one's priority until it lets go, so a task with a priority in
  between cannot hold the fast one back. STruC++'s locks per global variable
  are plain `std::mutex` and held only during one access.
- Status: `threads` (1 = one scan thread), `bus_task`, and per task
  `period_ns`, `priority`, `runs`, `overruns`, `last_ns`, `max_ns`,
  `max_jitter_ns`, `recent_max_ns` and `watchdog_ns`. The overall figures
  (`scans`, `max_ns` …) are the bus-cycle task's.
- The watchdog works per task, with the limit `watchdog_ms` or ten of the
  task's intervals (at least 100 ms). A task that hangs is set to normal
  priority; overload stops all tasks and switches the outputs off.
- **Task kinds** (v0.20.0), as in CODESYS:
  - *Cyclic* – `TASK T(INTERVAL := T#10ms, PRIORITY := 0);`
  - *Event* – `TASK T(SINGLE := Main_1.Start, PRIORITY := 2);` runs once on
    each rising edge of the BOOL variable (a global or `Instance.Variable`).
    The thread looks at the variable every millisecond under the short lock.
  - *Freewheeling* – `TASK T(PRIORITY := 20);` (neither INTERVAL nor SINGLE)
    runs again as soon as the previous run is done, after a 1 ms pause. Give it
    a low priority (a high number).
  - Event and freewheeling tasks have `period_ns` 0 in the status, no overload
    watchdog (they have no deadline) and a watchdog of 1 s per run when
    `watchdog_ms` is not set. The bus-cycle task is never an event task;
    without cyclic tasks it is the first freewheeling task.
  - A program with one event or freewheeling task also runs with its own
    thread per task.

A program with one task, or an older build, runs on one scan thread as before.

`cycle_ms` locks the base cycle also when a new program is uploaded; without
it the base cycle follows the program, so a new interval from Studio's task
configuration takes effect at the next upload. On Linux the scan thread can ask
for `SCHED_FIFO` (`realtime_priority`). Memory is then locked with `mlockall`,
and the status shows `SCHED_FIFO 40, memory locked`. The scan thread waits with
`clock_nanosleep` for an absolute deadline on `CLOCK_MONOTONIC`.

Timing figures in the status, where the first scan after a start is left out
because it touches the newly loaded program for the first time:

- `max_ns` and `max_jitter_ns`: the longest scan time and the largest delay
  since start.
- `recent_max_ns` and `recent_jitter_ns`: the same for the last 10–20 seconds.
- `jitter_below_us` and `jitter_counts`: the number of scans that started less
  than 10, 20, 50, 100, 200, 500 and 1000 µs late, and last the rest.

The scan copies only the part of the input and output areas the program's
located variables use, not the whole 64 KB image.

### Watchdog

With `SCHED_FIFO` a program that hangs in a loop, or never pauses between
scans, can starve everything with a lower priority: network, SSH and the rest
of the system. On the WAGO PFC200 the kernel's safeguard is switched off
(`sched_rt_runtime_us = -1`), so the runtime has its own watchdog. The limit is
`watchdog_ms` in the configuration, ten cycles by default, but at least
100 ms.

The watchdog reacts in these ways:

- **A scan runs longer than the limit.** The watchdog thread, one priority
  above the scan thread, first switches the outputs off through the I/O
  adapter (`IoAdapter::emergency_off`; the adapter then writes no outputs until
  the loop is started again). Then it moves the scan thread to normal priority
  with nice 19, so network and SSH get CPU time again. The thread cannot be
  stopped safely, so the runtime must be restarted. Start, stop, read and
  upload are refused while the scan hangs.
- **Scans exceed the cycle without a pause for longer than the limit.** The
  scan thread switches the outputs off and stops itself. The program can then
  be read, started or replaced.
- **Faults in the program code (v0.38.0).** An array index out of bounds or a
  method call through an interface that is `NULL` throws a C++ exception in
  the program. The glue code catches it in the task functions, ends the task
  there and gives the message through `procerion_take_fault`. The scan loop
  (or task thread) then writes zeros to the outputs instead of the image and
  stops all tasks: `program fault in task MAINTASK: Array index out of
  bounds.` From v0.39.0 the rewrite before STruC++ turns `a / b`, `a MOD b`,
  `DIV(a, b)` and `MOD(a, b)` in program bodies into `PROCERION_DIV` /
  `PROCERION_MOD`: integer division by zero throws and stops the program the
  same way ("Integer division by zero"), `MOD` by zero gives 0 as the standard
  says, the smallest negative value divided by −1 is negated without a trap,
  and REAL MOD is `fmod`. A divisor that is a number other than 0, and
  declarations (array bounds, initial values), are not rewritten.

In all cases the state becomes `ERROR`, and the reason is shown in the status
(`fault`) and on the terminal. It is also written to `programs/halted.txt`.
After a restart the program is not started automatically until it is started
from Studio or a new program is uploaded. Both delete the file.

With the K-bus the bus cycles also stop when the scan hangs, and the modules
keep their last outputs. The DAL watchdog (set to the same limit and triggered
every scan) does not switch them off on a 750-8212: it only reports an event
(`CommonEvent_WatchdogTriggered`). That is why the runtime's watchdog thread
switches the outputs off (v0.3.6). The scan thread holds the bus only while
reading and writing, so the watchdog thread gets it; if the scan hangs inside
the bus call itself, it gives up after 50 ms and says so in `fault`. If the
whole runtime process dies, nothing switches the outputs off (not tested).

Test programs: `examples/st/WatchdogTest.st` (`Mode` 1 gives a scan that hangs,
2 gives overload), and `examples/st/KbusWatchdogTest.st` for the K-bus.

## I/O

`io::IoAdapter` has two calls: fill the inputs, take the outputs. The adapter
is also told when the scan loop starts (with the watchdog limit) and stops,
and it counts errors (`io_errors` in the status).

- **Simulated** (`"io": {"kind": "simulated"}`): I/O in memory. It never
  waits: when the handle is busy, the previous inputs are used.
- **K-bus** (`"io": {"kind": "kbus"}`, `kbus::KbusIo`): WAGO PFC200 through the
  controller's DAL (`libdal.so`), with the crate `wago-dal`. See "K-bus" under
  PFC200.
- **Modbus TCP coupler 750-362** (v0.5.0, `modbus_io::ModbusIo`):
  `"io": {"kind": "modbus", "address": "192.168.10.225:502", "unit": 1,
  "cycle_ms": 10, "timeout_ms": 200, "watchdog_ms": 500}` (only `address` is
  required). The process image is the coupler's own, laid out like the K-bus:
  word modules (analogue and complex) first in slot order, then digital bits
  packed. Register n is `%IWn`/`%QWn` (low byte first), so the module libraries
  work unchanged. An I/O thread of its own writes the outputs (FC16 from
  register 0) and reads the inputs (FC04 from register 0) every `cycle_ms`; the
  scan never waits for the network. The sizes are read from the coupler
  (0x1022–0x1025, one register per request). On a break the inputs keep their
  last value, the error is counted in `io_errors` (the first is logged) and the
  thread reconnects (100 ms → 2 s).
  **Timeouts** (v0.24.1): when the answer does not come within `timeout_ms`,
  the exchange is tried once more on the same connection. A late answer to the
  first request is skipped by its transaction number. If the coupler answers
  then, there is no error. Only a second timeout, or another error, is counted
  and gives a new connection. The log says "no answer within 200 ms".
  **Watchdog:** the coupler's Modbus watchdog (750-362 manual,
  0x1000–0x100A) is stopped, set to `watchdog_ms` with only FC16 in the mask
  (0x1001 = 0x8000) and started with a new value in 0x1003 (the previous value
  is read first; it must change). If the runtime or the network dies, the
  coupler switches all outputs off by itself; in "Standard" mode process data is
  then refused with exception 4 until the watchdog is started again, also for
  other masters. The runtime starts it again at the next write, and stops it
  (0x1008 = 0xAA55) after writing zeros when it ends. `watchdog_ms: 0` leaves
  the watchdog alone.
  **Lab test:** runtime on a PC against a 750-362: 7 input and 1 output words,
  `io_errors` 0, the outputs in slot 3 blinked, `%IW0` = 3 (750-466) and
  `%IW6` = the digital inputs. After `kill` of the runtime the watchdog expired
  after about 0.5 s and process data was refused; the next start stopped it
  again. With a 753-646 KNX module instead of the third 750-466 the coupler
  reported 192 word bits out / 256 in, and the runtime "17 input and 13 output
  words".
- **The coupler's module list (v0.7.0):** at each connection the runtime reads
  the module list (0x2030–0x2033) and the sizes (0x1022–0x1025) and reports them
  in the status (plugin API v1.11): in `io` when the coupler is the own I/O, in
  `remote_io` for couplers alongside. If the coupler does not answer the module
  list, it still runs (the log says so). Lab test: a 750-8212 with K-bus and a
  750-362 in its own area, all ten modules reported.
- **Several I/O sources (v0.6.0, `remote_io`):** the runtime's own source
  (simulated or K-bus) has the image from byte 0, and each coupler its own part:
  `input_offset`/`output_offset` in bytes, so register n on a coupler with 1000
  becomes `%IW(500 + n)`. The couplers come from the program package
  (`io.json` or `fieldbus.json`, sent by Studio at deploy) or, when the package
  has none, from `remote_io` in the configuration:
  `{"format": 1, "remote": [{"kind": "modbus", "address":
  "192.168.10.225:502", "unit": 1, "watchdog_ms": 500, "input_offset": 1000,
  "output_offset": 1000}]}`. The offsets must be above 0 and grow from coupler
  to coupler; a coupler owns the image up to the next one. A deploy replaces
  the couplers together with the program while the loop stands still (the old
  ones write zeros and stop the watchdog), and only when they have changed; an
  empty list closes them. At start-up the stored program's file is used. `io`
  with `"kind": "modbus"` (the coupler as the own source from byte 0) works as
  before. Lab test: a 750-8212 with K-bus and a 750-362 at the same time,
  program cross-compiled with `io.json` and uploaded through the adapter: DO1 in
  slot 3 of the coupler switched on from `%QX1024.0`, the 750-466 read at
  `%IW500`, K-bus `%IW0` read at the same time; a program with an empty list let
  the coupler go and the output went off.
- **Addresses (v0.5.0):** the number in `%IW`/`%QW`/`%MW`, `%ID`, `%IL` counts
  units of the width, as in IEC 61131-3 and CODESYS: `%IW6` = `%IB12`, `%MD2` =
  `%MB8` (`program::Located::offset`). Before v0.5.0 the number was used as a
  byte address. Bit and byte addresses are unchanged.
- PLCnext Axioline (the "host buffer") will come as its own adapter.

## Configuration

The file is set up once per runtime. Programs come from Studio (see
"Deploy"); `program` is for tests and development without Studio. Relative
paths count from the file's folder.

```json
{
  "programs_dir": "programs",
  "control": { "listen": "0.0.0.0:7400", "tls": { "certificate": "tls/server.pem", "key": "tls/server.key" } },
  "cycle_ms": 10,
  "io": { "kind": "simulated" },
  "realtime_priority": 80,
  "bus": {
    "dir": "bus",
    "layout": "bus.json",
    "bindings": [
      { "group": "Tank", "signal": "Level", "variable": "MainInstance.Level" },
      { "group": "Plant", "signal": "Doubled", "variable": "MainInstance.Doubled" }
    ],
    "status": [
      { "group": "Tank", "quality": "MainInstance.TankQuality", "age_ms": "MainInstance.TankAge" }
    ]
  }
}
```

A binding connects one scalar bus signal to a program variable of the same IEC
type. The direction follows the group's owner: groups owned by `runtime` are
published, all others are read. STRING and arrays cannot be bound yet. Status
variables must be integers: quality 0 init, 1 good, 2 bad, 3 stale.

```
procerion-runtime --config runtime.json [--scans N [--read PATH,PATH...]]
```

`--read` writes the values of the given variables after the last scan, as JSON
together with the status (numbers for integers and BOOL, otherwise the bytes).
Used for lab tests without Studio.

### RETAIN and PERSISTENT (v0.21.0)

`VAR RETAIN`, `VAR PERSISTENT`, `VAR RETAIN PERSISTENT` and `VAR_GLOBAL
RETAIN` keep their values over restarts, power failures, updates of the
runtime and new uploads. STruC++ merges PERSISTENT with RETAIN and marks the
variables in the variable table (`"retain": true`, inherited into a `VAR
RETAIN` instance of a function block; `NON_RETAIN` takes a member out). The
runtime:

- writes the values back before the program runs for the first time after
  start-up;
- carries them over from the old program at an upload, for each variable with
  the same path and type (a changed type starts at its initial value, and the
  log says which). So RETAIN behaves like PERSISTENT in CODESYS: the values
  survive a changed program too;
- stores them in `retain.json` (in `programs_dir`), written to a temporary file
  and renamed, so a power failure while writing leaves the previous values.

Each write wears the controller's NAND flash, so the file is only written when
a value has changed, at most once per `interval_ms`, and at stop, upload,
update and SIGTERM/Ctrl+C (the runtime then stops the program with the outputs
off, saves and ends). A power failure loses at most the last interval.

```json
"retain": { "enabled": true, "path": "/media/sd/procerion", "interval_ms": 10000 }
```

- `enabled: false` switches RETAIN off: nothing is written or read.
- `path`: a folder (the file is then called `retain.json`) or a file, for
  example on an SD card or USB stick instead of the internal flash.
- `interval_ms`: the shortest time between two writes while the program runs
  (default 10 000, at least 1 000); `0` writes only at stop, upload, update and
  shutdown.

"Reset RETAIN" (v0.59.0, plugin API v1.30): `runtime.retain.reset` (only a
user's login, not the HMI gateway's) is accepted only while the program is
stopped. The runtime loads the installed program again from a fresh copy of
the library (`reset-<ms>-<name>` in the program folder; a library loaded again
under the same name keeps its variables), so all variables get their initial
values, RETAIN and PERSISTENT too, deletes `retain.json` and leaves the program
stopped. The answer is `{retained}` (the number of RETAIN/PERSISTENT
variables). Studio: "Reset RETAIN …" in the Runtime card, with confirmation.

Later: WAGO's battery-free retain memory on the PFC200 (no wear).

**Lab check** (tested on a PC with STruC++ in `tests/retain.rs`, not yet on a
PFC200):

1. Update the PFC to the runtime from Studio.
2. Put `VAR_GLOBAL RETAIN Counter : DINT; END_VAR` in a GVL and `Counter :=
   Counter + 1;` in Main. Build, upload and follow `Counter` in Watch.
3. The counter should continue where it was after each of these:
   - Stop and Start from Studio;
   - a new upload with a small change in the code;
   - "none" → CODESYS → "none" in the web-based management (the init script
     sends SIGTERM and starts again);
   - a power failure (may lose up to `interval_ms`, default 10 s).
4. `runtime.log`: `retain: N value(s) restored (start)` / `(deploy)`,
   `ending; … saved` at SIGTERM, and status lines only every 5 minutes.
5. Change the type of a RETAIN variable and upload: it starts at its initial
   value, and the log names it.
6. `"retain": {"enabled": false}` in `runtime.json`: no `retain.json`, the
   values are reset at restart. `"path"` to an SD card: the file ends up there.

### Modbus TCP server (v0.22.0)

The process image for SCADA and building management systems. Off without
`modbus_server`:

```json
"modbus_server": { "listen": "0.0.0.0:502", "writable": true, "allow": ["192.168.10.20"] }
```

The addresses follow OpenPLC, so a SCADA set up against OpenPLC reads the same:

| Modbus | Function codes | Process image |
|---|---|---|
| Coils 0–65535 | 1, 5, 15 | `%QX0.0`… (coil = byte × 8 + bit) |
| Discrete inputs 0–65535 | 2 | `%IX0.0`… (read only) |
| Input registers 0–32767 | 4 | `%IW0`… (read only) |
| Holding registers 0–1023 | 3, 6, 16 | `%QW0`–`%QW1023` |
| Holding registers 1024–65535 | 3, 6, 16 | `%MW0`… (`%MD n` = `%MW 2n` and `2n+1`, low word first) |

- The server reads a copy the bus-cycle task updates after the outputs are
  written (the areas the program uses; the rest reads as 0). Writes are queued
  and go into the image when the bus-cycle task next reads the inputs; a read
  right after sees them at once.
- A written `%MW` reaches the program at its next run. A written output the
  program does not assign itself stays and goes out on the I/O; an output the
  program assigns is overwritten by the program (as in OpenPLC).
- Modbus has no login: `writable` is off by default (a write gives exception
  1), `allow` can limit the clients to certain IP addresses, and `unit`
  (optional) answers only one unit ID. `max_connections` (default 8, at most
  16) and `idle_s` (default 60) limit the connections.
- Port 502 needs root on Linux (the runtime runs as root on the PFC). When the
  port is taken, the runtime stops with a message; choose another port.

**Lab check:** tested on a PC with a fake program and with STruC++ (one thread
and a thread per task, `tests/modbus_server.rs`). On a PFC200: switch on
`modbus_server`, read `%IX`/`%QX` and `%IW` with a Modbus tool, write a `%MW` the
program uses and a free `%QX` on an output module, and check `allow` and
`writable: false`.

### Modbus RTU master (v0.23.0)

Slaves on RS-485 (or RS-232) as a remote I/O source of the kind `modbus_rtu` in
`remote_io`, next to the own I/O and the Modbus TCP couplers. The port is
`address`: `/dev/ttyO0` or a USB adapter (`/dev/ttyUSB0`) on Linux, `COM3` on
Windows.

```json
"remote_io": [{
  "kind": "modbus_rtu", "address": "/dev/ttyO0", "input_offset": 3000, "output_offset": 3000,
  "cycle_ms": 100, "timeout_ms": 200,
  "bus": { "baud": 19200, "parity": "even", "stop_bits": 1,
           "slaves": [{ "unit": 1,
                        "read":  [{ "function": 3, "start": 0, "count": 4 }],
                        "write": [{ "function": 16, "start": 10, "count": 2 }] }] }
}]
```

- **Reading and writing:**
  - The read blocks (functions 1, 2, 3, 4) fill the source's input area one
    after the other.
  - The write blocks (5, 6, 15, 16) take the output area one after the other.
  - Bits take one byte per eight. Registers are words, little-endian as in the
    process image.
  - Example: with `input_offset` 3000 the block above is `%IW1500`–`%IW1503`,
    and the write block is `%QW1500`–`%QW1501`.
- **Polling:** a thread of its own asks the slaves every `cycle_ms`, one
  request at a time, with a silence of 3.5 characters before each frame and
  CRC-16. A write block is sent when the outputs have changed, and otherwise
  every second.
- **Errors:** a slave that does not answer is counted in the I/O errors (at
  most one log line a minute) and keeps its last inputs. When the program
  stops, the write blocks get zeros.
- **Limits:** 8 data bits, `parity` `none`/`even` (default)/`odd`, `stop_bits`
  1 or 2, and 1200–115200 baud. At most 32 slaves and 16 blocks per slave.
- **PFC200:** the interface's mode (RS-232 or RS-485), and that it is given to
  the program and not to the Linux console, are set in the web-based
  management. Check the name of the port (`ls -l /dev/serial /dev/ttyO*`).

**Lab check:** tested with a simulated bus (two slaves and one that does not
answer) and against the CRC example in the Modbus specification; the ARM build
compiles the termios part. On a PFC200: one RTU slave (for example an energy
meter or a frequency converter), read registers in Watch, write a register,
pull the cable and see the I/O errors count, stop the program and see the
output go to 0.

### Scope recording (v0.25.0)

Studio can ask the runtime to record up to 16 variables after each run of a
task, in a ring buffer with the task's release time
(`runtime.scope.start/read/stop`, plugin API v1.18). No cycle is lost between
two reads. With one scan thread the recording happens in `Scanner::scan` after
each task, and with a thread per task after `task_out` under the same lock. A
new program ends the recording. From v0.26.0 the recording can be triggered:
the runtime watches for a channel crossing a level, keeps a frame around the
trigger (up to 8 ready to read) and stops after one frame in single mode. See
[SCOPE.md](SCOPE.md).

### Black box (v0.27.0)

With `blackbox.json` in the program package the runtime records the chosen
variables all the time after each run of a task. The frame around a moment is
saved as a file in `blackbox/` next to the configuration: on a trigger, when
the watchdog stops the program, and on request (`runtime.blackbox.*`). Only the
newest are kept, and triggered saves come at most every `min_interval_s`. See
[SCOPE.md](SCOPE.md).

### Events in recordings (v0.28.0)

Write, force and release from `runtime.write` are noted in the scope recording
and in the black box, stamped with the first sample that shows them. The first
overrun in a row is stamped with the last sample before. The events come with
`runtime.scope.read`, in triggered frames and in the saved files (`events`, API
v1.21).

### Uploads and alarms in recordings (v0.29.0)

When a new program has all the channels and the task of a recording, the
recording continues through the upload. The time axis continues, and the
upload is an event (`upload`) at the first sample from the new program. The
black box also continues when `blackbox.json` is the same. Otherwise the scope
recording ends with the event at the last sample, and the black box is started
again. `runtime.scope.note` (API v1.22) takes the HMI gateway's alarms and
stamps them at the newest sample. The gateway's login may use the method.

### Notes from an IDE (v0.31.0)

`runtime.scope.note` also takes `kind: "note"` (API v1.24). With `recording`
and `time_ns` the note is put on that sample in the scope recording and on the
sample closest to the same moment in the black box. The recordings may have
gone through different uploads, so the moment is counted as the time since the
running program started. Without a time the note goes on the newest sample, like
an alarm. A recording that no longer exists gives an error.

### Black box on alarms (v0.30.0)

With `"on_alarm": true` in `blackbox.json` the runtime saves the window around
an alarm when the HMI gateway says it came (`raised` in the note, API v1.23).
The window has `pre` per cent before the alarm, as with the trigger, and the
reason in the file is `alarm: <the note>`, for example `alarm: raised: Tank high
(TANK.HIGH)`. Such saves come at most every `min_interval_s`, and those that
come too close are counted in `suppressed`. When a window is already being
filled, the alarm is in it as a mark. An alarm that clears or is acknowledged
gives only a mark.

### Status page on the PLC (v0.23.0)

```json
"status_page": { "listen": "0.0.0.0:8080", "allow": [], "log_lines": 40 }
```

`http://<PLC>:8080/` (from v0.72.0 `https://` when the control port has TLS)
shows a page that refreshes every 5 seconds, with a light
and a dark theme and room for a phone:

- version, platform and uptime;
- state, program ID and any watchdog fault;
- cycle, I/O and error counters;
- tasks with runs, last and longest time and overruns;
- helper processes (KNX and HMI gateway), bus drivers, I/O buses and the last
  lines of the log. For each bus: name and kind, address, state (online, lost
  or error, with a message) and the number of modules. A bus a driver runs,
  such as EtherCAT, finds its devices itself and reports no module list; it
  shows "—".

`/status.json` gives the same in machine-readable form. The page can only
read: it has only GET, and nothing can be started, stopped or written. It is off
without configuration, and `allow` can limit it to certain IP addresses.

The log is read from the file the runtime's standard error goes to
(`/proc/self/fd/2` on Linux, that is `runtime.log`), so the page writes nothing
to flash.

**Lab check:** switch on `status_page` on the PFC, open the page from a PC and
a phone, stop and start from Studio and see the state change, and check
`allow`.

### PLC services from Studio (v0.24.0, adapter 0.9.6)

The Modbus TCP server, the status page and Modbus RTU lines can be set up in
Studio, in the card "PLC services" under Runtime connection, instead of in
`runtime.json`. When "Set up the PLC services here" is on, the next upload sends
`plc-services.json` in the program package:

```json
{ "format": 1,
  "modbus_server": { "listen": "0.0.0.0:502", "writable": true, "allow": [] },
  "status_page": { "listen": "0.0.0.0:8080", "log_lines": 40, "allow": [] },
  "modbus_rtu": [{ "port": "/dev/ttyO0", "input_offset": 3000, "output_offset": 3000,
                   "cycle_ms": 100, "timeout_ms": 200, "baud": 19200, "parity": "even", "stop_bits": 1,
                   "slaves": [{ "unit": 1, "read": [{ "function": 3, "start": 0, "count": 4 }], "write": [] }] }] }
```

- **When the file exists**, it replaces `modbus_server` and `status_page` from
  `runtime.json`. A service not in the file is off. Without the file
  `runtime.json` applies as before.
- **Change without restart:** the runtime starts, changes or stops the Modbus
  server and the status page at upload and start-up. A service with unchanged
  settings keeps running. The Modbus image always exists, so an upload can
  switch the server on.
- **The RTU lines** become remote I/O sources of the kind `modbus_rtu` in
  addition to the package's couplers (or the configured ones). They are sorted
  by offset and checked.
- **Check before the switch:** the file is checked before the running program
  is touched. An error gives "the old program keeps running".
- **Version:** needs runtime v0.24.0 and adapter 0.9.6, which know the package
  file. Studio says so when the connected runtime is older.
- **The card in Studio** shows where each RTU block lands in the process image
  (for example `%IW1500–%IW1503`, `%IX3000.0–%IX3001.3`), the link to the status
  page and problems (invalid IP address, the same port for server and page,
  offset 0, counts out of range).
- **Changing RTU lines on Windows:** the COM port is exclusive, and at upload
  the new couplers are opened before the old ones are closed. Stop the program
  before uploading a changed RTU line on Windows. On Linux it works.

**Lab check:** set up the services in Studio, upload to a PFC200 and check that
the Modbus server and the status page come up without a restart. Change the
port and upload again, switch them off and upload, and connect an RTU slave.

### Status lines in the log (v0.21.0)

The runtime wrote a status line (about 600 bytes) every 5 seconds, about 10 MB
a day to `runtime.log` on the flash. Now it is set by `status_log_s`: default
300 s, `0` writes none. The status is always available in Studio (Runtime
connection, the task page).

## Standard functions STruC++ lacks (v0.32.1, adapter 0.9.15)

`abi/procerion_std.hpp` is included first in every C++ file when the tool chain
builds a program (MSVC `/FIprocerion_std.hpp`, g++ and Zig `-include
procerion_std.hpp`). STruC++ passes calls to functions it does not know
unchanged through to C++, and there the compiler finds them. Most are generic in
the standard, which C++ templates can be but an ST function in STruC++ cannot.

- **Table 37:** TO_BIG_ENDIAN, TO_LITTLE_ENDIAN, FROM_BIG_ENDIAN and
  FROM_LITTLE_ENDIAN.
- **Table 39:** IS_VALID and IS_VALID_BCD.
- **Table 40:** ASSERT, as a macro. A condition that does not hold is written
  to stderr (the runtime's log) with the expression and the C++ file, once per
  place. The program goes on.
- **Table 23:** TRUNC_SINT … TRUNC_ULINT.
- **Table 35:** ADD_TOD_TIME, ADD_DT_TIME, SUB_DATE_DATE, SUB_TOD_TIME,
  SUB_TOD_TOD, SUB_DT_TIME and SUB_DT_DT.
- **Table 36:** CONCAT_DATE, CONCAT_TOD, CONCAT_DT, SPLIT_DATE, SPLIT_TOD,
  SPLIT_DT and DAY_OF_WEEK (0 = Sunday). Named arguments (`=>` outputs) and
  global outputs are rewritten before STruC++ (`src/std_calls.rs`, v0.34.0).
- Later rounds added BCD conversions, LEN_MAX, partial access (`.%X`, `.%B` …),
  strings ↔ ARRAY OF BYTE, CHAR/WCHAR, USTRING, unions, long time types and
  `UTC_SECONDS()` (seconds since 1970 in UTC as LINT).

The functions do not exist for OpenPLC, which has its own build path. A
variable called `Nan` or `Infinity` becomes `NAN`/`INFINITY` in C++, which are
macros in `<cmath>`; that fails in STruC++ without this header too.

**Tested:**

- `tests/standard_functions.rs` runs a program with all the functions and
  checks the values with MSVC. For example 23:59:59.999 + 1 ms gave the next
  day, and 23:00 + 2 h gave 01:00.
- The help examples DATE_TIME and BYTE_ORDER are value-checked in
  `tests/help_examples.rs`.
- The program builds for linux-arm with Zig.
- `scripts/iec-probes.mjs` includes the header, as the tool chain does.

## Mutex and semaphore (v0.32.0, adapter 0.9.14)

The library `libraries/sync` gives the function blocks `MUTEX` and `SEMA`
(IEC 61131-3:2025, 6.9; see its README). The locks themselves live in the glue
code compiled into each program (`abi/strucpp_glue.cpp`):

- **A table of names:** up to 64 locks per program. Instances with the same
  `NAME` share one lock (version 0.1.0, because STruC++ 0.7.0 cannot pass a
  global function block or variable by reference).
- **`sync` 0.2.0 (STruC++ 0.8.1):** one global instance in a GVL is shared
  directly by all tasks (GVLs are ordinary global objects, not copies per task),
  with the methods or functions `LOCK(m)`, `TRYLOCK(m)`, `UNLOCK(m)`,
  `ACQUIRE(s)`, `TRY_ACQUIRE(s)`, `RELEASE(s)`. Without `NAME` the instance's
  address is the name (`@<address>`). The lock is owned by the thread that took
  it. A global function block in `CONFIGURATION … VAR_GLOBAL` gives wrong C++ in
  0.8.1 (the class is used before it is defined); use a GVL.
- **Mutex on Linux:** a pthread mutex with `PTHREAD_PRIO_INHERIT` and
  `PTHREAD_MUTEX_ERRORCHECK`, waited for with `pthread_mutex_timedlock` in steps
  of 20 ms. The PFC200 has one core and SCHED_FIFO, so a task that waited by
  spinning would never let the task holding the lock run.
- **Otherwise and for semaphores:** `std::mutex` with a condition variable,
  also in steps of 20 ms.
- **`procerion_sync_threads(n)`** (an optional export): the runtime gives the
  number of task threads when each task gets its own thread. With fewer than
  two, `LOCK`/`ACQUIRE` never wait. When the runtime stops (`Running::halt`) or
  the watchdog trips, it is called with 0. Waiting then ends with FALSE, and the
  thread can end. A program that is never told never waits, so a new program on
  an older runtime works, but without waiting.
- **The watchdog:** a task that waits longer than the limit (ten cycles, at
  least 100 ms) is stopped like a task that hangs.
- **Compiler quirks:** MSVC puts a function declared inside a method in the
  global namespace, while g++ and clang use `strucpp`. The functions therefore
  exist in both places.

**Tested** (`tests/sync.rs`, needs `PROCERION_COMPILER` and
`PROCERION_VCVARS`):

- Two tasks at 1 ms add one to a global variable in small steps. With the
  mutex 1500 + 1499 became exactly 2999, without it only 1627. With one shared
  global MUTEX and `LOCK`/`UNLOCK` (0.2.0): 1497 + 1496 = 2993.
- The instance semantics in one thread, the counting semaphore, and that a
  mutex and a semaphore cannot have the same name.
- A task waiting for a lock that is never given back lets go when the runtime
  stops (under 2 s), and when the watchdog trips after 300 ms. The thread ends,
  and the runtime does not get stuck.
- The program builds for linux-arm with Zig, so the pthread variant compiles.
  It has not run on a PFC200.

## Serial ports from the program (v0.82.0, adapter 0.11.2)

The library `libraries/serial` gives the function block `FB_SERIAL_PORT`, which opens,
reads and writes a port of the PLC from ST: the PFC200's own RS-232/RS-485 port
(`/dev/serial`; the mode is set in the WBM), a USB adapter (`/dev/ttyUSB0`), a COM port on a
Windows PC (the simulation), or a serial-to-Ethernet converter (`tcp://192.0.2.20:4001`, IPv4).
The port itself is in the glue compiled into each program (`abi/procerion_serial.cpp`, MIT),
like the locks of `libraries/sync`. The adapter that builds the program (0.11.2) is what counts;
the runtime on the PLC may be older.

- **Nothing waits.** The port is opened non-blocking; each call reads what has arrived (at
  most 256 bytes) and writes what it is given. A write the line cannot take at once gives
  ErrorId −7, with the bytes that went counted in `TxTotal`.
- **A table of 16 ports per program.** A port that is already open in the program cannot be
  opened by another block (−5). The ports are closed when the program library is unloaded
  (a new upload, stop of the runtime).
- **Linux:** `termios` raw mode, 5–8 data bits, parity, 1 or 2 stop bits, 300–115200 baud.
  **Windows:** `\\.\COMn`, a DCB and timeouts that return at once. TCP: a non-blocking
  connection, `TCP_NODELAY`; on Windows the program is linked with `ws2_32`.
- **Protocols stay in ST.** A smart meter's HAN port is `FB_SERIAL_PORT` →
  `FB_HAN_FRAME` → `FB_HAN_DECODE` (`libraries/ams-han`); the same blocks read a serial
  module on the K-bus with `libraries/wago-serial`. Wired M-Bus meters are read with
  `libraries/mbus` the same way (`FB_MBUS_METERS` reads a list of meters every interval
  through the port, with `FB_MBUS_MASTER` and `FB_MBUS_DECODE` inside).

From v0.98.0 (adapter 0.11.15, library Serial 0.1.1) a port can also be `udp://192.0.2.21:21105`, a device that takes
datagrams: each call reads one, and what is given in `TxData` goes as one. There is no connection, so the port is ready
at once, and nobody at the other end is not an error of the port: the protocol must notice. `libraries/model-railway`
uses it for command stations that speak the Z21 LAN protocol (`tests/model_railway.rs`, against a simulated station;
not tried on a real one).

A function block passed as VAR_IN_OUT is listed once among the program's variables, under the instance's own name (adapter
0.11.15). Before, all its members came again under every block that took it.

**Tested** (`tests/serial_port.rs`, needs `PROCERION_COMPILER` and `PROCERION_ZIG`): over
TCP on 127.0.0.1, bytes that arrive in parts are received without a scan waiting, an answer is
sent on `Send`, a closed connection gives −4, ports that cannot be used give −1/−3 with their
reason, and an Aidon frame sent in two parts with noise before it is decoded by the HAN blocks.
The program builds for linux-arm with Zig. The serial port itself has not run on a PFC200 yet.

## Simulate in Studio

"Simulate" in the toolbar (for Procerion Runtime devices) runs the program on
the PC:

1. Studio starts `procerion-runtime` for the PC in a folder of its own per
   project under the system's temporary folder
   (`procerion-simulation/<project>`), with simulated I/O, `run_switch: none`,
   no status lines and an unencrypted control port on a free port on
   127.0.0.1. Programs and RETAIN values stay until the next simulation; the log
   is `runtime.log` in the same folder.
2. The login is made for each simulation and goes only in the runtime's
   environment (`PROCERION_RUNTIME_USER`/`_PASSWORD`), never in arguments or
   files.
3. Studio connects, builds the active program or task set-up for the PC,
   uploads and starts it. Watch reads at once when variables are selected.

A connection to the PLC is ended first. The PLC's address, user and CA in the
panel are not touched, so the project can be saved during a simulation. "Stop
simulation" (toolbar or Runtime connection) disconnects and ends the runtime;
so does closing Studio.

The runtime is found in this order: `PROCERION_SIMULATION_RUNTIME`; the
package's `bin/runtime/<os>-<arch>/procerion-runtime(.exe)`; next to Studio
(`procerion-runtime.exe` or the newest `procerion-runtime-vX.Y.Z.exe`);
`target/release` or `target/debug` in the source tree.

Test: `workflow_tests::simulate_starts_connects_builds_uploads_and_stops`
(needs STruC++ and `target/release/procerion-runtime.exe`, `--ignored`).

## Simulate from the command line (v0.96.0)

`procerion-runtime simulate PACKAGE SETUP.json` runs a program package built for this computer on a simulated
clock, as fast as it can, with simulated I/O. Scan `n` is at `n × cycle_ms` for TIME(), the timers and
`UTC_SECONDS()`. Nothing listens on the network, and nothing is kept.

    { "cycle_ms": 100, "scans": 6000, "every": 10, "limit_s": 60, "utc": 1798560000,
      "record": ["MAIN_1.LEVEL"], "watch": ["MAIN_1.STATE"],
      "writes": [{ "at_ms": 5000, "path": "MAIN_1.START", "kind": "write", "value": true }] }

A write (`write`, `force` or `release`) is done before the first scan at or after its time. The answer is one
JSON object: the `record` values of every `every`th scan, from scan `record_from` on (v0.97.0; 0 when left out), with
the minimum and maximum of all of them, the changes
of each `watch`, and a `fault` in the program, which ends the run. `procerion-cli simulate` and the MCP server stand on it
([CLI.md](CLI.md)).

## The control port

Studio connects to the Procerion Runtime as to OpenPLC: Studio starts an
adapter (`plugins/procerion`, package `packages/org.procerion.runtime`) and
speaks the plugin API with it on stdio. The adapter connects to the runtime's
**control port** over the network, logs in and forwards the requests. The
control port uses the same JSON-RPC 2.0 and the same `Content-Length` framing as
the plugin API, and plugin API methods are sent unchanged:

| Method | What |
|---|---|
| `procerion.hello` | Before login: `{runtime, protocol: 1, api}`. The adapter refuses another protocol or API major version. |
| `procerion.login{username, password}` | Gives the status (`Snapshot`) like `runtime.connect`. |
| `runtime.status`, `start`, `stop` | Status. Stop waits until the scan is done and then sends zeros to the outputs. |
| `runtime.read` | All values in one answer come from the same scan (see below). |
| `runtime.subscribe`, `unsubscribe` | The notification `runtime.update` as in the plugin API. At least 10 ms, at most 8 subscriptions per connection. |
| `procerion.scanStatus` | Scan figures: count, overruns, scan time, jitter, bus errors and the tasks with their intervals. |

**Addresses.** The symbols have `{"array", "element"}` from STruC++'s
`debug-map.json`, as with the OpenPLC adapter. The runtime accepts a symbol
only when address, path and type match the loaded program, and a read for
another program gives `identity_mismatch`. `procerion-runtime build` makes a
symbol table (`symbols.json`, `runtime = "org.procerion.runtime"`) the HMI
gateway can use.

**Reading from a snapshot.** The scan thread never waits for the network. A
read is put in a queue, and the scan thread answers after the next scan,
without waiting for locks. All values in one answer are therefore from the
same scan. When the runtime is stopped, the values are read from the last scan.

**Security.**

- TLS (rustls with ring, TLS 1.2 and 1.3) is required. Without TLS the control
  port only starts on 127.0.0.1/::1 with `plaintext_loopback`, and the adapter
  allows `tcp://` only to localhost when "allow HTTP on localhost" is chosen.
- The adapter checks the certificate against the CA given in the connection,
  otherwise against the usual public root certificates.
- **First connection (v0.13.0, adapter 0.8.0):** the runtime sends the CA
  (`ca.pem` next to the server certificate) in the chain and writes its
  fingerprint in the log (`control: TLS CA SHA-256 …`). Without a CA in the
  project, Studio shows the certificates the runtime presents (plugin API
  v1.15 `runtime.certificate`: the handshake completes, nothing is sent), with
  name, validity and SHA-256, automatically when the connection fails on the
  certificate, or with "Fetch from the runtime …". "Trust the CA" puts it in the
  project as if the file had been chosen; from then on the runtime is checked
  against it. `procerion-runtime certificate DIR --host ADDRESS` makes a TLS
  set on the device.
- User name and password are read from `PROCERION_RUNTIME_USER` and
  `PROCERION_RUNTIME_PASSWORD` in the runtime's environment, never from
  arguments or files. The runtime holds only their SHA-256 and compares in
  constant time. On a PFC200 the device's own users can log in (see "Choice
  in the web-based management").
- The password is never logged. A failed login waits one second, and after
  three failures the connection is closed.
- A connection that has not logged in within 30 s is closed, and the runtime
  takes at most 8 connections from other machines at a time (4 before v0.95.0). The
  PLC's own services (HMI gateway, OPC UA server, extensions) are counted apart, and a
  connection whose other end is gone without a word ends within about a minute.
- `runtime.createFirstUser` is not supported: the environment's user or the
  device's users are always there, so the runtime can always be reached.

**Users and roles (v0.70.0, adapter 0.10.1, plugin API v1.38).** Every login
has a role, and each role may do what the ones before it may:

| Role | May |
|---|---|
| `viewer` | Status, read, subscribe, scope, black box, alarm/recipe/data source lists |
| `operator` | Write values (`runtime.write` with mode `write`), scope notes, save the black box |
| `engineer` | Upload, start, stop, force/release, RETAIN reset, erase the alarm history, delete black box recordings, `bus.scan`/`bus.configure`, secrets, the HMI token |
| `admin` | Users and updating the runtime; a method the runtime does not place is for administrators only |

- The environment's user and the device users (`control.system_users`) are
  administrators. They are not kept by the runtime, so it can always be reached
  and an administrator cannot lock everyone out.
- The runtime keeps users of its own in `users.json` beside its configuration
  (mode 0600): name, SHA-512 crypt hash (50 000 rounds, random salt) and role.
  A password has 8 to 128 characters. A name the store does not have takes as
  long to refuse as a wrong password.
- `runtime.users.list` (everyone) gives who is logged in and, for
  administrators in Studio, the users; `runtime.users.set{name, password?,
  level, disabled}` and `runtime.users.delete{name}` are for administrators,
  who cannot lower, disable or remove themselves; `runtime.users.password{old,
  new}` changes the own password of a user the runtime keeps.
- A call beyond the role is answered with the error kind `forbidden` and the
  role it needs; the session goes on. Every change is logged with who made it,
  never with a password.
- The HMI gateway's service login is unchanged (read, write and subscribe,
  limited by the symbol configuration).
- In Studio: the card "Users and roles" on the runtime connection page, the
  login and role in the connection line, and buttons the role does not allow
  are greyed out.

**Certificate store (v0.71.0, adapter 0.10.2, plugin API v1.39).** The runtime
keeps its certificates itself and renews them from Studio:

- The control port's certificate and key are the files `control.tls` names.
  `procerion-runtime certificate DIR --host ...` now also writes `ca.key`
  (mode 0600) beside `ca.pem`, so the runtime holds its CA's key and a renewal
  keeps the CA Studio trusts. A set made before v0.71.0 has no `ca.key`: its
  first renewal makes a new CA, and Studio trusts the new one (it comes over the
  connection Studio already trusts, from an administrator).
- `runtime.certificates.renew{hosts, days}` (administrator) makes a new key and
  certificate for the names and addresses given, valid up to 3650 days and never
  past the CA. New connections get it at once; open ones keep theirs.
- A certificate from another CA (a customer's): `runtime.certificates.request`
  makes a signing request (CSR) whose key stays on the device under
  `pki/private/`; `runtime.certificates.install` takes the issued certificate
  (with the CAs above it) when it is for that key. The runtime's own CA stays,
  so a later renewal goes back to it. Private keys never leave the device and
  never appear in messages or the log.
- The lists of certificates the runtime trusts, has refused or takes as issuers
  lie under `<base>/pki` as OPC UA servers keep them (`trusted/certs`,
  `rejected/certs`, `issuers/certs`, one DER file per certificate);
  `runtime.certificates.trust/reject/delete` change them. The OPC UA server
  will use the same folders.
- The runtime warns in its log at start and once a day when the control port's
  certificate or its CA ends within 30 days; Studio shows the same in the
  connection line.
- In Studio: the card "Certificates" on the runtime connection page.
- **HTTPS and WSS from the store (v0.72.0, Studio 0.999.270).** With a TLS
  control port the HMI gateway and the status page serve with the control port's
  certificate and key: panels open `https://<PLC>:<port>/` and the page talks to
  `wss://`, and a renewal reaches the next connection without a restart (the
  gateway reads the files again when they change). The gateway checks the control
  port against the CA at the top of its chain (`pki/control-ca.pem`, written at
  start and after each change), so a certificate from a customer's CA works too.
  `procerion-visu wss://<PLC>:8790/<hmi> --ca ca.pem` (or `PROCERION_HMI_CA`)
  connects a native panel. `"plaintext": true` in `status_page` keeps the status
  page on HTTP.
- **Outgoing connections (v0.72.0):** web data sources and MQTT brokers without
  their own `ca_pem` trust the public roots and the CAs in the store's
  `trusted` and `issuers` lists (a CA added with "Trust" in the Certificates
  card).
- **Lab check:** renew from Studio and open the HMI and the status page again in
  a browser that trusts `ca.pem` (no warning, new certificate); trust a
  customer CA and fetch from an HTTPS data source signed by it.

**Connecting in Studio.** Choose the device "Procerion Runtime" with the address
`tls://host:7400` and the CA certificate, or a local test with
`tcp://127.0.0.1:7400`. A broken connection ends the subscriptions with
`unavailable`, so Watch and the HMI gateway do not hang.

```json
"control": {
  "listen": "0.0.0.0:7400",
  "tls": { "certificate": "tls/server.pem", "key": "tls/server.key" }
}
```

`"autostart": false` makes the scan loop wait for `runtime.start`. **Lab
script:** `scripts/procerion-runtime-lab.ps1 [-Fresh]` asks for a password and
starts the runtime with a control port on `127.0.0.1:7400`, empty or with the
last uploaded program (`-Fresh` deletes them).

## Fieldbus: fieldbus.json (v0.10.0)

A program package can hold `fieldbus.json` (format 1) instead of `io.json`: the
buses the program uses and the devices on them, each with vendor and article in
the device catalog and `communication` from the description (catalog format
3). The runtime runs Modbus couplers with a process image itself, with the
registers from the description (`modbus_io::Profile`: start of inputs and
outputs, size registers, watchdog and module list; without a profile the
750-362's apply). A 750-362 described this way gives exactly the same set-up as
from `io.json`. A package that asks for a protocol or device kind the runtime
has no driver for is refused at upload with the device's name. `io.json` is
read as before, and a package cannot have both. See
[FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md).

From v0.11.0 the runtime reports `capabilities.fieldbus` (the protocols it
runs) and `scan: true`, and answers `bus.scan` (plugin API v1.14): for a Modbus
coupler the address and unit come from the request, the registers from
`communication`, and the answer has the coupler with its identity
(`module_list`, own number, the image sizes in `sizes` as in the status) and the
modules. Each coupler in the status has `state: "online"`. The call is logged
with the user and the number of devices.

Later versions added, all through `fieldbus.json`:

- **Modbus field devices with points** (v0.52.0, `modbus_points.rs`): TCP and
  (v0.53.0) RTU, points with function, address, format, word order, scale and
  offset; outputs are written only when they differ from what the device holds.
- **Weidmüller u-remote UR20 couplers** (v0.54.0): a timer watchdog and a
  module list by identifiers.
- **EtherCAT and PROFINET** through bus drivers (see "Bus drivers").

## BACnet/IP devices (v0.55.0)

The bus `bacnet` in `fieldbus.json` has devices with `address` (IP, `:port`
when not 47808), `communication` (`device_instance`, `priority` 1–16, default
16, `on_stop` `hold`/`relinquish`, `max_objects` 1–64, default 20,
`read_multiple`, and `network` + `mac` for a device behind a BACnet router) and
`points` with `bacnet = {object, instance, property, index, priority, value}`.
The runtime is itself a BACnet/IP client (`bacnet.rs`, written from the
encoding rules in ASHRAE 135, no foreign code): ReadPropertyMultiple every
cycle (default 1000 ms, timeout 1000 ms with one retry), halving the request
when the device aborts for lack of segmentation, ReadProperty point by point
when the device rejects ReadPropertyMultiple. A property with an error keeps
its last value and gives the state `error`. Outputs are written with
WriteProperty at the priority when the program's value changes and once after
each connection, never before the program has scanned twice after start. At
stop the values are held, or with `relinquish` NULL is written at the priority.
`bus.scan` with `bacnet` sends Who-Is (to the address, otherwise a broadcast
with DNET 0xFFFF; listens on 47808 when the port is free) and reads
`object-name`, `vendor-name` and `model-name`. `capabilities.fieldbus` has
`bacnet`.

**COV (v0.56.0):** with `communication.cov: true` the runtime subscribes to the
input objects (SubscribeCOV with unconfirmed notifications, `cov_lifetime`
30–86400 s, default 300, renewed at half the lifetime). The notifications come
to the runtime's own UDP port (the one the request went from) and go into the
inputs at once, also between cycles. Only `present-value` and `status-flags`
follow the subscription; other properties are read every cycle. All inputs are
still read every 10 s (lost notifications, a device that is gone). An object
the device refuses is read every cycle, and the status says "read every cycle,
no COV: …". After a lost connection the subscriptions are taken again; when the
adapter stops (new deploy, the runtime ends), they are cancelled.

**Status flags:** `status-flags` (a bit string) read into a BYTE gives in alarm
%X0, fault %X1, overridden %X2 and out of service %X3. An object with a fault or
out of service gives the state `error` with the text "analog-input 1: fault".
Studio: "Add status flags" makes a `…_Status` point per object.

Not yet: segmentation, BBMD/foreign device, SubscribeCOVProperty, text
properties in the program.

Lab checklist (a BACnet device or simulator, for example a room controller):

1. "Search the network (Who-Is)" in Studio finds the device with instance,
   name, vendor and model.
2. EDE import, build and upload: the values in Watch follow the device
   (temperature, presence).
3. A set point from the program lands at priority 16 (or the chosen priority)
   in the device's priority array; an operator at priority 8 wins.
4. Stop with "Relinquish the priority": the device goes to its relinquish
   default. With "Hold": the value stays.
5. Pull the network cable: the state becomes `lost`, the values stay; cable
   in: `online`, the outputs are written again.
6. A device behind a BACnet router (MS/TP): network and MAC under the BACnet
   device.
7. COV on: Wireshark (filter `bacnet`) shows SubscribeCOV per object and
   UnconfirmedCOVNotification on change; ReadPropertyMultiple only every 10 s
   for the subscribed objects. A change shows in Watch before the next cycle.
8. An object without COV support: the status says "no COV", the object is read
   every cycle.
9. Status flags: set an object out of service on the device; `…_Status` gets
   %X3, the device turns red.
10. Restart the device: the state becomes `lost`, then `online` with new
    subscriptions (the device has forgotten the old ones).

## EtherNet/IP adapters (v0.57.0)

The bus `ethernetip` in `fieldbus.json` has devices with `address` (IP,
`:port` when not 44818), `input_offset`/`output_offset` and `communication`:
`rpi_ms` (1–10000, default 10), `input`/`output` = `{instance, size}` (at most
505 bytes; output size 0 = inputs only, the instance is then the heartbeat
instance), `config` = `{instance, data}` (hex, at most 400 bytes),
`run_idle_output` (default on), `run_idle_input` (default off), `multiplier`
0–7 (default 2), `priority` `low`/`high`/`scheduled`/`urgent` and an optional
`key` (`vendor_id`, `device_type`, `product_code`, `major`, `minor`,
`compatible`). The runtime is itself the scanner (`eip.rs`, written from the
frame formats of the CIP and EtherNet/IP specifications, no foreign code):
RegisterSession and Forward_Open over TCP 44818 (point-to-point both ways,
scheduled priority), then class 1 data over UDP 2222. All connections share one
UDP port (2222 when free, otherwise a random one, given to the adapter in
Forward_Open). The input assembly goes into the image from `input_offset`, the
output assembly is sent from `output_offset` every RPI. The outputs carry IDLE
until the program has scanned twice after start and again at stop (without a
run/idle header zeros are sent at stop). When no data comes for RPI × (4 <<
multiplier), the connection is lost (`lost`), the runtime sends Forward_Close
and opens again after a second; a refused Forward_Open gives `error` with the
CIP status (for example "connection failure (0x0127: invalid O→T size)").
`bus.scan` with `ethernetip` sends ListIdentity (to the address, otherwise a
broadcast) and gives vendor ID, device type, product code, revision, serial
number and product name. `capabilities.fieldbus` has `ethernetip`.

`config.instance` 0 (v0.58.0) gives no configuration segment in the path, as
Input Only and Listen Only connections stand in EDS files; configuration data
then needs an instance. Studio reads EDS files and fills in the connection the
user chooses.

Not yet: Large_Forward_Open (above 505 bytes), multicast T→O, explicit messages
from the program, the runtime as an adapter.

Lab checklist (an EtherNet/IP adapter, for example a WAGO 750-363, or a
frequency converter):

1. "Search the network (ListIdentity)" in Studio finds the adapter with name,
   vendor ID and product code.
2. Assembly instances and sizes from the manual, build and upload: `online` in
   the status, the row In follows the adapter's inputs in Watch, Out sets the
   outputs.
3. A wrong size on purpose: `error` with the CIP status 0x0127/0x0128, no
   repeated connections more often than every second.
4. Stop the program: the adapter reports idle (LED), the outputs go to the
   adapter's idle value.
5. Pull the network cable: `lost` after RPI × 16, the outputs on the adapter go
   to their fault state; cable in: `online` again.
6. An electronic key with a wrong product code: the adapter refuses (0x0114).
7. Wireshark (filter `enip || cip`): Forward_Open with the RPI and sizes
   chosen, class 1 frames both ways with rising sequence numbers.

## The RUN/STOP switch (v0.16.0)

On a WAGO controller the program follows the RUN/STOP switch as it does under
CODESYS:

- **STOP** stops the program after the running scan and sets all outputs to 0;
- **STOP → RUN** starts it again (a watchdog fault is cleared, as at a start
  from Studio);
- while the switch is at STOP, the runtime refuses a start from Studio, and an
  uploaded program is installed without being started;
- when the switch is at STOP as the runtime starts, the program waits for RUN.

The position is read every 250 ms with WAGO's own configuration tool
`/etc/config-tools/get_run_stop_switch_value` (answers `run`/`stop`), the same
as WAGO's runtime switch in the web-based management uses; no WAGO code is
linked in (`run_switch.rs`). `run_switch` in `runtime.json`: `auto` (default:
the switch where the tool exists), `wago` (requires it) or `none`. The
transitions are in the log (`run switch: STOP …`).

WAGO's runtime switch in the web-based management needs STOP: going from
CODESYS V3 to "none" is refused with "Runtime not in STOP state!" (error 7) when
the switch is at RUN and CODESYS runs a program. Set the switch to STOP, switch,
and set it back to RUN.

## Choice in the web-based management, like CODESYS (v0.15.0)

On a WAGO PFC200 Procerion is chosen in the web-based management (WBM) in the
same place as CODESYS: Configuration → PLC Runtime → PLC Runtime Version. The
list there is fixed in WAGO's firmware (`get_possible_runtimes`: 0 = "none",
internally WAGO's "custom runtime", 1 = CODESYS V3), so **"none" is the choice
for Procerion**. No WAGO files are changed, and the set-up survives firmware
updates.

`procerion-pfc200-deploy.ps1 -Autostart` (or the lab script with
`-Autostart`) installs:

- `/etc/init.d/procerion` with `/etc/rc.d/S99_procerion`: starts the runtime at
  boot when `/etc/specific/rtsversion` is 0;
- the hook `/etc/config-tools/events/codesys/procerion`: WAGO's
  `config_runtime` runs it (`run-parts`) after each switch in the WBM, and
  `/etc/init.d/runtime` when CODESYS is started or stopped. The hook starts
  Procerion when "none" is chosen and stops it otherwise, so CODESYS and
  Procerion never own the K-bus at the same time;
- `autostart-remove.sh` in the runtime folder, which removes the three again.

The hook runs in the background (`setsid`), waits until CODESYS has let go of
the K-bus (up to 30 s) and writes each step in the system log with the tag
`procerion` (`grep procerion /var/log/messages`). When the runtime does not
start, the last lines of `runtime.log` are there too. `/etc/init.d/procerion
status` shows the choice in the WBM, the switch, whether the runtime runs, and
the end of the log.

Over SSH (as root, for example `ssh -t admin@<pfc> "su -c
'/etc/init.d/procerion restart' root"`): `/etc/init.d/procerion start | stop |
restart | status`. `start` only starts when "none" is chosen in the WBM.

Switching in the WBM works like WAGO's "Reset (origin)": the CODESYS
application and boot project are deleted. When switching from "none" to
CODESYS V3, WAGO starts CODESYS in the background before the hook stops
Procerion; CODESYS takes several seconds to open the K-bus, Procerion stops in
under one.

When the PFC starts the runtime, nobody has typed a password. The runtime then
logs in **the PFC's own users**: `control.system_users` in `runtime.json`
(`-SystemUsers`, default `["admin"]`) are the names that may log in, and the
password is checked against `/etc/shadow` (SHA-crypt `$6$`/`$5$`,
`shadow.rs`), the same as WBM → Users changes. The runtime stores no password;
a new password applies from the next login. Other hash kinds (MD5 `$1$`,
yescrypt `$y$`) are refused and named in the log. When
`PROCERION_RUNTIME_USER`/`PROCERION_RUNTIME_PASSWORD` are set (start.sh), they
are used as before.

### First installation from the web-based management (.ipk)

Each release has `procerion-runtime_<version>_armhf.ipk`
(`scripts/release-pfc200-ipk.mjs`, made from the PFC200 runtime package). It
needs no PC tools: in the WBM, Software → Software Uploads, choose the file,
Upload, then Activate (the WBM runs opkg). It installs the same as
`-Autostart` above, in `/home/procerion`:

- the runtime, the KNX, HMI and OPC UA gateways, the adapter and the bus
  drivers;
- `runtime.json` (from `runtime.json.default`, only when there is none):
  K-bus, control port 7400 with TLS, logins with the PFC's own user `admin`;
- a TLS certificate for the control port the first time, for 127.0.0.1, the
  PFC's IPv4 addresses and its host name;
- the init script, the boot link and the WBM hook.

When "none" is already chosen, the runtime starts at once; otherwise choose
"none" in Configuration → PLC Runtime. In Studio: `tls://<address>:7400`,
log in as `admin` with the password from WBM → Users, and fetch the
certificate from the runtime when Studio asks. Later versions come from Studio
as signed updates, or from a newer .ipk. Removing the package (`opkg remove
procerion-runtime`) takes the files and the autostart away; programs, users,
certificates and `runtime.json` stay in `/home/procerion`.

## The HMI gateway on the PLC (v0.17.0, adapter 0.9.3)

With "Run the HMI gateway on the PLC" under Runtime connection in Studio, the
upload adds `hmi.json` to the program package: the gateway settings (`host` =
the address Studio connects to, `port`, `writes`) and the project's HMIs. The
runtime then writes the program's symbol table (`hmi-symbols.json`, from the
program's own variable table) and starts `procerion-hmi-gateway` next to itself
as a service, like the KNX gateway: restart after 1, 2, 4 … 30 s, stop at a new
deploy without an HMI set-up and when the runtime ends (`PR_SET_PDEATHSIG`).
The status reports the service `hmi-gateway`. The panels open
`http://<PLC>:<port>/` (default 8790; from v0.72.0 `https://`, with the control
port's certificate).

- **The gateway's login:** the runtime makes a random secret at each start-up
  and gives it to the gateway in the environment variable
  `PROCERION_RUNTIME_PASSWORD`. The gateway logs in as `procerion-hmi` on the
  control port (`tls://<host>:<port>` with `ca.pem` next to the server
  certificate). That login can only read the status, read, write and
  subscribe – never upload, start, stop, update, scan buses or see the panel
  token.
- **The panel token:** the runtime makes it the first time and puts it in
  `hmi-token` next to `runtime.json` (only the runtime's user can read it). The
  gateway gets it in `PROCERION_HMI_TOKEN`. Logged-in users see and renew it in
  Studio (the control method `procerion.hmi.token`, `{"renew": true}` makes a
  new one and restarts the gateway). None of the secrets are in arguments or in
  the log.
- **Writing:** only with "The HMIs may write to the program"
  (`--allow-writes`); the gateway writes only what the design declares, within
  the limits, and the runtime logs each write with `procerion-hmi` as the user.
- **Files:** `procerion-hmi-gateway` and `procerion-runtime-adapter` (the
  plugin the gateway starts) must be next to the runtime
  (`PROCERION_HMI_GATEWAY`/`PROCERION_RUNTIME_ADAPTER` override). When they are
  missing, or the control port has no TLS with `ca.pem`, the deploy is refused
  before the old program is touched. The lab script installs them; Studio's
  update brings them to a runtime from v0.17.0.

Tested end to end in `plugins/procerion/tests/deploy.rs`
(`a_deploy_with_an_hmi_setup_runs_the_hmi_gateway`, needs
`PROCERION_HMI_GATEWAY`): deploy with `hmi.json`, the gateway starts and logs in
as a service, the page is served over HTTP, a panel without the token is
refused, with the token values come, and an operator input is written into the
program.

## OPC UA server on the PLC (v0.73.0, adapter 0.10.3, plugin API v1.40)

With "Run the OPC UA server on the PLC" under Runtime connection in Studio
(card "OPC UA on the PLC"), the upload adds `opcua.json` to the program
package (`host` = the address Studio connects to, `port` (4840), `writes`,
`anonymous`, `security_none`, `interval_ms`). The runtime then writes
`opcua-symbols.json` beside the program (its elementary variables; with a
symbol configuration only what it lists, writable where it says read-write;
without one all of them, writable) and starts `procerion-opcua` next to itself
as the service `opcua-server`, restarted and stopped like the HMI gateway.

- **Address space:** the folder `PLC` in the namespace `urn:procerion:plc`,
  one folder per part of a variable's path (`MAININSTANCE` › `COUNT`), node
  IDs are the paths. TIME is a Duration in milliseconds, STRING at most 126
  bytes. The server samples the program every `interval_ms` (standard 500 ms,
  100–60000), through a subscription on the control port when the variables
  fit in one.
- **Security:** endpoints Basic256Sha256, Aes128-Sha256-RsaOaep and
  Aes256-Sha256-RsaPss, sign and encrypt. A client's certificate must be in
  the runtime's trusted list: a new client lands in `pki/rejected`, and an
  administrator trusts it in Studio's Certificates card (the store's lists are
  the server's: `pki/trusted`, `pki/rejected`, `pki/issuers`; a runtime before
  v0.73.0 kept them in `pki/<list>/certs`, which is moved at start-up). The
  server makes its own application certificate in `pki/own` the first time.
- **Logins:** a client logs in with the user name and password of a runtime
  user (the card Users and roles); the server asks the runtime
  (`runtime.users.verify`, a refused login waits 1 s and only the name is
  logged) and gives the client that user's role. Writing needs `writes`, a
  writable variable and the role operator or above; the runtime logs each
  write. `anonymous` lets clients without a user name read. `security_none`
  adds an endpoint without signing and encryption; the server takes only
  anonymous readers there, never user names and passwords – for a closed
  network only.
- **The server's own login:** like the HMI gateway, a random secret per
  runtime start in `PROCERION_RUNTIME_PASSWORD`, user `procerion-opcua`, which
  may only read the status, read, write, subscribe and verify logins.
- **Files:** `procerion-opcua` and `procerion-runtime-adapter` next to the
  runtime (`PROCERION_OPCUA`/`PROCERION_RUNTIME_ADAPTER` override), and TLS on
  the control port; without them the deploy is refused before the old program
  is touched. The lab script installs the server. Studio's update brings it to a
  runtime from v0.73.0 (capability `opcua` tells whether it is there); after an
  update from an older runtime Studio offers the same version again for it.
- **Known limit:** the RSA crate under the OPC UA stack (rsa 0.9) has a
  timing side channel in decryption (RUSTSEC-2023-0071, no fixed release
  yet); it is used when a secure channel opens.

Tested in `crates/opcua-server/tests/server.rs` with async-opcua's client: a
new client is refused until trusted, a wrong password and an anonymous client
are refused, a viewer reads but cannot write, an operator writes a writable
variable and gets BadTypeMismatch for a wrong type, and the endpoint without
security takes only anonymous readers. The runtime side is tested in
`control::tests::the_opcua_server_checks_its_clients_logins_and_nothing_else`.

**Lab checklist:** turn the server on with writing, upload, check that the
status shows `opcua-server` running; connect UaExpert to
`opc.tcp://<PLC>:4840` (Basic256Sha256, sign and encrypt) – it is refused;
trust UaExpert's certificate in the Certificates card and connect again as an
operator user; browse `PLC`, watch a counter, write a setpoint; log in as a
viewer and check that writing is refused; restart the runtime and check that
the server comes back; turn the server off, upload and check it stops.

## Alarm history (v0.43.0, adapter 0.9.30)

The runtime records what happens to the alarms of Studio's alarm
configuration, also when no IDE or HMI is connected. The program package can
hold `alarms.json`, which Studio makes from the alarm configuration:

```json
{"format": 1, "keep": 1000, "alarms": [{"name": "TankHigh", "message": "Tank level high", "severity": 4,
  "active": "MAININSTANCE.Alarm_TankHigh_Active", "unacked": "MAININSTANCE.Alarm_TankHigh_Unacked"}]}
```

- The deploy checks the file before the program is replaced, and each path
  must be a BOOL in the program.
- The thread `procerion-alarms` reads the variables every 100 ms
  (`Controller::alarm_tick`, the same read queue as Watch). Changes give
  `raised`, `cleared` and `acknowledged` (`_Unacked` TRUE → FALSE).
- The history is in `<base>/alarms/history.jsonl` (one JSON line per event,
  `seq` counts over the whole history). To spare the flash it is written at most
  once a second, the file is rewritten only when it has twice as many lines as
  `keep`, and an alarm that flickers gives at most 120 events a minute; the rest
  are counted in one `suppressed` event. A line cut off by a power failure is
  skipped at start-up. Shutdown (SIGTERM) and upload write what is waiting.
- After a restart or upload the first read is compared with what the history
  has as open: an alarm active now that had cleared in the history gets
  `raised`; one open in the history but not active (or gone from the program)
  gets `cleared`. Nothing is repeated.
- `runtime.alarms.history` {`after`, `max`} (plugin API v1.25, the capability
  `alarm_history`), also for the HMI gateway's login. Studio: the alarm
  configuration → "History on the PLC".
- Erasing (v0.44.0, plugin API v1.26): `runtime.alarms.erase` (the capability
  `alarm_erase`), only for a user's login, not the HMI gateway's. Everything
  kept disappears, and the file is rewritten with one `erased` event ("N events
  erased by <user>") followed by the alarms that are on now as `raised`, so the
  history still shows what is active and a restart does not repeat them. `seq`
  keeps counting, so a reader sees the erasure as the next event and drops what
  it had from before (Studio, the gateway, the panels). Answer `{erased, seq}`;
  the runtime logs who erased. Studio: "Erase on the PLC …" with confirmation;
  "Export CSV …" waits until the whole history is read.
- Marks in the recordings (v0.45.0, plugin API v1.27, the capability
  `alarm_marks`): each event the runtime writes in the history becomes an alarm
  mark (A) in the scope recording and the black box too, with the text "raised:
  Tank high (Tank)". An alarm that comes saves the black box's window when the
  set-up has "Save when an alarm comes" (`on_alarm`, with `min_interval_s`),
  with the reason `alarm: raised: …`, also without an HMI gateway. The HMI
  gateway and Studio's preview then send no marks for the same alarms (the rows
  marked `plc`), only for the HMI's own.

Lab check: build and upload a program with an alarm configuration, raise and
acknowledge an alarm, see the history in Studio; restart the runtime
(`/etc/init.d/procerion restart`) and see that the history is there and that an
alarm still active does not come twice; look at `alarms/history.jsonl` with
`tail`. Erase the history from Studio with an alarm active: the file has two
lines (`erased` and the alarm), and after a restart the alarm does not come
again. Marks: set up a black box with "Save when an alarm comes", raise an alarm
without an HMI gateway and see a recording with the reason "alarm: raised: …"
and the A mark; with the HMI gateway running there should still be one mark per
event.

## Recipes on the PLC (v0.60.0, adapter 0.9.37)

A recipe definition with "On the PLC" follows the program: the package has
`recipes.json`, and the program loads and saves the recipes itself, also
without Studio connected.

```json
{"format": 1, "definitions": [{"name": "Beer",
  "control": {"load": "MAININSTANCE.Recipe_Beer_Load", "save": "MAININSTANCE.Recipe_Beer_Save",
              "loaded": "MAININSTANCE.Recipe_Beer_Loaded", "status": "MAININSTANCE.Recipe_Beer_Status"},
  "variables": [{"path": "MAININSTANCE.MASHTEMP", "type": "REAL"}, {"path": "GVL.BOILTIME", "type": "TIME"}],
  "recipes": [{"name": "IPA", "values": [66.5, "3600000000000"]}, {"name": "Stout", "values": [64.0, null]}]}]}
```

- Studio declares the four INT variables in the chosen program when building
  (after the declarations, on the same line, like the alarm configuration). The
  values are as in `runtime.write`; null is not written.
- The deploy checks the file before the program is replaced, and at the switch
  the control variables must be INT and the recipe variables exist with the same
  type, otherwise no recipes are used (the message comes in
  `runtime.recipes.list`).
- The thread `procerion-recipes` reads `load` and `save` every 100 ms. A number
  in `load` writes the recipe's values plus `loaded`, `status` = 1 and `load` =
  0 in one write between two scans, so the program sees everything in the same
  scan. A number in `save` reads the variables (same scan) and saves them;
  `status` = 2 and `save` = 0. Errors: −1 no such recipe, −2 not written, −3
  not saved.
- Saved values are in `<base>/recipes/saved.json` (written whole through `.tmp`
  + rename only when the program saves, to spare the flash). Each value
  remembers the package value it replaced; when a later package gives that value
  a new value, the package wins and the saved one is removed (the last change
  wins).
- `runtime.recipes.list` (plugin API v1.32, the capability `recipes`, users
  only) gives the recipes with the values the PLC loads now and `saved_ms`.
  Studio: "Fetch from the PLC" in the recipe editor. HMIs can load and save
  recipes through parameter lists (Studio fills in the rows).

Lab check: make a recipe definition with two recipes and "On the PLC", build and
upload; set `Recipe_<Name>_Load := 2` from Watch and see the values, `Loaded` =
2 and `Status` = 1; change a value, set `Save := 2`, restart the runtime, load
recipe 2 and see the saved value; press "Fetch from the PLC" in Studio. Change
the same value in Studio and upload: now the project's value should load.

## Data sources (v0.65.0, adapter 0.9.41)

The PLC fetches web services with HTTP(S) GET and writes JSON values into
program variables. The package has `datasources.json`:

```json
{"format": 1, "http": [{"name": "Prices", "url": "https://example.com/prices", "interval_s": 900,
  "control": {"status": "MAININSTANCE.Data_Prices_Status", "age": "MAININSTANCE.Data_Prices_Age",
              "fetch": "MAININSTANCE.Data_Prices_Fetch"},
  "headers": [{"name": "Authorization", "secret": "prices", "prefix": "Bearer "}],
  "values": [{"pointer": "/now", "path": "MAININSTANCE.PRICE", "type": "REAL"},
             {"pointer": "/hours", "path": "GVL.PRICES", "type": "REAL", "count": 24, "field": "/price",
              "length": "MAININSTANCE.HOURS"}]}]}
```

- Built into the runtime, not a separate edge process: one thread per source,
  never in the scan thread, the values written between two scans like
  `runtime.write`. The thread checks the program's identity before each write,
  and deploy/stop stops the threads.
- An own HTTP/1.1 client: `Connection: close`, `Accept-Encoding: identity`,
  Content-Length, chunked or close, `max_bytes` (1 KiB–4 MiB), timeout
  0.5–60 s. TLS with rustls and the webpki roots, or the source's `ca_pem`.
  Redirects are not followed (the message has the Location).
- Status (INT): 0 OK, 1 waiting, −1 connection, −2 HTTP status, −3 too large,
  −4 not JSON, −5 value, −6 secret missing, −7 write. Age (DINT) = seconds since
  the last OK, −1 before. `fetch` (BOOL) is read every 200 ms; TRUE fetches now
  and is set back. Errors keep the old values and are logged at most once per
  10 minutes per source.
- Secrets: `runtime.secrets.set {name, value}` (an empty value removes) and
  `runtime.secrets.list` (names only), users only, not the HMI service. Stored
  in `<base>/secrets.json` with mode 0600; only the name is logged.
- `runtime.datasources.status` (plugin API v1.35, the capability
  `data_sources`) gives per source the status, message, last OK/attempt, HTTP
  status, bytes and the number of fetches.
- Studio: Add object → Data sources …, the control variables
  `Data_<Name>_Status/_Age/_Fetch` are inserted in the chosen program when
  building; "Fetch now from Studio" tests from the PC.

Lab check: the PFC must reach the Internet (default route and DNS in the WBM).
Make a source against an open JSON service (for example a price series without
a key), build and upload; see `Status` = 0 and the values in Watch, and `Age`
counting up. Pull the network cable to the Internet: `Status` = −1, the values
stay and `Age` grows, the scan time is unchanged in the status. Set `Fetch :=
TRUE` from Watch after the cable is back. Make a source with a secret, save the
secret from Studio, restart the runtime and see that it still works; check that
the value is not in `/var/log/messages`.

### No value (v0.94.0)

A forecast often lacks a value at some points (MET Norway gives `next_1_hours` only for
the first days; Open-Meteo gives `null` for pollen out of season). `null` for a REAL or
LREAL, and a field missing in an array element that goes into a REAL or LREAL, is written as
NaN. Other types still stop the fetch with the path in the status. `FB_TIME_SERIES` in the
library Data Series leaves NaN points out of its figures.

### Placeholders and several days (v0.93.0, plugin API v1.51)

The address may hold placeholders in its path and query (never in the host),
filled in at each fetch (`plc_runtime_client::url_template`):
`{date:YYYY/MM-DD}` (also `YY`, `hh`, `mm`, `ss`; `{date+1:…}`, `{date-1:…}`),
`{MAININSTANCE.AREA}` (a number, BOOL or STRING of the program, read just
before the fetch, percent-encoded) and `{secret:key}` (a secret on the PLC,
percent-encoded; the address is never logged or shown in the status).
`time_zone` is empty for the PLC's own clock (`localtime_r`), `UTC`, or a
POSIX TZ rule such as `CET-1CEST,M3.5.0,M10.5.0/3`. `days` (1–7) fetches the
address once per day, each date one day further, and joins the arrays at
`join` (a JSON pointer, empty = the whole answer) into the first answer; a
later day that answers 404 is left out, and the status message says
"1 of 2 days". The capability is `url_templates`.

```json
{"name": "Prices", "url": "https://www.hvakosterstrommen.no/api/v1/prices/{date:YYYY/MM-DD}_{MAININSTANCE.PRICEAREA}.json",
 "days": 2, "time_zone": "CET-1CEST,M3.5.0,M10.5.0/3", "interval_s": 3600, ...}
```

Lab check: set the PFC's time zone to UTC in the WBM and the source's zone to
Norway; just after midnight Norwegian time the request (with `tcpdump` or the
server's log) asks for the new date. Before 13:00 the status says "1 of 2 days"
and `Count` is 24; after the next fetch past 13:00 it is 48.

### MQTT brokers (v0.66.0, plugin API v1.36)

`datasources.json` can also hold `mqtt`, a list of brokers (the capability
`mqtt`):

```json
{"format": 1, "mqtt": [{"name": "Home", "url": "mqtt://192.168.1.10", "username": "plc",
  "password_secret": "mqtt-pass", "keepalive_s": 60,
  "control": {"status": "MAININSTANCE.Mqtt_Home_Status", "age": "MAININSTANCE.Mqtt_Home_Age"},
  "topics": [{"filter": "home/+/temp", "qos": 1, "age": "MAININSTANCE.TEMPAGE",
              "values": [{"pointer": "/t", "path": "MAININSTANCE.OUTDOOR", "type": "REAL"}]}]}]}
```

- MQTT 3.1.1 with its own encoding (`plc_runtime_client::mqtt`, shared with
  Studio) and the same connection as the web sources (TLS with `mqtts://`,
  default port 1883/8883). One thread per broker (`mqtt_sources.rs`), clean
  session: subscribes to all topics at each connection.
- QoS 0 and 1 (PUBACK is sent). Topic filters with `+` and `#`; a message goes
  to all topics that match. The message is read as JSON, otherwise as text (an
  empty pointer gives the whole text).
- Reconnect after 1 s, then twice as long each time, at most 30 s (1 s again
  after a connection whose subscription was accepted). PINGREQ when nothing has
  been sent for half the keep-alive time; without an answer within `timeout_ms`
  the connection counts as lost.
- Status (INT): 0 connected and subscribed (and the last message good), 1
  waiting, −1 connection, −4 neither JSON nor text, −5 value, −6 secret missing,
  −7 write, −8 the broker refused CONNECT or a topic (SUBACK 0x80). Age (DINT) =
  seconds since the last message on one of the topics, −1 before; `age` on a
  topic is the same for that topic. Written every second.
- The password is taken from the secret `password_secret` at each connection
  (stored with `runtime.secrets.set`).
- In `runtime.datasources.status` the brokers come after the web sources:
  `fetches` = the number of messages, `bytes` = their bytes, `last_try_ms` = the
  last connection attempt. Names are unique across web sources and brokers.

Publishing (v0.67.0, plugin API v1.37, the capability `mqtt_publish`):
`publish` [{topic, path, type, min_interval_ms (100–3600000, 1000), every_s (0
= only on change), qos, retain}] and `status_topic`. The thread reads the
variables every 200 ms while connected and sends a value that has changed (at
most once per `min_interval_ms`) or has stood for `every_s`; after each
connection everything is sent once. The text is the number as JSON writes it,
`true`/`false`, or the STRING as it is. With `status_topic` the CONNECT has the
last will `offline` (QoS 1, retain), and the thread publishes `online`
(retained) after CONNACK. A broker may only publish (no `topics`).
With a symbol configuration in the package (`symbols.json`), every published path must be
listed with at least reading (v0.77.0): deploy refuses the package before the program changes,
and a start with such a package leaves the data sources off with the reason in their status.
Studio stops the build first. Values coming in (web sources, subscriptions) are written by the
runtime itself and are not limited.

Tests: `control::tests::an_mqtt_broker_fills_the_program_with_its_messages` and
`control::tests::an_mqtt_broker_publishes_the_programs_values` (the test broker
in `mqtt_sources::tests::broker`: secret, subscription, QoS 1, reconnect,
refused topic).

Lab check: start a broker on a PC in the lab network (for example Mosquitto with
a password file), make a broker with one topic in Studio, save the password as a
secret, build and upload. Publish `mosquitto_pub -t lab/temp -m '{"t": 21.5}'
-q 1`: the value arrives in Watch and `Mqtt_<Name>_Age` starts at 0. Stop the
broker: `Status` = −1, the value stays; start it again: status 0 within 30 s
without anything from Studio. A wrong password gives −8. Publishing:
`mosquitto_sub -t 'plc/#' -v` shows `plc/status online` and the values; change
a variable in Watch and see it arrive; pull the PFC's network cable: the broker
should give `plc/status offline` after the keep-alive time.

### Home Assistant (v0.78.0–v0.79.0, withdrawn in v0.80.0)

Runtime v0.78.0 could announce the program to Home Assistant from a broker in
`datasources.json` (`home_assistant`, plugin API v1.43). Since v0.80.0 (plugin API v1.45) that is
gone from the runtime and its data sources: Home Assistant is the extension
`org.procerion.homeassistant`, a service the runtime starts beside itself (see "Extension
services" and `extensions/homeassistant`), set up in the extension's own tool. A program uploaded
by Studio 0.999.288–0.999.292 with Home Assistant on a broker leaves the data sources off on
v0.80.0 (`datasources.json` has a field the runtime no longer knows); open the project in a newer
Studio, which moves Home Assistant to the extension, and upload it again.

## Price series (v0.68.0, adapter 0.9.44)

A data source writes a time such as `2026-12-09T13:00:00+01:00`, `…Z` or
`2026-12-09 12:00` (no offset = UTC, fractions of seconds are dropped) as
seconds since 1970-01-01 UTC when the variable is an integer (LINT/DINT and the
others), never for REAL. The parser lives in the client crate
(`datasources::timestamp_seconds`) and serves both the runtime and Studio's test
fetch. `UTC_SECONDS()` (in `abi/procerion_std.hpp`, the system clock) gives a
LINT in the same form; that is why the adapter (which builds the program) must
be 0.9.44 or newer.

The library `libraries/energy-prices/0.1.0`: `FB_PRICE_SERIES` (192 periods,
checks, the last approved series, `Revision`, `Valid` only when Now is covered)
and `FB_PRICE_OPTIMIZER` (VAR_IN_OUT `Series`, the cheapest periods before the
deadline). Studio fills the series with "Add price series …" under the values
of a web source or an MQTT topic. Test: `tests/energy_prices.rs`.

Lab check: a web source against an open spot price service, build and upload
with `Main.st` from the library. See in Watch that `Prices.Valid` is TRUE,
`Prices.Periods` is 96 (quarter hours) or 24, `CurrentPrice` matches the service
for the current period and `Now` is close to `date +%s` on the PFC. Check that
the PFC's clock is right (NTP in the WBM).

## Symbol configuration (v0.42.0, adapter 0.9.29)

What the HMI gateway on the PLC may reach, like Symbol Configuration in
CODESYS. The program package can hold `symbols.json`:

```json
{"format": 1, "symbols": [{"path": "MAININSTANCE.PUMP", "access": "read"},
                          {"path": "MAININSTANCE.SETPOINT", "access": "read_write"}]}
```

- With the file the gateway's login (the service role `procerion-hmi`) can
  only read and subscribe to the listed symbols, only write to them with
  `read_write`, and only as an ordinary write (never force or release). Refusals
  are `authentication` errors that name the path.
- A listed structure or FB instance covers its members (`A.B` covers `A.B.C`
  and `A.B[2]`); case does not matter.
- Users who log in (Studio) are not limited. Without the file the gateway
  reaches everything, as before.
- The file is checked before the program is replaced (the deploy is refused on
  an error), and taken in use before the HMI gateway is started
  (`Controller::apply_symbols`, also at start-up). A file that cannot be read at
  start-up gives the gateway no symbols instead of all.
- Studio: "Add object" → "Symbol Configuration …" under a Procerion PLC; the
  tab shows the build's variables with Read / Read and write, a filter and own
  paths. VAR_ACCESS paths in the program are merged in at build. The build stops
  when the HMI on the PLC uses a signal that is missing (writing buttons/inputs
  need "Read and write"), and when the connected runtime is older than v0.42.0.

Test: `control::tests::the_symbol_configuration_limits_what_the_hmi_gateway_reaches`,
`symbols::tests`.

Lab check: upload with an HMI on the PLC and a symbol configuration that misses
one signal (the build should stop), add it, upload, and check that the panel
shows values and that set points can be written. The runtime log should show
"symbol configuration with N symbols for the HMI gateway". Delete the
configuration and upload: the line should not come, and the panel works as
before.

## Update from Studio (v0.14.0, adapter 0.9.0)

`build-pfc200-runtime.ps1 -Package` (and the lab script) puts the runtime, the
KNX gateway, the HMI gateway, the adapter and the bus drivers in Studio's
runtime package (`packages/org.procerion.runtime/bin/runtime/linux-arm/` with
`runtime.toml`). When Studio connects to a runtime with an older version on the
same platform, "New runtime available" shows in Runtime connection and in the
message bar. "Update the runtime …" asks for confirmation and sends the files as
one update package over the control port
(`procerion.update.begin/chunk/finish`, logged-in user). The runtime checks the
platform, the version and each file's SHA-256, takes only files next to itself
(`procerion-runtime`, `procerion-knx-gateway`, `procerion-hmi-gateway`,
`procerion-runtime-adapter`, `drivers/<name>/<file>`), keeps the old ones as
`.old`, stops the program with the outputs off and the helper processes, and
restarts itself with the same arguments and environment (`exec` on Linux, the
same process ID). The uploaded program is loaded and started as at an ordinary
start-up. When the installation fails, the old files are put back and the old
runtime runs on; when the new one cannot start, the old files are put back and
the old one is started instead.

From v0.20.1 the runtime lets go of the program and the I/O (K-bus, buses,
drivers) before `exec`, and marks all open files close-on-exec. WAGO's DAL opens
`/var/run/dal.lock` and `/dev/kbus0` without close-on-exec; before v0.20.1 they
followed into the new runtime, which then stopped at "K-bus: DAL init …
failed". A new runtime therefore closes inherited files (above stderr) first at
start-up. A runtime before v0.14.0 cannot be updated this way; it must get
v0.14.0 with the deploy script first.

The bus drivers always come with the package. From v0.51.0 (plugin API v1.29)
the runtime reports its drivers in the status (`Snapshot.drivers`: name,
version, protocols, description and whether the driver runs a bus now), and also
takes an update with its own version when at least one file differs from the
installed one (a new driver for the same runtime); when everything is the same,
it is refused ("has these files already"). Studio compares the driver versions
in the package with those the runtime reports, and offers "New bus drivers
available: profinet 0.8.0 → 0.9.0" when only the drivers are new. The runtime
card in Runtime connection and the status page on the PLC show the bus drivers
and the helper processes.

### Signed updates (v0.74.0, adapter 0.10.4, plugin API v1.41)

From v0.74.0 the runtime takes an update only when it is signed with a key it
trusts. `build-pfc200-runtime.ps1 -Package` signs the package folder with the
secret key in `PROCERION_UPDATE_KEY_FILE` (else
`Documents/Procerion/Keys/procerion-update.key` when it is there): it writes
`update-signature.json`, an Ed25519 signature over a manifest of the version,
the platform and every file's SHA-256. The adapter sends that file with the
update (only to a runtime from v0.74.0, which knows it), and the runtime checks
that the signature comes from a trusted key, that the version and platform
match, and that every file of the update is in the manifest with its checksum.
An update may carry fewer files than the manifest (the adapter leaves out what
an older runtime would refuse), never other ones. The signature file is not
installed. An update older than the running runtime is refused as well, so an
old signed release cannot be put back from Studio; going back needs a shell on
the device.

- **Trusted keys:** those built into the runtime
  (`crates/procerion-runtime/update-keys.pub`, one
  `procerion-update-key <base64> <comment>` line each) and `*.pub` files in
  `update-keys/` beside `runtime.json`, for example an OEM's key; only someone
  with a shell on the device can add them. The status reports
  `signed_updates` and the key ids (`update_keys`), and Studio says before an
  update when the package is unsigned or signed with a key the runtime does not
  trust, and does not offer the button then.
- **Development:** `"updates": {"unsigned": true}` in `runtime.json` takes
  unsigned updates; the runtime logs it at start-up.
- **Keys:** `procerion-runtime update-key new FILE [COMMENT]` makes a secret
  key (written once, never overwritten) and prints the public line;
  `update-key public FILE` prints it again. Keep the secret key outside the
  repository and make a copy somewhere safe; the public export stops on a
  secret key. A new key reaches runtimes in a release signed with the old one.
- **Release folders:** `procerion-runtime sign-sums DIR [--key FILE]` writes
  `SHA256SUMS` (as `sha256sum` does) and `SHA256SUMS.sig`;
  `verify-sums DIR [--keys FILE]` checks them against the built-in keys (and
  the extra ones).

Tested in `update_trust::tests`, `update::tests::an_older_or_unsigned_update_is_refused_and_a_signed_one_taken`
and end to end in `plugins/procerion/tests/control.rs`
(`a_runtime_is_updated_over_its_control_port_and_starts_again`: an unsigned
update is refused, the signed one is installed and the runtime starts again).

**Lab checklist:** update the PFC200 from v0.73.0 to v0.74.0 from Studio (v0.73.0
does not check yet); then build v0.74.0 again unsigned (move the key away) and
check that Studio warns and the runtime refuses it; put the key back, rebuild
with a changed driver and check that the update is taken and the log names the
key.

## Bus drivers (v0.12.0)

Protocols the runtime does not run itself are run by bus drivers in their own
processes, installed in `drivers/<name>/` with a `driver.toml` (the contract in
`crates/driver`; see [FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md)).
The runtime finds them at start-up (`drivers_dir`, default `drivers` next to
the configuration), before the stored program is loaded, reports their
protocols in `capabilities.fieldbus` and sends `bus.scan` for them to the
driver. The driver gets a clean environment without the runtime's secrets.

The first is `procerion-ethercat` (`drivers/ethercat`): it scans an EtherCAT
line (with the terminals behind a BK1120 or an EK1100) and runs an EtherCAT bus
from `fieldbus.json`. The runtime then makes a shared process image
(`/dev/shm/procerion-drivers/` on Linux), starts the driver with the bus and
uses the image as one I/O source from the address area of the bus's first
device. The status shows the bus with its name, `online`/`lost`/`error` and the
driver's last message. While the bus runs, scanning it is refused. Without an
installed driver, a program package with an EtherCAT bus is refused at upload.

The second is `procerion-profinet` (`drivers/profinet`, v0.46.0): DCP scanning
of a PROFINET network and `bus.configure` (plugin API v1.28) to give devices a
station name and IP address or make them blink, and from v0.47.0 cyclic data
exchange, alarms and diagnosis as an IO controller. The runtime reports the
protocol in `capabilities.configure` when the driver's manifest has `actions =
["configure"]`. See [PROFINET.md](PROFINET.md).

## STRING (v0.9.0, adapter v0.6.0, plugin API v1.13)

STRING variables can be read, written and forced. The symbol table from the
adapter includes them, and the runtime uses the STruC++ program's own debug
interface (`procerion_variable_read/write`): the memory image is one length
byte and 126 bytes of UTF-8, so values above 126 bytes are cut at a character
boundary. The runtime reports `variables.strings` in the status. Studio and the
HMI gateway send STRING symbols only to a runtime that reports it, so an older
runtime keeps reading the rest; writing and forcing a STRING get an explanation.
The OpenPLC plugin does not report `strings` and leaves STRING out of the symbol
table. Tested end to end
(`strings_are_read_written_and_forced_on_the_procerion_runtime`): reading with
æøå, a write the program follows (also `LEN`), a force while the program assigns
every scan, release, and the HMI gateway's reading and writing (also the IEC
literal `'It$'s'`). The KNX bus does not bind STRING yet.

## Write and force (v0.8.0)

`runtime.write` over the control port (plugin API v1.5) with the modes
`write`, `force` and `release`, at most 64 targets per call:

- **write** sets the value once (`procerion_variable_write`); the program may
  assign another value next scan.
- **force** sets the value and puts it in the force table. The scan loop writes
  it in again in each task: after the inputs and the bus are copied to the
  program, and after the program's run before the outputs are copied out. A
  forced input thus wins over the I/O, and a forced output over the program.
- **release** removes the variable from the table; the program and the inputs
  own it again.
- Writes go in a queue the scan thread takes between two scans, like reads.
  When the runtime is stopped, they are written at once, and the forces apply
  from the next start.
- The forces stay when Studio disconnects and over stop/start, and are deleted
  at the deploy of a new program. Stop still sends zeros to the outputs.
- The values are checked against the type before anything changes; a target
  the program refuses stops the call (the targets before it are applied). Each
  write is logged on stderr with mode, paths and user.
- Tested: `tests/force.rs` (held against the program and against the input,
  released, one-off write, wrong length, new program, through the controller
  both running and stopped) and Studio's end-to-end test (force and release
  through the adapter process against a real runtime).
- **Lab, PFC200 750-8212 (firmware 26) with K-bus (29 modules) and a 750-362
  coupler:** through the adapter over TLS a one-off write of a REAL was
  overwritten by the program next scan; a force of the same variable held
  against the program's assignment for several seconds and let go at release; a
  force of a K-bus analogue input (750-461) won over the physical value, and the
  program computed from it; after release the input followed the K-bus again.
  Each write was in the runtime log with mode, variable and user.

## Build and deploy from Studio

Studio builds and uploads the same way as for OpenPLC. The package
`org.procerion.runtime` has the tool chain `procerion-strucpp`, and the adapter
has both the runtime and the compiler role.

**Build** (`compiler.build`, in the adapter on the PC):

1. Studio checks the ST source.
2. STruC++ makes C++. The first time, STruC++ is installed in Studio's tool
   folder from the verified release (`install-strucpp.ps1`). The Procerion
   Runtime uses STruC++ 0.8.1; OpenPLC builds keep 0.7.0.
3. Zig (`PROCERION_ZIG`, or installed in the tool folder on first use) makes
   the library on Windows and for Linux targets from Windows; g++
   (`PROCERION_CXX`) on Linux, and Visual C++ only when `PROCERION_VCVARS`
   is set.
4. The result is a **program package** (`program.prcpkg`) and a symbol table,
   so Watch shows values. Global variables without an address are in it too
   (from 0.999.379), with the members of structures and arrays, except constants.
   The build log has the output from STruC++, so Studio
   can show errors with line numbers.

**The program package** is one file with the library, `debug-map.json`, the
platform (for example `windows-x86_64` or `linux-arm`) and the SHA-256 of each
file (`bundle.rs`, at most 64 MiB), plus the optional set-up files (see the
plugin API, "Package files"). The runtime refuses a package for another
platform. `PROCERION_TARGET` sets the platform when cross-compiling.

**Deploy** (`runtime.prepare`, `commit`, `operation`):

- The adapter checks that the file has the SHA-256 and program as built, and
  that the platform is the runtime's.
- The package is sent over the control port in chunks of at most 512 KiB
  (`procerion.deploy.begin`, `chunk`, `finish`). Each status request from
  Studio sends several chunks, so no call blocks for long.
- The runtime writes the package to disk, checks the SHA-256, unpacks it in a
  new folder and loads the program. Only then does it stop the scan loop between
  two scans, replace the program and start again. The bus bindings are moved to
  the new program.
- When the new program does not fit (does not load, wrong platform, a bus
  variable missing or with the wrong type), the old one runs on unchanged.
- The plan reports `requires_stop: false` and `rollback: false`. A program
  that has been loaded is not rolled back later.
- `programs/current.json` is replaced atomically after the program runs, so
  the runtime loads the same program after a restart. Older program folders are
  deleted.
- A runtime without a program starts empty (`EMPTY`) and waits for the first
  deploy. Start is refused then.
- Studio allows an upload while the runtime runs; the plugin decides. The
  OpenPLC adapter still refuses with "Stop the runtime before uploading the
  program".

**Bus set-up in the program package** (v0.4.0, plugin API v1.8): the package
can bring `bus.json` (layout), `bus-bindings.json` (`bindings` and `status` as
in the `bus` part of the configuration, without `dir` and `layout`) and
`knx-gateway.json`. Studio adds them when the device has a KNX set-up. At
deploy:

- The runtime makes the bus areas in `<bus_root>/layout-<hash of the layout>`
  (default `/dev/shm/procerion-bus/main` on Linux, `bus` next to the
  configuration otherwise; `bus_root` in the configuration). The same layout
  keeps the areas and values; a new layout gets new areas, and the old ones stay
  untouched until the new program runs.
- With KNX it first checks that `procerion-knx-gateway` exists next to the
  runtime (`PROCERION_KNX_GATEWAY` overrides). When it is missing, the deploy is
  refused before anything changes.
- The gateway is stopped, the program and the bus are replaced together (the
  old bus is closed, the new one opened for the new program). When the bindings
  do not fit, the old bus is opened again, the old gateway started, and the old
  program runs on.
- Then the gateway is started with `knx-gateway.run.json` (the bus's location
  filled in), and old bus folders are deleted.
- A program without a bus set-up after one with closes the bus and stops the
  gateway. Without a bus set-up in the package and without an earlier package
  bus, `bus` in the configuration applies as before.
- At start-up the bus is opened from the installed program and the gateway is
  started.

The gateway is a separate process the runtime starts (`services.rs`). The
runtime reports its state in the status (`services`: `knx-gateway`,
`running`/`restarting`, restarts, last exit; plugin API v1.9), and Studio shows
it in the KNX tab. When it ends, it is started again after 1, 2, 4 … 30 s; a
minute without errors resets the pause. On Linux it gets SIGTERM when the
runtime ends, also when the runtime is killed (`PR_SET_PDEATHSIG`), so there is
never an orphaned gateway holding the write lock.

`procerion-runtime build Main.st OUT` does the same build from the command line
(also `program.prcpkg`). With `--target linux-arm` the program is
cross-compiled with `zig c++` (`PROCERION_ZIG`), for example for the PFC200 from
Windows.

## Tested

- The scan loop with a test program in Rust: tasks at 10 and 30 ms run every
  scan and every third scan, located bits and words follow the process image,
  and the bus goes in and out (also the status). Unchanged values are not
  published again before the period has passed. A wrong type or owner is
  refused. The scan thread keeps the cycle and stops cleanly.
- **From ST to a running program:** an ST program with `%IX0.0`, `%QX0.0`,
  `%QW2` and two bus-bound variables was compiled with STruC++ 0.7.0 and Visual
  C++, loaded in the runtime and run with simulated I/O and the bus, scan by
  scan, on the scan thread and with the `procerion-runtime` program. Scan time
  13–48 µs and jitter around 0.5 ms on Windows. The test needs the tools and is
  skipped without `PROCERION_COMPILER` and `PROCERION_VCVARS` (or
  `PROCERION_CXX`).
- **The control port (3b), automatic:**
  - The adapter process was started the way Studio starts it (`RpcClient`) and
    connected to a runtime with a test program over TLS with its own test CA
    (`plugins/procerion/tests/fixtures`, for tests only).
  - These worked: wrong password, login, reading, a subscription that follows
    the input, stop with zeros on the outputs and unchanged values, start,
    `identity_mismatch` and an unknown symbol.
  - When the runtime disappears, the subscription ends with `unavailable`.
  - These were refused: a certificate without the right CA, `tcp://` against a
    TLS port, and an unencrypted port outside loopback.
  - The real STruC++ program was read through the control port with addresses
    from the variable map, also from the `procerion-runtime` program with the
    password from the environment.
- **The lab script with the adapter executable:** login, reading, a 100 ms
  subscription with ongoing changes, stop, reading while stopped, start and
  unsubscribing worked.
- **Deploy (3c), automatic:**
  - `tests/deploy.rs` (runtime): an empty runtime refuses start. A program
    without the bound bus variable is refused, and the runtime stays empty.
  - The next program starts. A new program is swapped in while the old one
    runs, and the old identity is refused afterwards.
  - A program that does not fit is refused while the old one runs on.
  - The package is refused on a wrong platform, a changed byte, a cut file and
    garbage, and nothing is left behind. Clean-up keeps only the current
    program.
- **From Studio's side** (`plugins/procerion/tests/deploy.rs`, needs the
  tools): the adapter process built ST into a program package. A compile error
  came back with the log.
  - The build was uploaded to an empty runtime, which started. A changed
    program replaced the running one, and a package with a wrong SHA-256 was
    refused.
  - After a restart the runtime loaded the last program, and older program
    folders were cleaned away.
  - Build plus upload took a few seconds per program.
- **With the installed adapter package and the lab script, without environment
  variables:** the adapter found Visual C++ with vswhere and STruC++ in the tool
  folder. Build, upload to an empty runtime and reading of live values worked.
- **Studio's GUI:** build and upload to a local runtime worked. A new task
  interval only worked after the lab script stopped locking `cycle_ms`.
- Not tried: Linux on a PC, g++ and real-time priority there. See "WAGO PFC200"
  for the status on that device.

## WAGO PFC200

**Deploy to the PFC:** `.\scripts\procerion-pfc200-deploy.ps1 -Address
192.168.10.90 -Kbus` cross-compiles the runtime and the KNX gateway, stops the
running runtime, installs both in `/home/procerion` and starts the runtime in
the background (the password for the runtime's user is typed on the PFC's
terminal). Log: `/home/procerion/runtime.log`; stop: `/home/procerion/stop.sh`
(as root). `-Foreground` starts in the terminal. The lab script
`procerion-pfc200-lab.ps1` has the same choices (`-Background`, `-NoStart`).
`/dev/shm` is writable only for root on the PFC; when the runtime runs as
another user, set `bus_root`. Tested: set-up, background start, the runtime
running on after the SSH session, `stop.sh`.

The PFC200 G2 (750-8212, 750-8214 and the other G2 variants) has the same
processor (TI AM335x, Cortex-A8, 1 GHz, ARMv7 hard-float), 512 MB RAM and the
same firmware image. The runtime and the programs are built for the platform
`linux-arm`.

**Cross-compiling on Windows, without Docker or the WAGO SDK:**
- Zig 0.17.1 is installed from the verified release with
  `scripts/install-zig.ps1` in Studio's tool folder
  (`.studio/toolchains/zig-0.17.1`).
- **The runtime:** `scripts/build-pfc200-runtime.ps1` builds with `cargo
  zigbuild` for `armv7-unknown-linux-gnueabihf.2.28`. The result is an ELF file
  of about 1.9 MB that needs glibc 2.28 or newer (`libc`, `libdl`,
  `libpthread`). cargo-zigbuild makes `.bat` wrappers that do not work from a
  path with spaces, so the script puts the cache on the short 8.3 path.
- **The program:** Studio sends the platform of the connected runtime with the
  build (plugin API v1.7: `Snapshot.target` and `compiler.build{target}`). The
  adapter then builds with `zig c++` for `linux-arm`, installing Zig the first
  time. A program is about 170 KB. Without a connection it is built for the PC,
  or for `PROCERION_TARGET`. The runtime refuses a program for the wrong
  platform with a message to build again while Studio is connected.
- Clippy for ARM Linux works here too:
  `cargo-zigbuild clippy -p procerion-runtime -p procerion-bus -p
  procerion-runtime-adapter --all-targets --target
  armv7-unknown-linux-gnueabihf.2.28 -- -D warnings` (Zig in `PATH`,
  `CARGO_ZIGBUILD_CACHE_DIR` on a path without spaces).

**TLS:** `procerion-runtime certificate DIR --host ADDRESS [--host ...]` makes
`ca.pem`, `server.pem` and `server.key` (ECDSA P-256, valid for 10 years from
1 January of the current year). The CA is single-use: its key is thrown away
after signing. The command runs on the PFC, so the server key never leaves the
device. Only `ca.pem` is fetched to Studio. For a new address a new set is
made, and the new CA is chosen in Studio. The PFC's clock must be right when
the certificate is made.

**Lab script:** `scripts/procerion-pfc200-lab.ps1 -Address 192.168.x.y`
cross-compiles and copies with `scp` to `/home/procerion`. Then it writes
`runtime.json`: simulated I/O (K-bus with `-Kbus`), `realtime_priority` 55
(above the interrupt threads, below WAGO's DAL watchdog at 56), and the control
port on `0.0.0.0:7400` with TLS. The first time it makes a certificate on the
PFC and fetches the CA to `target/procerion-pfc200-lab/ca-ADDRESS.pem`. It shows
the firmware, glibc, memory and clock, and starts the runtime in the terminal
over `ssh -t`. The version shows in three places: "Built: procerion-runtime vX"
after cross-compiling, "Installed: …" from `procerion-runtime --version` on the
PFC, and the first line when the runtime starts. The runtime has its own version
in `crates/procerion-runtime/Cargo.toml` (from 0.3.8, the same as the release
file names); Studio shows it in the status bar ("Connected · running · runtime
0.3.8") and under Runtime connection. Root cannot log in over SSH on the PFC, so
the script logs in as `admin` (`-User`) and runs set-up and start with
`su -c ... root`. The files it uploaded are then owned by root.

The password for the runtime is read on the PFC's terminal with echo off and
given to the runtime in the environment. It never ends up in arguments, files
or logs. `-Fresh` deletes uploaded programs, and `-NewCertificate` makes a new
certificate. Without `-Kbus`, CODESYS can keep running; with `-Kbus` the PLC
runtime must be set to "None".

**First run (750-8212):** firmware FW26 (04.04.03), kernel 5.15 with
PREEMPT_RT, glibc 2.35, about 360 MB free memory. The runtime ran beside
CODESYS. Studio built for `linux-arm` with Zig, uploaded over TLS and read live
values. Port 7400 was open without changes to the firewall.

First measurement (100 ms cycle, small program): no overruns in 4900 scans, but
the scan time was 0.93 ms because the whole simulated I/O image (3 × 64 KB) was
copied each scan, and the largest jitter was 442 µs without knowing when. The
scan therefore now copies only the I/O in use, locks the memory, waits for an
absolute time and shows the jitter for the last seconds and as a histogram.

Test program: `examples/st/RuntimeSelfTest.st`, with signals for Watch and
Trace, 16 self-tests (`Passed` = 16, `Failed` = 0) and `LoadLoops` for extra
load.

**K-bus (runtime v0.3.3):** `"io": {"kind": "kbus"}`, or `-Kbus` in the lab
script. The PLC runtime must be set to "None" in the WBM, because only one
program can own the DAL (otherwise `Init` fails).

- **Licence:** `libdal.so` is part of the WAGO firmware and has no open
  licence on the device (the DAL source is WAGO-internal; the SDK repository is
  MPL-2.0 but does not cover the DAL). The crate `crates/wago-dal` (MIT)
  therefore has its own declarations of the interface table (34 function
  pointers, 136 bytes on armv7), written from public descriptions for
  interoperability. No WAGO header is copied or needed, and the library is
  loaded with dlopen on the device, never linked or distributed.
- **Start-up:** load `libdal.so.0`, `adi_GetApplicationInterface`, `Init`,
  `ScanDevices`, find the device `libpackbus`, `OpenDevice`, the application
  state "running" and one bus cycle.
- **Each scan:** `read_inputs` reads the inputs from the previous bus cycle
  (`ReadStart`/`ReadBytes`/`ReadEnd` from byte 0). `write_outputs` writes the
  outputs, runs a bus cycle (`libpackbus_Push` through
  `CallDeviceSpecificFunction`) and triggers the watchdog. The outputs thus
  reach the modules at once, also the zeros when the loop stops.
- **Watchdog:** the DAL watchdog is set to the runtime's watchdog limit when the
  loop starts and stopped when it ends, but it does not switch off the outputs
  (lab test). When the program hangs, the runtime's watchdog thread writes
  zeros and runs a bus cycle (see "Watchdog" above).
- **The process image** follows the K-bus: modules with byte data (analogue,
  special) first in module order, then digital bits packed in module order. The
  750-508 also has two diagnostic bits on the input side. Simple digital modules
  have no type code (I/O-Check shows them as 750-9999/…).
- **Module table (v0.3.4):** the DAL reports 12000 bytes for both areas on the
  750-8212 (the largest possible image). The runtime therefore reads the K-bus
  information (`ldkc_KbusInfo_*` in `libdbuskbuscommon.so`,
  `wago_dal::kbus_info`, declared from the public CODESYS reference for
  CmpKBus) and writes at start-up a table with position, module and address for
  input and output data. The real image size is used as the limit. The first row
  is the first module after the controller, and the addresses are counted from
  the start of the image that is read and written (confirmed on the lab node: a
  750-459 at position 7 gets `%IW0`, a 750-464 `%IW4`). 16-channel digital
  modules do not give the channel count in their code; the table then uses the
  bit width (v0.3.5).
- **The module table in the status (v0.5.1, plugin API v1.10):** the K-bus
  adapter keeps the table and sends it in the status (`Snapshot.io`: position,
  module, article number, offset and size in bits per area). Studio uses it in
  the device view ("Read from the device" for the PLC station). Lab test: all 29
  modules came through the adapter from the 750-8212
  (`plugins/procerion/tests/control.rs`, `the_lab_pfc_reports_its_kbus_modules`,
  with `PROCERION_LAB_RUNTIME`, `PROCERION_LAB_RUNTIME_CA` and
  `PROCERION_LAB_RUNTIME_PASSWORD`), and Studio's addresses match the offsets
  for all 29.
- **The lab node 192.168.10.90** (29 modules): 173 input bytes, 101 output
  bytes. Byte and special modules use `%IB0..167` and `%QB0..95`; the digital
  outputs are `%QX96.0..%QX100.5` (3×750-508, then two 16DO), the digital
  inputs `%IX168.0..%IX172.1` (diagnosis from the 750-508, 3×4DI, 2×8DI). Scan
  4.1–4.6 ms at 10 ms, jitter at most 65 µs, `io_errors` 0.
- **The output area** is written from byte 0 to the highest address in use. A
  program that uses only digital outputs therefore writes zeros in the control
  bytes of the special modules (they stay idle).
- **Errors** in reading, writing or the bus cycle are counted in `io_errors`;
  the first one is logged.
- **Test:** `examples/st/KbusTest.st` walks one output through the 38 digital
  outputs of the lab node (`%QB96..100`, `Module` shows the position) and shows
  the digital inputs. The outputs walk correctly, and stop switches them all
  off. The inputs are not tested yet (no switches connected).
- **Watchdog test:** `examples/st/KbusWatchdogTest.st` switches on all 38
  digital outputs and hangs (Mode 1) or overloads (Mode 2, `Load` 30000) after
  3 s. (`WatchdogTest.st` writes `%QX0.0`, which on the lab node is a control
  byte of a special module.) With v0.3.5 the hang was found after 100 ms, but
  the outputs stayed on (the DAL watchdog does not switch them off). With v0.3.6
  the watchdog thread reported "The outputs are switched off", but afterwards
  I/O-Check got no contact (timeout, 0x3000274C), probably because nobody ran
  bus cycles any more: the firmware's K-bus services (module table, I/O-Check)
  seem to answer only in the bus cycles of whoever owns the DAL. The LEDs on the
  modules are the reference.
- **Idle cycles (v0.3.7):** when no scan loop drives the bus (before the first
  start, after stop and after an emergency stop), a separate thread runs a bus
  cycle every 20 ms with the outputs as last written (zeros after stop), like
  CODESYS in STOP.
- **Test (v0.3.8), confirmed with the LEDs:** Mode 1 (hang): the outputs are on
  for 3 s and go off when the watchdog trips. Mode 2 (overload, `Load` 30000):
  the runtime stops the program and the outputs go off. Stop in Studio with Mode
  0 switches them all off. I/O-Check gets to Monitor in all three cases, so the
  idle cycles work. Studio and the lab script showed the right runtime version.

**Special modules:** function blocks in ST (MIT) written from the public module
manuals; WAGO's libraries (`.lib`/`.EXP`) are not read. Order: serial, DALI
753-647, MP-Bus 750-643 (Belimo; not EnOcean), KNX 753-646/753-1646 (first find
out what is public). The blocks get the module's bytes as `VAR_IN_OUT` arrays of
fixed size (`SerIn AT %IB140 : ARRAY[0..5] OF BYTE`). Pointers do not work:
`IEC_BYTE` in STruC++ is a wrapper with a forced value, so `POINTER TO BYTE`
steps wrongly; `ARRAY[*]` in `VAR_IN_OUT` does not compile when written back.
- **Serial (`libraries/wago-serial/0.1.0`):** `FB_SERIAL` (core, 48-byte image
  copy) and `FB_SERIAL_4/6/8/24/48` by image size. Init with IR/IA, sending in
  parts with TR/TA and OL, receiving with RR/RA and IL. `Layout` 0 = 750-650 (IL
  bits 4–6, BUF_F bit 3), 1 = 750-652 (IL bits 3–5 + S1 bits 0–2, BUF_F bit 6,
  line errors in S1). Tested against simulated modules in
  `tests/wago_serial.rs` (needs STruC++); `Main.st` is an echo test for the lab
  node. On the rig (v0.3.9): init at positions 24–26 after 5 scans (also
  750-650/003-000 with `Layout` 0), 12 bytes sent on 25 and 26 in 6 scans. An
  echo test with a cable remains.
- **DALI (`libraries/wago-dali`):** `FB_DALI_EASY` for the 753-647 in Easy
  mode (the factory setting): short addresses, groups, broadcast and scenes as
  push buttons (short 0.1 s, long the dim time), status ON and errors. Tested in
  `tests/wago_dali.rs`; run on the rig without lamps. Full mode (mailbox) is not
  described in the manual.
- **MP-Bus (`libraries/wago-mpbus`):** `FB_MPBUS` for the 750-643: the module
  protocol with the toggle bits DR/DA in C1/S1, each message split in two
  packets (DPID 0/1) with a shared transaction number in the last byte, and the
  message codes INIT, TEST, COM_T0/T1/T2 and FM (addressing macros). Tested
  against a simulated module in `tests/wago_mpbus.rs`. On the rig (position
  13): Ready, 4 of 4 module tests came back right, MP-Bus supply present. Later
  versions add device blocks (`FB_MPBUS_MASTER`, VAV, CAV, damper, addressing);
  these are not lab-verified yet.

**Remaining on the PFC200:**
- K-bus on the hardware: inputs (switches not connected yet), faults (module
  pulled out, bus error) and what happens to the outputs when the runtime
  process is killed.
- A longer jitter measurement with K-bus under load.

### Operator login on the HMI panels (v0.75.0, Studio 0.999.273)

From v0.75.0 the HMI gateway's service login may call `runtime.users.verify`, so operators log in on
the panels with the runtime's users and get their roles (see HMI-KOMMUNIKASJON.md, Security). A
refused login waits 1 s and only the name is logged, as for the OPC UA server. An administrator's
login may call it too, for a gateway on a PC; other users may not. The runtime now also starts the
gateway with a journal, `hmi-journal.jsonl` beside the HMI token (alarms, writes with the user, and
logins with the name only; rotated at 10 MiB).

**Lab checklist:** with an HMI whose design has operator login, add an operator and an engineer in
Users and roles, upload, open the panel: a write asks for a login, the operator writes, an engineer's
button refuses the operator, five wrong passwords make the panel wait, and `hmi-journal.jsonl` names
the user with each write.

### PIN codes for the HMI panels (v0.76.0, Studio 0.999.274)

A user may have a PIN of 4 to 8 digits beside the password (Users and roles in Studio, `pin` in
`runtime.users.set`). The runtime keeps only an HMAC-SHA256 of the PIN under a random key in
`users.json`, so a PIN finds its user at once and two users cannot share one. The HMI gateway's
service and administrators may check a PIN with `runtime.users.verify {pin}`; the OPC UA server may
not. A wrong PIN waits 1 s and is logged without the digits, and ten wrong PINs in a minute close
PIN logins for a minute (passwords still work). On the panels a PIN is offered only when the
visualization allows it, and pages may be kept for a role: their values do not leave the gateway
before someone with that role has logged in. Touching the panel keeps the login alive.

**Lab checklist:** give an operator a PIN, tick PIN in the visualization's login settings and give
one page the role engineer, upload: the panel logs in with the PIN on the keypad, the engineer page
shows a lock and no values for the operator (check the WebSocket frames in the browser), an engineer
sees it, a second user cannot take the same PIN, eleven wrong PINs lock PIN logins for a minute,
and tapping the panel now and then keeps the operator logged in past the logout time.

## Signs of life for the HMI (v0.64.0)

`runtime.read` gives `scans`: the number of cycles since start, or 0 when the
program is stopped. `runtime.subscribe` with `heartbeat: true` sends an update
each time the counter changes, also when no values have changed (plugin API
v1.34, the capability `life`). The HMI gateway subscribes this way, and the
panels breathe along the edge only as long as the counter runs. See the message
`life` in [HMI-KOMMUNIKASJON.md](HMI-KOMMUNIKASJON.md).

Lab checklist:

- The gateway on the PFC against a running program: the edge breathes green in
  the browser and in `procerion-visu`.
- Stop the program from Studio: the edge turns grey within 2 s, and the reason
  is in the tooltip and the status bar.
- Pull the network cable between the panel and the PFC: the edge turns grey
  within the limit.
- `kill -STOP` on the gateway process (a frozen gateway): the edge turns grey.
  After `kill -CONT` it breathes again.
- A gateway older than 0.999.248 or a runtime older than v0.64.0 gives a grey
  edge with an explanation.
