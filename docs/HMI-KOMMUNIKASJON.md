# Communication between PLC and HMI · decision and protocol v1

Norsk: [HMI-KOMMUNIKASJON.nb.md](HMI-KOMMUNIKASJON.nb.md).

Status: decided in Studio 0.962.0 (first prototype). From 0.963.0 the gateway
reads through the generic plugin API (`runtime.read`, see
[PLUGIN-API.md](PLUGIN-API.md)). From 0.970.0 it subscribes with
`runtime.subscribe` when the runtime supports it. From 0.974.0 one gateway can
serve all the visualisations in a project, and one HMI per instance of a zone
template (`--project`). From 0.975.0 the gateway can also deliver the design, so
a native panel only needs the address. From 0.999.110 it serves the web page
itself, and from 0.999.112 it can run on the PLC, started by the Procerion
Runtime (see [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md), "HMI gateway on the
PLC").

Procerion runs the same Visu design as a native visu (egui), a web visu
(browser) and an Android visu. This document describes how all three talk to
the PLC, who owns the alarm state, and what remains.

## Decisions

| Question | Decision |
|---|---|
| Protocol between HMI and the PLC side | Our own **Procerion HMI gateway** with WebSocket and JSON. OPC UA and a Modbus server can be added later as extra outputs from the gateway, for third-party SCADA. |
| Owner of the alarm state | **The PLC owns the logic** (`Foundation.FB_ALARM` or Studio's alarm configuration, with acknowledgement as an input). **The gateway** sets time stamps, keeps an alarm journal and shares one common state with all HMIs. |
| Android | The web visu is packaged as an app (PWA or WebView), so web and Android share one code base. |
| Where the gateway runs | **Always as a separate process**, also with Procerion's own runtime. HMI traffic, many clients or a client that hangs must never be able to lock or delay the runtime. The gateway is also to talk to the CNC engine, so it does not belong inside either of them. |
| How the gateway reads the PLC | Through a **runtime plugin** with the plugin API (`runtime.read`), not with vendor-specific calls. OpenPLC was the first plugin; the Procerion Runtime and other PLCs connect with their own plugin without changes to the gateway. |

### Why a separate process

- **The runtime is real-time, the HMI is not.** The runtime must keep its cycle
  time however many panels are connected. In its own process the gateway can get
  a lower priority, its own memory limits, and crash without affecting control.
- **Several sources.** The gateway is to gather values from the PLC runtime, the
  CNC engine and asynchronous services on the PLC. Each source is its own plugin
  process the gateway reads from.
- **The cost is low.** Reading goes over local stdio or loopback. The gateway
  subscribes to the values with a fixed sampling interval (default 500 ms), or
  polls with the same interval when the runtime does not support subscriptions.
  The runtime answers short, bounded calls and never waits for an HMI.
- **Reading must not block the scan.** The runtime serves `runtime.read` from a
  snapshot taken between two scans, not by locking the process image while the
  answer is sent.

### Why not OPC UA, MQTT or Modbus directly

- **OPC UA:** browsers cannot speak OPC UA, so web and Android would need a
  gateway anyway. Rust support for Alarms & Conditions is immature.
- **MQTT:** needs a separate broker. Writing and acknowledgement fit poorly with
  publish/subscribe.
- **Modbus TCP:** has no text, time stamps or events. It is only relevant as an
  output towards other vendors' HMIs.
- **WebSocket:** works the same in a browser, Android and Rust. The gateway uses
  Procerion's runtime plugins. The clients need not know which PLC is behind it.

## Architecture

```
 PLC runtime                 Runtime plugin        PLC machine                    Operator panels
┌──────────────────┐ vendor     ┌────────────┐ stdio ┌────────────────────────┐ WS ┌─────────────────┐
│ Procerion        │ protocol   │ procerion- │ JSON- │ procerion-hmi-gateway  │◄──►│ procerion-visu  │
│ Runtime /        │◄──────────►│ runtime-   │ RPC   │  · reads the sources   │    │ (native)        │
│ OpenPLC v4       │            │ adapter …  │◄─────►│  · sends changes       │◄──►│ Web visu (HTML) │
│ FB_ALARM ...     │            └────────────┘       │  · owns alarm state    │    │                 │
└──────────────────┘                                 │  · alarm journal (JSONL)│◄─►│ Android (PWA)   │
 CNC engine (planned) ◄──── own plugin ─────────────►└────────────────────────┘    └─────────────────┘
```

- **Source.** The gateway starts the runtime plugin as a separate process. When
  the runtime reports `variables.subscribe` and the symbols are within
  `max_symbols`, the gateway subscribes with `runtime.subscribe`. Each update
  wakes the gateway at once, so changes reach the HMIs without waiting for the
  next interval. Otherwise the gateway reads with `runtime.read` each interval.
  When the subscription ends with an error, for example because another program
  was uploaded, the gateway shows the error and tries again after at least one
  second. The plugin is chosen from the symbol table (see below). To test
  without a PLC, the gateway can read a snapshot file with signal values in the
  same format the Visu player uses.
- **Which signals are published.** Only paths the design binds to: widget
  bindings and table and alarm rows. All other signals in the PLC are kept out.
  With a symbol configuration on the PLC, the runtime also limits what the
  gateway may reach.
- **Several HMIs.** With `--project` the gateway reads the project file from
  Studio. Each visualisation becomes one HMI, and a zone template becomes one
  HMI per instance with `{parameter}` replaced. The HMIs are identified by the
  HMI id from Studio, for example `reception` or `zone-2`. The gateway reads the
  union of all signals once (one subscription to the runtime). Each client gets
  only the values and alarms of its own HMI. An alarm shown on several HMIs, for
  example both at reception and in the zone, has one shared state.
  Acknowledgement applies to the alarms of the HMI that acknowledges. Up to 64
  clients at a time.
- **Symbol table.** Studio exports the symbols of a build with **Watch → Export
  symbol table …** (`symbols.json`: runtime id, program identity and symbols
  with opaque addresses, see [PLUGIN-API.md](PLUGIN-API.md)). The table must be
  exported again after each change to the program. The plugin refuses to read
  when the program identity does not match. On the PLC the runtime makes the
  table itself (`hmi-symbols.json`).

## Protocol v1

The frame is JSON text messages over WebSocket, at most 256 KiB per message.
Each message has the field `type`. Unknown fields and message types are refused.
The default port is 8790.

### Client to gateway

| Message | Meaning |
|---|---|
| `{"type":"hello","protocol":1,"client":"procerion-visu 0.962.0","token":"…","hmi":"zone-2","design":true}` | Must be the first message and come within 5 s. `token` is required when the gateway is set up with a token. `hmi` (from 0.974.0) chooses the HMI. The clients take the id from the path in the address, `ws://plc:8790/zone-2`. The field can be left out when the gateway serves only one HMI. Otherwise, or for an unknown id, the gateway answers with `error` and a list of the HMIs. `design:true` (from 0.975.0) asks the gateway to send the HMI's design after `welcome`. Older gateways refuse the field. |
| `{"type":"acknowledge"}` | Acknowledges all unacknowledged alarms in the client's HMI. The PLC's own alarms (rows marked `plc`) are acknowledged by the gateway writing TRUE to `_Ack`; when it cannot (the gateway only reads, the PLC is not reached, or the runtime refuses the write), the client gets `command_result` with `id` 0, `ok:false` and the reason (from 0.999.203). When the write succeeds, no answer comes: the alarm list shows the PLC's state. |
| `{"type":"history","after":12}` | The PLC's alarm history (from 0.999.199) for the alarms the HMI shows (rows marked `plc` in the alarm lists). `after` is the last `seq` the client has; 0 gives what the gateway has (at most 500). The answer is `history`, and after it the client gets each new event. An older gateway closes the connection on an unknown message, so the clients send it only when the version in `welcome.server` is 0.999.199 or newer. |
| `{"type":"life"}` | Signs of life for the edge around the HMI (LifeEdge, from 0.999.248). After this message the gateway sends `life` to the client every 250 ms. The clients send it only when `welcome.server` is 0.999.248 or newer, because an older gateway closes the connection on an unknown message. |
| `{"type":"login","name":"ola","password":"…"}` | Logs an operator in on this connection with a user of the runtime (from 0.999.273, only when the design has `login`). The gateway checks the name and password with the runtime (`runtime.users.verify`) and answers with `session`. Five wrong logins in a row make the connection wait 30 s, and after 20 wrong logins within a minute the whole gateway waits. The clients send it only when `welcome.server` is 0.999.273 or newer. |
| `{"type":"logout"}` | Logs the operator out; the answer is `session` without a user. |
| `{"type":"pin","pin":"…"}` | Logs an operator in with a PIN alone (from 0.999.274, only when the design's `login` has `pin`). The gateway checks it with the runtime (`runtime.users.verify` with `pin`, runtime v0.76.0) and answers with `session`, as for `login`. A wrong PIN counts as a wrong login. |
| `{"type":"active"}` | The operator touched the panel: the login lasts from now (from 0.999.274). The clients send it at most every 20 s while someone is logged in. No answer. |
| `{"type":"command","id":7,"path":"Main.Pump","action":"toggle"}` | A command button (from 0.999.41). `action` is `set`, `reset`, `toggle`, `press`, `release`, `value` (then with `"value":"21.5"`) or `input` (from 0.999.42: a value the operator typed for a Numeric with operator input, accepted only as a number within the design's min/max and, from 0.999.52, with the design's allowed characters). An input marked as password/PIN is never published in `values`, and the journal and the answer show `****` instead of the value. The gateway writes only what the HMI's design declares for the path: the same kind, and for `value` the same value as in the design. `toggle` writes the opposite of the last value read. The answer is `command_result` with the same `id`. |

### Gateway to client

| Message | Meaning |
|---|---|
| `{"type":"welcome","protocol":1,"server":"…","source":"org.procerion.runtime tls://…","writes":true}` | The answer to `hello`. When the gateway serves several HMIs, `source` ends with ` · <HMI name>`. `writes:true` (from 0.999.41, only when the gateway runs with `--allow-writes`) means that the command buttons write. |
| `{"type":"command_result","id":7,"ok":true,"message":"Main.Pump := TRUE"}` | The outcome of a `command`. With `ok:false`, `message` explains why (read-only gateway, not declared in the design, PLC unavailable, an error from the runtime). `id` 0 is an acknowledgement of PLC alarms that did not go through (from 0.999.203); older clients show it as a failed command. |
| `{"type":"status","online":true,"message":"Connected"}` | Whether the gateway reaches the PLC source. Sent when the state or the text changes. With a subscription the text is `Connected (subscription, 500 ms)`, and `Connected (subscription, 500 ms; 3 samples missed)` when the runtime did not manage all samples, so short pulses can be missing. The text is meant for display, not for parsing. |
| `{"type":"values","full":true,"values":{"Tank.Level":"63.0","PV.History":[1,3,2]}}` | `full:true` is the whole picture. Then come `full:false` messages with only the changes. `null` means that the signal is no longer available. |
| `{"type":"alarms","alarms":[{"binding":"Tank.High","label":"Tank high","severity":"high","since":"14:27:18","status":"active"}]}` | The whole alarm list. Sent at each change. |
| `{"type":"design","index":0,"count":3,"text":"{\"canvas\":…"}` | Only to a client that sent `design:true`, right after `welcome`. The design is JSON text split in parts of at most 64 KiB, so each message stays below 256 KiB. The parts come in order, and together they are the design with `{parameter}` already replaced. At most 16 MiB. |
| `{"type":"history","available":true,"full":true,"events":[{"seq":3,"time_ms":1765101600000,"binding":"Main.Alarm_TankHigh_Active","alarm":"TankHigh","event":"raised","severity":"high","message":"Tank high"}]}` | Only to a client that has sent `history`. Oldest first; `full:true` replaces what the client has, otherwise the events are added. `binding` is the alarm row's `_Active` path, so the client shows the row's message in its own language; `suppressed` (changes left out because there were too many in a minute) has none. `available:false` with `message` when there is no history (a runtime older than v0.43.0, not connected, the HMI has no PLC alarms). The gateway asks the runtime (`runtime.alarms.history`) every 5 s while a client shows the history, and right after an alarm change. |
| `{"type":"life","seq":42,"scans":183402,"age_ms":120,"limit_ms":2000}` | Sent only to a client that has sent `life`. `seq` starts at 1 and grows by one for each message to this client. `scans` is the cycle counter the runtime last reported (plugin API v1.34, `runtime.subscribe` with `heartbeat`). `age_ms` is the time since the counter last changed, and `limit_ms` is the limit: 3 × the read interval, at least 2000. When the gateway has no counter, `scans` is missing and `message` explains why: a snapshot source, a runtime older than v0.64.0, no connection, or an ended subscription. The client judges for itself, with its own clock. The edge breathes as long as the messages come in order and the counter is younger than the limit. When the limit passes, the edge goes still and grey. This also happens when the gateway freezes or the connection disappears. |
| `{"type":"session","user":"ola","role":"operator"}` | Who is logged in on this connection: after `login` and `logout`, and when the gateway logs the operator out by itself after the design's time without a write or an acknowledgement. Without `user` nobody is logged in, and `message` says why (wrong name or password, too many attempts, logged out after 5 min without use). |

On an HMI whose design gives some pages a role (`login.pages`, from 0.999.274), a client gets the values and alarms of those pages only while it is logged in with that role or more. After `session` the gateway sends `values` and `alarms` anew (both `full`), and the alarm history when the client asked for it, so a logout takes the values away again. A value that a page for everyone or a widget on every page also shows stays open.
| `{"type":"error","message":"…"}` | A fatal error, for example a wrong protocol, a refused token or too many clients. The connection is closed afterwards. |

Values are text or number series, in the same form as the signal files the Visu
player reads. Existing bindings therefore work unchanged.

## Alarm model

An alarm is identified by the signal path and the message text from the alarm
list's rows in the design.

| Status | When |
|---|---|
| `active` | The signal is on and not acknowledged. |
| `cleared` | The signal is off again, but the alarm is not acknowledged. |
| `acknowledged` | Acknowledged while the signal is still on. |
| (removed) | The signal is off and the alarm is acknowledged. |

When an alarm that stands as `cleared` becomes active again, it gets a new time.
Acknowledgement applies to all HMIs, because the gateway owns the state. When the
gateway is unavailable, each HMI tracks the alarms locally as a fallback.

The transitions are written to the journal (`--journal alarms.jsonl`), one JSON
line per event. The journal is rotated at 10 MiB.

```json
{"time":"2026-11-15 22:08:24","event":"acknowledged","binding":"Pump","label":"Pump fault","severity":"medium","by":"procerion-web-visu (127.0.0.1:57402)"}
```

### Alarms owned by the PLC

`Foundation.FB_ALARM` and the variables of Studio's alarm configuration
(`Alarm_<Name>_Active`, `_Unacked`, `_Ack`) have what the model needs:

- `Active` together with `Unacknowledged` gives the statuses directly:
  - `Active` and `Unacknowledged` give `active`.
  - Only `Unacknowledged` gives `cleared`.
  - Only `Active` gives `acknowledged`.
- `Acknowledge` is edge-triggered, so the gateway can acknowledge by pulsing it.

Alarm list rows from the alarm configuration (marked `plc`, from 0.999.196)
mirror the PLC's state, and acknowledgement is written to `_Ack`, so it holds
across restarts of the HMI or the gateway.

## Security

- **Where the gateway listens.** By default only on `127.0.0.1`. Other addresses
  need `--token-file` with at least 16 characters (on the PLC the runtime makes
  the token).
- **Encryption.** Protocol v1 is **unencrypted** (`ws://`). Over a network it
  should only be used on a trusted network or through a TLS proxy or SSH tunnel.
  The gateway writes a warning at start-up.
- **What the HMIs can do.** Acknowledge alarms, and from 0.999.41 run command
  buttons. Writing is off by default: the gateway must be started with
  `--allow-writes`, which needs `--token-file`. Only writes the design declares
  (path, kind and value) are accepted; the HMI cannot send arbitrary values. Each
  command is logged in the journal (`"event":"command"`, who, path, value and
  outcome). The runtime writes once (`write`, not `force`), so the program owns
  the variable again in the next cycle.
- **Limits.** A client that falls behind is disconnected instead of building a
  queue.
- **Runtime password.** Read from the environment variable
  `PROCERION_RUNTIME_PASSWORD`, never from arguments or files. With a password
  the endpoint must use `https://` or `tls://`. A device plugin without login
  (plugin API v1.12) gets neither password nor user name, and then the endpoint
  can be the device's address. `--username` is optional.

- **Operator login** (from 0.999.273). A design with `login` (Operator login in the ribbon's Visu tab) lets operators log in on the panel as users of the runtime. A write needs the role its button, value or row names, else the design's role (operator by default), and acknowledging needs the design's role unless that is switched off. The gateway checks this on every write; the panels only ask for a login first. The operator is logged out after the design's time without a write or an acknowledgement (5 min by default, 0 = never). The journal names the user with each write (`"by":"ola · panel (address)"`) and logs `login`, `login_failed` and `logout` with the name only, never the password. On the PLC the gateway checks logins as the HMI service (runtime v0.75.0 or newer); a gateway on a PC must log in to the runtime as an administrator. Login comes in addition to the access token, never instead of it.
- **Pages, PINs and activity** (from 0.999.274). A page with a role keeps its values from every client that is not logged in with that role, and a write to such a value needs the role too; the panels show a lock instead of the page. A PIN is 4 to 8 digits, unique per user and kept by the runtime only as an HMAC under a key of its own; after ten wrong PINs in a minute the runtime takes no PIN for a minute, in addition to the gateway's limits. A touch on the panel keeps the login alive (`active`), so an operator who only looks is not logged out.

## Use

```
# All the visualisations in a project, with a signal file as the source
procerion-hmi-gateway --project plant.procerion --snapshot signals.json --journal alarms.jsonl
#   ws://127.0.0.1:8790/reception   Reception
#   ws://127.0.0.1:8790/zone-1      Zone 1  …

# Without a PLC, with a signal file as the source
procerion-hmi-gateway --design visu.json --snapshot signals.json --journal alarms.jsonl

# Against a runtime
set PROCERION_RUNTIME_PASSWORD=…
procerion-hmi-gateway --design visu.json --symbols symbols.json ^
    --endpoint tls://plc:7400 --username operator --ca ca.pem ^
    --adapter procerion-runtime-adapter.exe ^
    --listen 0.0.0.0:8790 --token-file token.txt --journal alarms.jsonl
```

Without `--adapter` the gateway takes the plugin from
`packages/<runtime id>/package.toml`, either in the folder `--packages` points to
or in `packages` next to the gateway. The plugin must report `variables.read`
for the connected runtime; otherwise reading does not start.

`--project` and `--design` can be used with both sources. At start-up the
gateway prints the address of each HMI. The design (`visu.json`) is the Native
Rust export from the Visu Designer. It is served as the HMI `visu`. The gateway
uses it to know which signals to publish and which alarms exist.

How the clients connect:

- **Native:** `procerion-visu visu.json ws://plc:8790` (or
  `ws://plc:8790/zone-2` when the gateway serves several HMIs), with
  `PROCERION_HMI_TOKEN` set when needed, or **Connect to gateway…** in the tool
  bar. Without a design file, `procerion-visu ws://plc:8790/zone-2` fetches the
  design from the gateway. So does **Load the design from the gateway** in the
  Connect dialog.
- **Web:** open `http://plc:8790/` in a browser; the gateway serves the page
  for each HMI and asks for the token. An exported HTML page has the field
  **Connect to gateway** at the top and uses the design it was exported with.

## Remaining

1. WSS in the gateway and `wss://` in the clients. A web visu served over HTTPS
   cannot open `ws://`.
2. Users and roles in the gateway.
3. Acknowledgement of single alarms (`"alarms":[…]` in `acknowledge`).
4. Keeping the gateway's own alarm state across restarts (alarms from the alarm
   configuration already live in the PLC).
5. Reading from several sources at once (PLC runtime, CNC engine, asynchronous
   services).
6. Android: package the web visu as a PWA or WebView app.
7. Optional outputs: an OPC UA server and a Modbus slave for third-party SCADA.
