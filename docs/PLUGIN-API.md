# Plugin API v1

Norsk: [PLUGIN-API.nb.md](PLUGIN-API.nb.md).

This document has two parts. **Locked** (v1.1–v1.51) is implemented, has a
JSON Schema and contract tests, and changes only in backward-compatible ways.
**Planned** is design that is not implemented yet; it can change before it is
locked.

| Part | Status | Code |
|---|---|---|
| Transport, `plugin.initialize`, capabilities | Locked in v1.1 | `crates/runtime` |
| `runtime.connect/probe/createFirstUser/status/start/stop` | Locked in v1.1 | `crates/runtime`, `plugins/openplc` |
| Symbols, typed values, `runtime.read` | Locked in v1.1 | `crates/runtime/src/variables.rs` |
| Deploy: `runtime.prepare/commit/operation` | Locked in v1.2 | `crates/runtime/src/deploy.rs`, `plugins/openplc/src/deploy.rs` |
| Build: `compiler.build/operation` | Locked in v1.3 | `crates/runtime/src/compiler.rs`, `plugins/openplc/src/compiler.rs` |
| Typed errors: `error.data.kind` | Locked in v1.4 | `crates/runtime/src/error.rs` |
| Write and force: `runtime.write` | Locked in v1.5 | `crates/runtime/src/write.rs`, `plugins/openplc/src/variables.rs` |
| Subscription: `runtime.subscribe/unsubscribe`, the notification `runtime.update` | Locked in v1.6 | `crates/runtime/src/subscribe.rs`, `plugins/openplc/src/subscribe.rs` |
| Platform: `Snapshot.target`, `compiler.build{target}` | Locked in v1.7 | `crates/runtime/src/lib.rs`, `crates/runtime/src/compiler.rs`, `plugins/procerion` |
| Package files: `compile.package_files`, `compiler.build{files}` | Locked in v1.8 | `crates/runtime/src/compiler.rs`, `plugins/procerion` |
| Helper processes: `Snapshot.services` | Locked in v1.9 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/services.rs` |
| Own I/O bus: `Snapshot.io` | Locked in v1.10 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/kbus.rs` |
| Couplers: `Snapshot.remote_io`, `IoBus.address/sizes` | Locked in v1.11 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/modbus_io.rs` |
| Device: the role `device`, `device.points`, `quality` on readings | Locked in v1.12 | `crates/runtime/src/device.rs` |
| STRING: the type `STRING` (UTF-8, at most 126 bytes) and the capability `variables.strings`; hosts do not send STRING symbols to a runtime without it | Locked in v1.13 | `crates/runtime/src/variables.rs`, `crates/procerion-runtime`, `plugins/procerion` |
| Fieldbus: `bus.scan` (the devices on a bus with position, address, identity keyed like the catalog's `[identity.<protocol>]`, and modules), the capabilities `fieldbus` (the protocols the runtime runs from `fieldbus.json`) and `scan`, and `IoBus.name/state/message` (`online`, `lost`, `error`) | Locked in v1.14 | `crates/runtime/src/bus.rs`, `crates/procerion-runtime/src/modbus_io.rs`, `plugins/procerion` |
| Certificate: `runtime.certificate` fetches the certificate chain the runtime presents, without trusting it and without sending anything after the handshake (name, validity, CA flag, SHA-256 and PEM per certificate), so the host can show it and trust the chain's own CA | Locked in v1.15 | `crates/runtime/src/certificate.rs`, `plugins/procerion/src/certificate.rs` |
| Update: the capability `update` and `runtime.update` (`{dir}`: a folder of the runtime package with `runtime.toml` and the files; answer `{version, restarting}`). The adapter sends the files as one update package over the control port (`procerion.update.begin/chunk/finish`); the runtime checks platform, version and SHA-256, keeps the old files as `.old` and restarts itself | Locked in v1.16 | `crates/procerion-runtime/src/update.rs`, `plugins/procerion/src/update.rs` |
| Tasks: `Snapshot.tasks` (per task name, priority, actual interval `period_ns`, `runs`, `overruns`, `last_ns`, `max_ns`, `max_jitter_ns`, `thread` = own thread, `bus` = the bus-cycle task), only while the program runs | Locked in v1.17 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/control.rs` |
| Scope: `runtime.scope.start` (`program`, `channels`, `task`, `every`, `samples`) → `{recording, task, period_ns, every, samples}`, `runtime.scope.read` (`recording`, `after`, `max`) → `{recording, first, times_ns, values, next, lost, running, message}`, `runtime.scope.stop`, the capability `scope`. The runtime records after each run of the task with the task's release time; see [SCOPE.md](SCOPE.md) | Locked in v1.18 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs` |
| Scope trigger: `trigger` in `runtime.scope.start` (`channel`, `edge` rising/falling/both, `level`, `pre` %, `window` samples, `single`); `read` with `after` = the last frame gives the next frame with `trigger_ns`, `frame` and `armed`; the capability `scope_trigger` | Locked in v1.19 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs` |
| Black box: `blackbox.json` in the program package (`channels`, `task`, `every`, `window`, `pre`, `trigger`, `on_watchdog`, `keep`, `min_interval_s`); `runtime.blackbox.list` → `{configured, channels, task, suppressed, recordings: [{id, saved_ms, reason, samples, bytes}], message}`, `runtime.blackbox.get {id}` → the recording (`program`, `task`, `period_ns`, `channels`, `trigger_ns`, `times_ns`, `values`), `runtime.blackbox.save`, `runtime.blackbox.delete {id}`; the capability `blackbox` | Locked in v1.20 | `crates/runtime/src/blackbox.rs`, `crates/procerion-runtime/src/blackbox.rs` |
| Events in recordings: `ScopeEvent {sample, time_ns, kind, text}` (`kind` write/force/release/overrun) in `ScopeData.events` and `BlackBoxRecording.events`; a write belongs to the first sample that shows it, an overrun to the last one before; the capability `scope_events` | Locked in v1.21 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs`, `crates/procerion-runtime/src/scan.rs` |
| Notes and uploads in recordings: `runtime.scope.note` (`kind` = `alarm`, `text` 1–200 characters on one line) stamps an event at the newest sample of the scope recording and the black box, and the HMI gateway's login may use it; the event kinds `upload` (the first sample after an upload the recording continues through, else the last one before) and `alarm`; the capability `scope_notes` | Locked in v1.22 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs`, `crates/procerion-runtime/src/scan.rs`, `crates/studio/src/hmi_gateway.rs` |
| Black box on alarms: `ScopeNote.raised` (sent only when true, and only to a runtime with the capability) says the alarm came; with `on_alarm: true` in `blackbox.json` (written only when on) the runtime saves the window around the alarm, with the reason `alarm: <text>`, at most every `min_interval_s`; the capability `alarm_saves` | Locked in v1.23 | `crates/runtime/src/scope.rs`, `crates/runtime/src/blackbox.rs`, `crates/procerion-runtime/src/control.rs`, `crates/procerion-runtime/src/blackbox.rs`, `crates/studio/src/hmi_gateway.rs` |
| Notes from an IDE: `runtime.scope.note` with `kind` = `note`, and optionally `recording` + `time_ns` (both or neither) for a sample in a scope recording; the runtime puts the note there and in the black box at the same moment (through the time since the program started) when the buffers still have it; `raised` only for `alarm`; the capability `user_notes` | Locked in v1.24 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/scope.rs` |
| Alarm history on the PLC: the program package can hold `alarms.json` (`format` 1, `alarms` with `name`, `message`, `severity` 1–4, `active` and optional `unacked` as BOOL paths, `keep` 100–10000, default 1000); the runtime records `raised`/`cleared`/`acknowledged` (and `suppressed` when more than 120 came in a minute) with `seq` over the whole history and `time_ms` by the PLC's clock; `runtime.alarms.history` {`after`, `max` ≤ 2000} gives the events oldest first with `configured`, `alarms`, `last` (lower than a `seq` already read = a new history) and `more`; the HMI gateway's login may use the method; the capability `alarm_history` | Locked in v1.25 | `crates/runtime/src/alarms.rs`, `crates/procerion-runtime/src/alarm_history.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/alarm_history.rs` |
| Erasing the alarm history: `runtime.alarms.erase` (no parameters, only a user's login, not the HMI gateway's) gives `{erased, seq}`; the history continues with the event `erased` (`alarm` empty, `severity` 0, `message` with the count and the user) and the alarms that are on as `raised`; `seq` keeps counting, and a reader drops what it has from before `erased`; the capability `alarm_erase` | Locked in v1.26 | `crates/runtime/src/alarms.rs`, `crates/procerion-runtime/src/alarm_history.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/alarm_history.rs` |
| PLC alarms as marks in the recordings: the runtime itself notes each `raised`/`cleared`/`acknowledged` (and `suppressed`) from `alarms.json` as an alarm event in the scope recording and the black box, and an alarm that comes saves the window when `blackbox.json` has `on_alarm`; the text is "raised: message (name)". With the capability `alarm_marks` neither the HMI gateway nor the IDE sends `runtime.scope.note` for the same alarms (the rows marked `plc`), so they are not marked twice | Locked in v1.27 | `crates/procerion-runtime/src/control.rs` (`mark_alarms`), `crates/studio/src/hmi_gateway.rs`, `crates/studio/src/visu_designer.rs` |
| Devices set up over the bus: `bus.configure` (`protocol`, `interface`, `device` = what the scan gave, for PROFINET the MAC address, and `action`: `name` with `name` and `permanent`, `ip` with `ip`, `mask`, optional `gateway` and `permanent`, or `signal`) → `{protocol, message, device}` (the device read again when the bus can tell); the capability `configure` lists the protocols. Only a user's login. A bus driver declares it with `actions = ["configure"]` in `driver.toml` and answers the request `configure` with `configured` | Locked in v1.28 | `crates/runtime/src/bus.rs`, `crates/driver`, `crates/procerion-runtime/src/drivers.rs`, `drivers/profinet`, `crates/studio/src/bus_devices.rs` |
| Bus drivers in the status: `Snapshot.drivers` (per driver `name`, `version`, `protocols`, `description`, `running` = runs a bus now), so the host can show them and offer new drivers for the same runtime version | Locked in v1.29 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/drivers.rs`, `crates/procerion-runtime/src/status_page.rs`, `crates/studio/src/runtime.rs` |
| Resetting RETAIN: `runtime.retain.reset` (no parameters, only a user's login) is accepted only while the program is stopped; the runtime loads the installed program again with its initial values (RETAIN and PERSISTENT too), deletes the saved values and leaves the program stopped; the answer is `{retained}`; the capability `retain_reset` | Locked in v1.30 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/control.rs`, `crates/procerion-runtime/src/deploy.rs`, `crates/studio/src/runtime.rs` |
| Retained variables in the symbol table: `symbolTable.retained` (optional) lists the paths of the RETAIN and PERSISTENT variables the runtime keeps; when the field is missing, the plugin says nothing about it. The Procerion adapter fills it from STruC++'s debug map; Studio shows the list in a GVL with `VAR_GLOBAL RETAIN`/`PERSISTENT` | Locked in v1.31 | `crates/runtime/src/variables.rs`, `crates/procerion-runtime/src/toolchain.rs`, `crates/studio/src/retained_view.rs` |
| Recipes on the PLC: a program package can hold `recipes.json` (`format` 1, `definitions` with `name`, `control` = the program's INT variables `load`/`save`/`loaded`/`status`, `variables` with `path`/`type`, and `recipes` with `name` and one value per variable as in `runtime.write`, null = not written). The program sets `load` (or `save`) to the recipe's number from 1; the runtime writes the values between two scans (or saves the program's values in a file on the PLC), sets `loaded` and `status` (1 loaded, 2 saved, −1 no such recipe, −2 write failed, −3 save failed) and `load`/`save` back to 0. A saved value is used until the package gives the same value a new value. `runtime.recipes.list` (no parameters, only a user's login) gives the recipes with the values the PLC loads now and `saved_ms`; the capability `recipes` | Locked in v1.32 | `crates/runtime/src/recipes.rs`, `crates/procerion-runtime/src/recipes.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/recipes.rs` |
| Scope: auto and trigger on overruns: `ScopeTrigger.source` (`channel` default, `overrun` = a frame when the recorded task overruns its cycle; channel/edge/level are then not used) and `ScopeTrigger.auto` (a frame also when nothing has triggered for one frame after the trigger was armed); `ScopeData.reason` (`auto`/`overrun`) for frames that did not come from the channel trigger; the capability `scope_auto` | Locked in v1.33 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs`, `crates/studio/src/scope.rs` |
| Signs of life: `ReadResult.scans` (cycles the program has run since start, read together with the values; stands still while the program is stopped), `SubscribeRequest.heartbeat` and `Update.scans` (with `heartbeat` an update is sent each time the counter changes, also without changed values; an update with `scans` and no `values` is a heartbeat); the capability `life`. Used by the HMI gateway's life edge (LifeEdge) | Locked in v1.34 | `crates/runtime/src/subscribe.rs`, `crates/runtime/src/sampler.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/hmi_gateway.rs` |
| Data sources: `datasources.json` in the program package (web JSON fetched with GET in the runtime's own threads, values picked with a JSON pointer and written into the program with status, age and "fetch now"), `runtime.datasources.status`, `runtime.secrets.set`/`runtime.secrets.list` (secrets for headers, only on the PLC, never returned or logged); the capability `data_sources` | Locked in v1.35 | `crates/runtime/src/datasources.rs`, `crates/procerion-runtime/src/datasources.rs`, `crates/studio/src/data_sources.rs` |
| MQTT brokers among the data sources: `mqtt` in `datasources.json` (MQTT 3.1.1, subscriptions with QoS 0/1 in one thread per broker, reconnect with growing delay, password from a secret on the PLC), status `-8` when the broker refuses the connection or a topic, the brokers come after the web sources in `runtime.datasources.status`; the capability `mqtt` | Locked in v1.36 | `crates/runtime/src/mqtt.rs`, `crates/procerion-runtime/src/mqtt_sources.rs`, `crates/studio/src/data_sources.rs` |
| MQTT publishing: `publish` per broker (topic without wildcards, variable, type, `min_interval_ms`, `every_s`, QoS 0/1, `retain`; the value as text, everything published once after each connection) and `status_topic` (`online` retained, last will `offline`); a broker may only publish; the capability `mqtt_publish` | Locked in v1.37 | `crates/runtime/src/datasources.rs`, `crates/procerion-runtime/src/mqtt_sources.rs`, `crates/studio/src/data_sources.rs` |
| Users and roles: every login has a role (`viewer` < `operator` < `engineer` < `admin`); `Snapshot.login` {name, level, source runtime/device/environment}; the runtime keeps users of its own (`runtime.users.list` for everyone, `runtime.users.set`/`delete` for administrators, `runtime.users.password` for the own password); a call beyond the role gives the new error kind `forbidden`, which does not end the session; the capability `users` | Locked in v1.38 | `crates/runtime/src/users.rs`, `crates/procerion-runtime/src/users.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/runtime_users.rs` |
| Certificate store: `runtime.certificates.list` (viewer) gives the control port's certificate (chain, hosts, days left, whether the runtime holds its CA's key), a pending signing request and the trusted, rejected and issuer lists; `runtime.certificates.renew{hosts, days?}` makes a new key and certificate from the runtime's own CA (a new CA when its key is not kept; `new_authority` tells the host to trust it); `runtime.certificates.request{hosts}` makes a CSR whose key stays on the device and `runtime.certificates.install{pem}` takes the certificate another CA issued for it; `runtime.certificates.trust/reject/delete{sha256 \| pem, issuer?}` change the lists; all but `list` are for administrators; the capability `certificates` | Locked in v1.39 | `crates/runtime/src/certificate.rs`, `crates/procerion-runtime/src/certificate.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/runtime_certificates.rs` |
| OPC UA server on the PLC: a program package may carry `opcua.json` (`OpcuaSetup {format, host, port, writes, anonymous, security_none, interval_ms}`); the runtime then writes `opcua-symbols.json` (the program's elementary variables, marked writable from the symbol configuration) and starts `procerion-opcua`, which logs in on the control port as the service `procerion-opcua` (status, read, write, subscribe and `runtime.users.verify` only). `runtime.users.verify{name, password}` gives `{login}` with the user's role, or no login; the server gives each OPC UA client the role of that runtime user | Locked in v1.40 | `crates/runtime/src/opcua.rs`, `crates/runtime/src/users.rs`, `crates/procerion-runtime/src/opcua.rs`, `crates/opcua-server`, `crates/studio/src/plc_opcua.rs` |
| Signed updates: `Capabilities.signed_updates` (the runtime takes only updates signed with a key it trusts) and `Capabilities.update_keys` (the ids of those keys, the first 8 bytes of the public key's SHA-256 as hex). The update may carry `update-signature.json` (an Ed25519 signature over a manifest of version, platform and every file's SHA-256); the adapter sends it only to a runtime from v0.74.0 | Locked in v1.41 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/update_trust.rs`, `plugins/procerion/src/update.rs` |
| PIN codes: `SetUser.pin` (4–8 digits; `""` removes it, left out keeps it), `UserInfo.has_pin`, and `runtime.users.verify` with `{pin}` instead of name and password (the HMI gateway's service and administrators only, not the OPC UA server). The runtime keeps only an HMAC of each PIN under a key of its own, a PIN belongs to one user, a wrong PIN waits 1 s, and ten wrong PINs in a minute close PIN logins for a minute; the capability `pins` | Locked in v1.42 | `crates/runtime/src/users.rs`, `crates/procerion-runtime/src/users.rs`, `crates/procerion-runtime/src/control.rs` |
| Home Assistant: an MQTT broker in `datasources.json` may carry `home_assistant` (`prefix`, `node_id`, `base`, `min_interval_ms`, `device`, `entities` of the components sensor, binary_sensor, switch, number, select, button and climate). The runtime announces each entity with Home Assistant's MQTT discovery (retained config under the prefix, the broker's status topic as availability), sends the configs again when Home Assistant publishes `online` on `<prefix>/status`, removes the configs of entities no longer in the setup, publishes states under `<base>/<id>/…` and writes a command on `<base>/<id>/set` (a climate entity: `target/set`, `mode/set`) only for an entity that writes and within its limits; the capability `home_assistant` | Locked in v1.43, withdrawn in v1.45 | `extensions/homeassistant/src/entities.rs`, `crates/procerion-runtime/src/mqtt_sources.rs` |
| Services from extensions: an extension package may bring a program that runs on the PLC beside the runtime. `runtime.extensions.list` (viewer) gives the installed ones (`id`, `version`, `title`, `running`); `runtime.extensions.begin {id, version, target, size, sha256}` / `chunk` / `finish` (engineer) install a package (`PRCEXT1
`, a header {format, id, version, target, title, program, files [{name, size, sha256, executable}]} and the files), `runtime.extensions.remove {id}` (admin) removes one no running program uses; between an IDE and its plugin `runtime.extensions.install {file}`. A program package may carry `services.json` (`ServiceSetup {format, services: [ServiceUse {id, version (lowest), config (any JSON), secrets, reads, writes}]}`); at a deploy the runtime checks that each service is installed in a new enough version and that its variables are in the program, then starts it with `--config`, `--symbols` (the variables with types, writable or not), `--data` (its own folder), `--endpoint`, `--username extension:<id>`, `--adapter`, `--ca`, and `PROCERION_RUNTIME_PASSWORD` (a secret of this run) plus `PROCERION_SECRET_<NAME>` per secret in its environment. Its login reads and subscribes to `reads` and `writes`, writes (never forces) `writes`, and a symbol configuration limits it further; it is restarted when its extension is installed again or one of its secrets changes; statuses as `extension:<id>`; the capability `extensions` | Locked in v1.44 | `crates/runtime/src/extensions.rs`, `crates/procerion-runtime/src/extensions.rs` |
| Home Assistant withdrawn: `home_assistant` on an MQTT broker of `datasources.json` and `capabilities.home_assistant` are gone (a runtime refuses a broker that still has it); Home Assistant is the extension `org.procerion.homeassistant`, a service beside the runtime (v1.44) | Locked in v1.45 | `extensions/homeassistant` |
| Logs of helper processes: `runtime.services.log {name}` (engineer) with a name from `Snapshot.services` (`hmi-gateway`, `extension:<id>` …) gives `{name, lines: [{time_ms, text}]}`, the last 300 lines the process wrote on its output and error output (each cut at 1000 characters) and the runtime's notes of its exits, kept across restarts; the runtime still writes each line to its own error output with the service's title; the capability `service_logs` | Locked in v1.46 | `crates/procerion-runtime/src/services.rs` |
| Online change: `runtime.commit` takes `keep_values`; the new program takes over the values of every variable with the same path and type (not only RETAIN/PERSISTENT), and the program clock goes on, so timers, counters and SFC steps continue; a variable that is new or changed type starts from its initial value; the capability `keep_values`; a host must not send it to a plugin without the capability | Locked in v1.47 | `crates/procerion-runtime/src/retain.rs` |
| Compare with the PLC: a package may carry `project.procerion.gz` (a gzip copy of the project it was built from, the last of the package files), the runtime keeps it with the program, and `runtime.project.get {offset, max}` (engineer) gives it back in pieces of at most 512 KiB as base64 with `program`, `size` and `sha256`; `available` is false when the running program came without one; the capability `project_copy`; a host only sends the file to a runtime with the capability | Locked in v1.48 | `crates/runtime/src/project_copy.rs` |
| Debugger: a build whose source has the line `// procerion:debug` gets a probe before the first statement of each line and a frame in each PROGRAM, FUNCTION_BLOCK, FUNCTION and METHOD; `runtime.debug.set {lines}` (engineer) sets the breakpoints on lines of the build source (each takes the first line with a statement at or after it in the same POU), `runtime.debug.state` (engineer) says where the program stands (`paused`, `task`, `line`, `stack` of `{pou, line}`, `pauses`, `breakpoints`; `available` false for a program built without it), `runtime.debug.resume {mode: continue, into, over, out}` (engineer) lets the waiting task go on. Only the task at the breakpoint waits; while it waits the runtime reads and writes (not forces) its variables at once, does not exchange its I/O, and its watchdog and overrun counts leave it alone; a stop or deploy takes the breakpoints away first; the capability `debug` | Locked in v1.49 | `crates/runtime/src/debug.rs`, `crates/procerion-runtime/src/debug.rs` |
| Conditions and hit counts on breakpoints: `runtime.debug.set` takes `conditions` (`{line, when, hits}` for lines that have a breakpoint); `when` is an expression over the program's variables with full paths (numbers, TRUE/FALSE, `T#…`, `16#…`, comparisons, `+ - * / MOD`, `AND OR XOR NOT`, parentheses; at most 16 variables, 500 characters; BOOL is 0/1, TIME is milliseconds), read by the waiting task itself each time the line is reached; `hits` n stops at every n-th pass where the condition holds (0 or 1 = each). An unknown variable, or one that is no number, is refused; the capability `debug_conditions` | Locked in v1.50 | `crates/runtime/src/debug.rs`, `crates/runtime/src/debug_expr.rs`, `crates/procerion-runtime/src/debug.rs` |
| Placeholders in the address of a data source and several days joined: `url` may hold `{date:FORMAT}` / `{date±N:FORMAT}` (`YYYY`, `YY`, `MM`, `DD`, `hh`, `mm`, `ss`), `{path}` (a number, BOOL or STRING variable of the program) and `{secret:name}` in its path and query, filled in and percent-encoded at each fetch; `time_zone` (empty = the PLC's own, `UTC`, a POSIX TZ rule) gives the dates; `days` (1–7) fetches once per day and joins the arrays at `join` (JSON pointer) into the first answer, a later day answering 404 is left out. The capability `url_templates` | Locked in v1.51 | `crates/runtime/src/url_template.rs`, `crates/runtime/src/datasources.rs`, `crates/procerion-runtime/src/datasources.rs` |
| Rollback, `compiler.describe`, vcs | Planned | – |
| `openplc.*` | Vendor-specific, not part of the API | `plugins/openplc` |
| Procerion Runtime: the runtime and compiler roles (`procerion-strucpp`) with deploy over the control port (`procerion.*` methods are the runtime's own) | Implemented, see [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md) | `plugins/procerion`, `crates/procerion-runtime/src/control.rs` |

Machine-readable contract: [`plugin-api/v1/plugin-api.schema.json`](plugin-api/v1/plugin-api.schema.json).
Examples and negative cases: [`plugin-api/v1/examples.json`](plugin-api/v1/examples.json).
`crates/runtime/tests/contract.rs` checks each example against both the schema
and the Rust types the host and plugins use, and that the schema lists exactly
the same IEC types as the code.

## Boundaries

One process per plugin, JSON-RPC 2.0 over stdio with `Content-Length` framing
in bytes (at most 1 MiB per message, 20 s to answer). The host sends one request
at a time. The plugin may also send JSON-RPC notifications (without `id`) at
any time, also between a request and its answer; the host ignores
notifications it does not know. Stdout is protocol only; logs go to stderr. No
TCP listener is needed. A plugin crash does not take the host down, but process
isolation is not a sandbox (see "Errors, deploy and isolation").

Do not load third-party Rust dylibs directly: the Rust ABI is not stable. The
core's internal traits (DeviceDriver, CompilerAdapter, RuntimeAdapter) are
sketches, not an ABI.

The terms extension, adapter (= plugin), tool and content, and how vendor
products and migration fit together, are in [INTEGRASJONER.md](INTEGRASJONER.md).

Plugin roles: runtime, compiler, device, converter, debug and vcs. Several roles
must each be announced; support for one role implies no other. The host never
assumes support from the package ID or vendor, only from announced
capabilities.

## Locked

### Versioning

The host sends its version in `plugin.initialize`; the plugin answers with its
own. A different major version is refused before any other message. Minor
versions may only add optional fields, capabilities and methods. So for both
parties:

- Unknown fields are **ignored** (they give no error). The schema has
  `additionalProperties: false` only to check that a v1.1 sender is correct.
- Missing capabilities are `false`.
- A method the plugin does not know gives a JSON-RPC error; the host only calls
  methods a capability has promised.

### Handshake

```json
{"jsonrpc":"2.0","id":1,"method":"plugin.initialize","params":{"api":{"major":1,"minor":6}}}
```

```json
{"jsonrpc":"2.0","id":1,"result":{
  "api":{"major":1,"minor":6},
  "roles":["runtime","compiler"],
  "capabilities":{"status":true,"start_stop":true,"deploy":true,"debug":false,
    "variables":{"read":true,"write":false,"subscribe":true,"max_symbols":512,"min_interval_ms":50},
    "compile":{"toolchains":["openplc-v4"]}}}}
```

Capabilities exist on two levels. The answer to `plugin.initialize` says what
the plugin can do. Every status answer (`runtime.connect`, `runtime.status`,
`runtime.start`, `runtime.stop`) carries `capabilities` for the connected
runtime, and they replace the handshake values. Example: the OpenPLC adapter
reports `variables.read = false` and `deploy = false` against the API test
server, which has no debug access and must not receive programs. Exception:
`compile` belongs to the plugin, not the runtime, and is only read from
`plugin.initialize`. `RpcClient::capabilities()` always gives the last known
value.

### Symbols and program identity

A build describes its variables as symbols:

```json
{"path":"RES0.MAIN.COUNT","type":"LINT","address":{"array":3,"element":0}}
```

- `path` is the IEC path. The host compares paths without regard to case.
- `type` is the IEC type. The elementary types `BOOL`, `SINT`, `INT`, `DINT`,
  `LINT`, `USINT`, `UINT`, `UDINT`, `ULINT`, `BYTE`, `WORD`, `DWORD`, `LWORD`,
  `REAL`, `LREAL`, `TIME` and (from v1.13) `STRING` can be read. Symbols of
  other types can be in a symbol table but cannot be read yet.
- `address` is **opaque** to the host: it is made by the plugin that built the
  program and sent back unchanged. OpenPLC uses `{"array","element"}` from the
  debug map; another runtime can use an offset, a handle or anything else
  without changing the host.

`program` is the build's identity (OpenPLC: MD5 from the build, at most 128
characters). It goes with every read, so values are never interpreted against
the wrong program.

The **symbol table** is the file format the host stores symbols in, for
example for the HMI gateway (Watch → "Export symbol table …"):

```json
{"schema_version":1,"runtime":"org.procerion.openplc","program":"0f1e…f0","symbols":[…]}
```

`runtime` is the package ID of the plugin that understands the addresses.
`compiler.build` gives the symbols in this format.

### Typed values

```json
{"type":"LINT","value":"9223372036854775807"}
```

| Type | JSON value |
|---|---|
| `BOOL` | `true` / `false` |
| 8–32-bit integers (`SINT` … `DWORD`) | a number within the type's range |
| `LINT`, `ULINT`, `LWORD` | canonical decimal string (no `+`, no leading zeros) |
| `TIME` | nanoseconds as a canonical decimal string |
| `REAL`, `LREAL` | a number, or `"NaN"`, `"Infinity"`, `"-Infinity"` |
| `STRING` | a JSON string, UTF-8, at most 126 bytes |

64-bit values are strings because JSON parsers with IEEE doubles (JavaScript,
many HMI tools) lose precision above 2⁵³. The receiver refuses values out of
range, the wrong JSON type and non-canonical strings. Arrays, structures and
enumerations will come in a later minor version with their own type schema.

### `runtime.read`

Needs `capabilities.variables.read`. At most `variables.max_symbols` symbols
per call (upper limit 4096); `RpcClient::read` splits larger lists itself.

```json
{"jsonrpc":"2.0","id":7,"method":"runtime.read","params":{
  "program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0",
  "symbols":[{"path":"RES0.MAIN.RUN","type":"BOOL","address":{"array":0,"element":3}}]}}
```

```json
{"jsonrpc":"2.0","id":7,"result":{
  "program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0",
  "values":[{"path":"RES0.MAIN.RUN","type":"BOOL","value":true}]}}
```

The answer has one value per symbol in the same order, with the same path and
type. The host checks this (`check_reply`) and drops the answer otherwise. When
the runtime runs another program, the plugin answers with an error, not with
values.

The read is all or nothing: one symbol that cannot be read gives an error for
the whole call. Values from one call are not guaranteed to come from the same
scan. The OpenPLC adapter reads 64 symbols per debug request, so large calls
can span several scans; the Procerion Runtime answers a read between two scans.

### Subscription (v1.6)

`variables.subscribe` says the plugin offers `runtime.subscribe` and
`runtime.unsubscribe`. `variables.min_interval_ms` is the shortest interval the
plugin samples at (missing or 0: not stated). A subscription can have up to
`variables.max_symbols` symbols, and each path can appear once.
`RpcClient::subscribe` gives a handle the reader thread keeps up to date.

```json
{"jsonrpc":"2.0","id":8,"method":"runtime.subscribe","params":{
  "subscription":"watch-1","program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0","interval_ms":100,
  "symbols":[{"path":"RES0.MAIN.RUN","type":"BOOL","address":{"array":0,"element":3}},
             {"path":"RES0.MAIN.COUNT","type":"LINT","address":{"array":3,"element":0}}]}}
```

```json
{"jsonrpc":"2.0","id":8,"result":{"subscription":"watch-1","program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0","interval_ms":100}}
```

The host chooses the subscription ID (`[A-Za-z0-9._-]{1,64}`). It must not be
in use. The answer's `interval_ms` is the interval the plugin actually uses,
never shorter than the host asked for. Then the plugin sends notifications:

```json
{"jsonrpc":"2.0","method":"runtime.update","params":{
  "subscription":"watch-1","seq":1,"program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0",
  "values":[{"index":0,"type":"BOOL","value":true},{"index":1,"type":"LINT","value":"42"}]}}
```

- `seq` counts the updates of the subscription from 1, without gaps. The host
  ends the subscription on a gap or wrong order, because values may then be
  missing.
- The first update has all the symbols. Later updates have only the values
  changed since the previous update, and are only sent when something changed.
  `index` is the symbol's place in the request, and `type` must be the symbol's
  type.
- `skipped` (omitted = 0) is the number of sampling intervals the plugin missed
  since the previous update, for example because it handled another request.
  The values are still right, but a short pulse in such an interval may be
  lost. This is the drop indicator.
- An update with `error` (same format as a JSON-RPC error) and no values ends
  the subscription. The OpenPLC adapter sends for example `identity_mismatch`
  when another program has been uploaded, and `unavailable` when the runtime
  does not answer.

`runtime.unsubscribe{subscription}` answers with the same object. An unknown ID
also gives a successful answer, because the plugin may have ended the
subscription just before. Updates for an ended subscription are ignored by the
host. `runtime.connect` and `runtime.createFirstUser` end all subscriptions
without notice. When the plugin process dies, the host ends all subscriptions
with a transport error.

The OpenPLC adapter samples with the same debug read as `runtime.read`,
between the host's requests. It therefore has no queue of its own that can
overflow, but sampling stands still while another request runs. The shortest
interval is 50 ms, and an adapter process can have up to 8 subscriptions (more
give `busy`).

Studio's Watch subscribes when the runtime reports `subscribe` and the
selection is within `max_symbols`, and polls with `runtime.read` otherwise.
Watch shows "Subscription · N ms" and the number of lost samples. Unchanged
values are shown again every interval, so trends and the age of values behave
as with polling. The HMI gateway subscribes the same way (see
[HMI-KOMMUNIKASJON.md](HMI-KOMMUNIKASJON.md)).

Lab, 16 November 2026: Studio with the OpenPLC adapter tested against a local
OpenPLC v4.3.1. Watch subscribed and showed running values, and changing the
interval and selection worked. A force during a subscription was shown, and a
new upload and a stopped runtime ended the subscription with the right message.
Switching connections and disconnecting gave no false errors, and without
`subscribe` or above `max_symbols` Watch polled as before.

### Deploy (v1.2)

Needs `capabilities.deploy` from the last status answer. All three calls answer
quickly; long steps (OpenPLC compiles on the runtime for up to several minutes)
are followed by polling. `RpcClient::deploy` does the whole sequence.

1. `runtime.prepare{artifact}` checks the build and the runtime without
   changing anything. `artifact` is `{path, sha256, program}`: a local path
   (plugin and host run on the same machine), SHA-256 in lower-case hex and the
   program identity `runtime.read` uses. The answer is a plan: `{id, artifact,
   requires_stop, replaces_program, rollback, expires_in_ms}`. The host refuses
   the plan if `artifact` is not exactly what it sent.
2. `runtime.commit{plan, operation}` starts the transfer. The host chooses the
   operation ID (`[A-Za-z0-9._-]{1,64}`). A plan can only be used once and not
   after it expires. A new commit with the same operation ID gives the same
   operation instead of a new transfer.
3. `runtime.operation{operation}` gives the status: `{id, state, stage,
   message, snapshot}` where `state` is `running`, `succeeded` or `failed`.
   `stage` is a short text the host shows along the way. `succeeded` must have
   `snapshot` (the runtime status after start); the host refuses the answer
   otherwise.

The host polls every second for at most 10 minutes and never retries. When a
call fails, or the answer is invalid after commit, the host says the outcome is
unknown and asks the user to check the runtime status before trying again. The
OpenPLC adapter reports `rollback: false` and `requires_stop: true`; it uploads
only to a real v4.3.1 on localhost and only when the runtime is empty or
stopped. The Procerion Runtime replaces the program between two scans and keeps
the old one on any error.

### Build (v1.3)

A plugin with the role `compiler` reports its tool chains in
`capabilities.compile.toolchains`. The name is the same as `[build] toolchain`
in the package manifest. The build needs no runtime connection, and the host
starts a separate plugin process for it. `RpcClient::build` does the whole
sequence.

1. `compiler.build{operation, toolchain, source, output, cache, task,
   runtime_io}` starts the build and answers at once. `source` is the ST file,
   `output` the build folder the plugin writes in, and `cache` a folder where
   the plugin may keep downloaded tools between builds. `task` is `{name,
   instance, interval_ms}`, and `runtime_io` is files like `{protocol:
   "modbus", path}`. The same operation ID gives the same operation.
2. `compiler.operation{operation}` gives `{id, state, stage, message, log,
   result}`. `log` is the path of the build log. `succeeded` must have `result`
   with `artifact` (the format `runtime.prepare` takes) and `symbol_table` (the
   path of a symbol table).

The host polls every second for at most 10 minutes, so short steps can be
skipped in the progress; the log has them all. Studio checks the source locally
before the build and afterwards checks that the artifact and symbol table are
in the build folder, that SHA-256 matches and that the symbol table belongs to
the same program. A failed or cancelled build writes only in the build folder.
When the host cancels, a build process the plugin has started may run on until
it is done.

### Platform (v1.7)

A runtime can report its platform as `target` in its status
(`runtime.connect`, `status`, `start`, `stop`). The format is `{os}-{arch}` in
lower case, for example `linux-arm` (WAGO PFC200) or `windows-x86_64`, at most
32 characters. The host passes it on as `target` in `compiler.build`, so the
program is built for the runtime it is connected to. Without `target` the
plugin builds for its default.

Both fields are optional. The OpenPLC adapter does not report a platform,
because OpenPLC compiles the program on the device. The Procerion adapter
cross-compiles with Zig for Linux platforms and refuses, at deploy, a program
for another platform than the runtime's.

### Package files (v1.8)

A compiler plugin can report in `capabilities.compile.package_files` which
files it can put in the program package next to the program. The host then
sends `files` in `compiler.build`: names (plain file names, unique) and paths.
The host sends only names the plugin has reported, and otherwise refuses the
build with `unsupported` before it starts, so an older plugin never silently
builds without the files.

The Procerion adapter reports the files the runtime takes in use at deploy
(see [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md)): `bus.json`,
`bus-bindings.json`, `knx-gateway.json`, `io.json`, `fieldbus.json`,
`hmi.json`, `plc-services.json`, `blackbox.json`, `symbols.json`,
`alarms.json`, `recipes.json` and `datasources.json`. The OpenPLC adapter
reports none.

```json
{"jsonrpc":"2.0","id":12,"method":"compiler.build","params":{"operation":"op-9",
  "toolchain":"procerion-strucpp","source":"C:/build/Main.st","output":"C:/build",
  "cache":"C:/cache","task":{"name":"MainTask","instance":"MainInstance","interval_ms":10},
  "target":"linux-arm","files":[{"name":"bus.json","path":"C:/build/package/bus.json"}]}}
```

### Helper processes (v1.9)

The status can hold `services`: processes the runtime runs for the program,
such as the KNX gateway (`knx-gateway`) and the HMI gateway (`hmi-gateway`).
Each has `state` (`running`, `restarting` – ended and started again after a
pause, `stopped`), `restarts` since the upload and `message` with why it last
stopped. The field is missing when the runtime runs none.

### Own I/O bus (v1.10)

The status can hold `io`: the modules on the runtime's own I/O bus, today the
K-bus on a PFC (`kind` = `kbus`). Each module has `position` (1 is the first
module after the controller), `label` (`750-459`, `2DI/2DO`), `number` (the
article number without the series; missing for simple digital modules, which
only report their channels), and where the data lies: `input_offset_bits`,
`output_offset_bits`, `input_bits`, `output_bits` from the start of each area.
The runtime reads the table when the bus is opened. The field is missing with
simulated I/O. Studio uses it in the device view ("Read from the device") and
checks its addresses against the offsets.

### Couplers (v1.11)

A Modbus TCP coupler such as the WAGO 750-362 is reported as a bus with `kind` =
`modbus`, `address` (`host:port`) and `sizes` (`input_word_bits`,
`output_word_bits`, `input_digital_bits`, `output_digital_bits`, the registers
0x1022–0x1025). The coupler reports the article number only for the word
modules (analogue and complex), so they have offsets and sizes 0; the digital
modules have their places after the word modules. When the coupler is the
runtime's own I/O, it is in `io`; couplers alongside (each in its own area) are
in `remote_io`. Only couplers that have answered are listed, and the list is
read again at each connection. Studio uses it in the device view ("Read
through the runtime").

### Device (v1.12)

The role `device` is for devices that run their own application, not a program
Studio has built, for example a building automation controller from another
vendor. The plugin reports `roles: ["device"]` and the capability `points`,
and often only `status` and `variables.read`.

- `runtime.connect` and `runtime.status` are used as before. `version`
  describes the device and its firmware. `state` is `RUNNING` when the device
  answers; it does not say whether the application runs. A device without a
  login gets empty `username` and `password`.
- `device.points{}` lists the points of the application as symbols: `{program,
  symbols, truncated}`. `program` is the identity of the application,
  `symbols` has the same format as the symbols of a build (opaque `address`),
  at most 4096, and each path appears once (case-insensitive). `truncated` says
  the device has more points than the list.
- The points are read with `runtime.read` (and `runtime.subscribe` when the
  plugin offers it) with `program` from the list. When the application has
  changed, the plugin answers `identity_mismatch`, and the host lists the points
  again.
- A reading can have `quality` (`good`, `uncertain`, `bad`) and `quality_text`
  (at most 256 characters), as the device itself judges the value. When the
  field is missing, the plugin says nothing about the quality; that is the case
  for all built programs. The host shows values that are not `good` with a
  warning.

```json
{"jsonrpc":"2.0","id":4,"result":{"program":"device:9f3c…","symbols":[
  {"path":"Ahu1.SupplyTemp","type":"LREAL","address":{"object":8388609}}]}}
```

Studio uses the point list instead of a build: Watch, trend and "Export symbol
table …" work as for a program, and the HMI gateway reads the points through the
same plugin. There is nothing to upload, and the package has no tool chain. A
device adapter may well only read, and decides itself how many points it asks
the controller for per call.

### Write and force (v1.5)

`variables.write` says the plugin offers `runtime.write`, and
`variables.write_modes` says what it can do:

| Mode | Means |
|---|---|
| `write` | Sets the value once; the program may write another value next scan |
| `force` | Locks the value until it is released, whatever the program assigns |
| `release` | Ends a force; the program controls the variable again |

```json
{"jsonrpc":"2.0","id":9,"method":"runtime.write","params":{
  "program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0","mode":"force",
  "targets":[{"path":"RES0.MAIN.SPEED","type":"INT","address":{"array":1,"element":4},"value":-20}]}}
```

```json
{"jsonrpc":"2.0","id":9,"result":{"program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0"}}
```

The targets are symbols from the build, with a value in the format
`runtime.read` gives ("Typed values"). `release` has no value. Each path can
appear once, and at most 64 targets per call. When the runtime runs another
program, the plugin answers `identity_mismatch` without changing anything. A
successful answer means the runtime has taken all targets; it may use them only
at the next scan, so the host reads the variables to see the values. The call
is not atomic: after an error any of the targets may have been applied.

A runtime cannot list which variables are forced, and a force stays when the
host disconnects. The host must therefore keep track of its forces itself.

OpenPLC v4 offers `force` and `release`, not `write`, because the debug
protocol's command 0x42 can only force and release
(`core/src/plc_app/debug_handler.c`; upstream `DEBUG_PROTOCOL.md` describes it
wrongly). The adapter checks the program's MD5 before each command, and checks
all targets before the first is sent. The runtime's answer 0x81 (unknown
address) gives `invalid_request`, 0x82 (queue full) gives `busy`, and 0x83 (no
program) gives `invalid_state`.

The Procerion Runtime offers `write`, `force` and `release`. Writes are queued
and applied by the scan thread between two scans (at once when the runtime is
stopped). A force is held in each task: after the inputs and the bus have been
copied in, and after the program's own assignment before the outputs are taken
out. It stays when Studio disconnects and over stop/start, and disappears when
a new program is uploaded. Stop still switches the outputs off. The runtime
logs each write with user and paths on stderr. A wrong length for the type is
refused before anything changes.

Studio offers force from Watch, not from the HMI gateway. It must be switched on
per connection, and each force is confirmed with the old and new value. Studio
logs each force and release in `.studio/audit/writes.jsonl` before it is sent,
and afterwards with the result. The log holds the time, runtime address, user
name, program identity, variable, old and new value, mode and result, but no
password or token. When the log cannot be written, nothing is sent. Studio
lists its forces and can release one or all. Before disconnecting, switching
connection or uploading, Studio warns, and when the user goes on anyway, the
forces are logged as `left_forced`.

### Errors (v1.4)

A plugin error is a JSON-RPC error with code `-32000`, a readable `message` and
an optional `data.kind` that tells the host what it can do next:

```json
{"jsonrpc":"2.0","id":7,"error":{"code":-32000,"message":"An upload is already running","data":{"kind":"busy"}}}
```

| `kind` | Means | Session |
|---|---|---|
| `unsupported` | The method, tool chain or runtime version is not supported | kept |
| `invalid_request` | The parameters are invalid, or the plan/operation is unknown | kept |
| `busy` | Another operation is running | kept |
| `invalid_state` | The runtime is in the wrong state, e.g. running during an upload | kept |
| `identity_mismatch` | The runtime runs another program than the request is about | kept |
| `artifact_mismatch` | The package has changed since the build or does not match the plan | kept |
| `failed` | The operation was carried out, but the runtime reported an error | kept |
| `not_connected` | No logged-in runtime session | ended |
| `authentication` | The login was refused or the session has expired | ended |
| `unavailable` | The runtime does not answer (network, TLS, timeout) | ended |

An error without `kind`, or with a `kind` the host does not know, is treated as
unclassified and ends the session, as all errors did before v1.4. Transport
failures (plugin crash, answer deadline, invalid framing) become the host's own
error type and are never sent over the protocol. `RpcError::ends_session` in
`crates/runtime` is the reference.

Studio keeps the connection and status when the error does not end the
session, and explains `identity_mismatch` in Watch by saying the build must be
uploaded. The HMI gateway only reconnects when the error ends the session.

## Planned

- Access control for `runtime.write` in the runtime itself
  (`capability_denied`).
- Source timestamps on readings from devices, `quality` in `runtime.update`,
  and writes to devices with a priority (see [INTEGRASJONER.md](INTEGRASJONER.md)).
- `compiler.describe()` (dialect, targets, types and ABIs), building a whole
  project instead of one ST file, and structured diagnostics and a source map
  instead of only a log.
- `runtime.rollback(operation)` and backup/recovery status in the plan; deploy
  of an artifact ID from `compiler.build` instead of a local path.
- The `converter` role: `convert.import{source, output}` from a vendor format to
  PLCopen XML / Studio project, and `convert.export` back, with a report of what
  could not be translated (see [INTEGRASJONER.md](INTEGRASJONER.md),
  "Migration"). The CODESYS import moves here.
- `debug.open(sessionId, artifactHash)` → a separate DAP channel.
- `vcs.status(projectRoot)` and `vcs.diff(paths)` as optional Git functions.

## Manifest and discovery

The package manifest (`package.toml`, schema 1) gives the executable per OS. The
HMI gateway finds a plugin from the symbol table's `runtime` and
`packages/<id>/package.toml`. Build support is declared with `[build]
toolchain` in the manifest, not from the package ID (see
[PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md)). A proposed production
manifest adds architecture, compatible API range, SHA-256, capabilities and
requested resources. The project refers to the plugin ID and a locked version;
installation paths are outside the project. Project content never starts a
plugin automatically. Installation is an explicit user action. The host only
starts an installed, trusted executable, without a shell.

## Errors, deploy and isolation

The error kinds are described under "Errors (v1.4)". `capability_denied` is
planned together with access control in the runtime, and `recovery_required`
together with rollback. No automatic retry of writing operations. When an
answer is lost during a deploy, the host never assumes the deploy failed or
succeeded. The answer deadline stops the plugin process, so the operation cannot
be asked about again; the user must check the runtime.

Process isolation keeps a plugin crash from directly taking the GUI down, but
it is not a sandbox. Manifest permissions are not security without
enforcement. Before third-party distribution, an OS sandbox or broker must limit
files, network targets, serial ports and process execution. A trusted local
lab plugin can run without this with an explicitly stated trust level. Secrets
are only sent when needed and are never logged. Credentials are not passed to
compiler or Git processes that do not need them.

A deploy must be bound to the device identity, the hash and an unchanged plan.
A missing rollback is shown concretely in the plan; it cannot be replaced by a
fictional promise of recovery. The audit log is stored locally without secrets.
Automatic flashing of a runtime is out of scope.
