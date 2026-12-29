# Writing an extension

Norsk: [WRITING-AN-EXTENSION.nb.md](WRITING-AN-EXTENSION.nb.md).

This page is for developers who want Procerion to work with their device,
runtime or tool. It walks from the working example to a package other people
can install. The reference pages are [PLUGIN-API.md](PLUGIN-API.md) (the
protocol), [INTEGRASJONER.md](INTEGRASJONER.md) (terms and levels),
[UTVIDELSER.md](UTVIDELSER.md) (how Studio installs packages) and
[PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md) (the manifest).

## What you can make

An extension is a **package**: a folder with `package.toml` and the files it
names. Studio itself is never rebuilt, and nothing is loaded into Studio's
process.

| Part | What it does | Runs |
|---|---|---|
| Device adapter (role `device`) | Lists the points of a device that runs its own application and reads them. Studio shows them in Watch, trends and the HMI gateway. | Own process, started by Studio and the HMI gateway |
| Runtime adapter (role `runtime`) | Connects to a PLC runtime, starts and stops it, uploads programs, reads, writes and forces variables. | Own process, started by Studio |
| Compiler (role `compiler`) | Builds the ST that Studio generates into a program for your runtime. | The runtime adapter's process |
| Tool | A program with its own window for settings Studio does not cover, started from Studio with the device's address. | Own process |
| Import from a design tool (`scope = "design"`) | Reads the I/O cards and channels of an electrical design for the device view. | Own process, started for each import |
| Analysis for the scope (`scope = "analysis"`) | Works out something from the scope's samples; Studio draws it as panels in the user's views. | Own process, started when a view uses it |
| Measuring instrument for the scope (`scope = "instrument"`) | Reads an instrument; its measurements are channels beside the PLC's. | Own process per instrument, while it is connected |
| Extension on the project (`scope = "engineering"`) | Reads the open project, hears when it changes, proposes changes the user takes in, and reads, checks and writes the settings files of devices that are not PLCs, such as protection relays. | Own process, started by the user or when its settings are opened |
| Help pages | Pages in Studio's help under *Extensions*, opened with F1 on their keys. | Read by Studio |
| Bus driver | Drives a fieldbus for the Procerion Runtime on the PLC. | Own process on the PLC, see [FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md) |
| Service for the PLC (`kind = "service"`) | A program the Procerion Runtime runs beside itself on the PLC, with the variables the program gives it, for example an integration with another system. | Own process on the PLC, see below |

Adapters, compilers and tools can be written in any language. The examples are
in Rust because the plugin API's types and client are Rust crates under the MIT
License.

## Start from the example

The repository has a complete, working example under the MIT License:

- `examples/adapters/example-device/`: a device adapter for a simulated air
  handling unit (`src/lib.rs`, with comments on each step), the process that
  Studio starts (`src/main.rs`), a small tool (`src/bin/example-tool.rs`) and a
  test that starts the adapter the way Studio does (`tests/host.rs`).
- `examples/packages/integration-example/`: the package around it:
  `package.toml`, help pages in `help/`, and `build.mjs`, which builds the
  adapter and the tool into `bin/`.

Try it first:

```sh
cargo test -p example-device-adapter
node examples/packages/integration-example/build.mjs
```

Then install the package in Studio (see "Install and try" below), add the
device *Example controller* with the address `demo`, and open Watch.

To make your own:

1. Copy both folders out of the repository.
2. Rename the crate and the binaries, and give the package an ID of your own,
   for example `com.yourcompany.controller`. IDs starting with `org.procerion`
   are for the Procerion project.
3. Point the plugin API dependency at the Procerion repository instead of the
   relative path. The crates are not published on crates.io, so use git with
   a release tag:

   ```toml
   [dependencies]
   plc-runtime-client = { git = "https://github.com/<owner>/procerion", tag = "<release>" }
   serde_json = "1"
   ```

4. Implement the `Device` trait in `lib.rs` for your protocol and replace
   `Simulated` in `main.rs`. The rest of the adapter (handshake, point list,
   identity check, errors) can stay as it is.

## The package

`package.toml`, schema 1. The fields Studio checks:

```toml
schema_version = 1
id = "com.yourcompany.controller"     # letters, digits, '.', '-' and '_'
name = "Your controller"
version = "1.0.0"
kind = "integration"                  # "integration" for a device adapter, "runtime" for a runtime adapter
status = "integration-ready"          # with kind "runtime": "adapter-ready"
libraries = []

[executables]                         # the adapter per operating system, inside the package
windows = "bin/your-adapter.exe"
linux = "bin/your-adapter"

[[devices]]
id = "controller"
name = "Controller"
vendor = "Your company"
category = "Building automation"
version = "1.0"
description = "What Studio offers for this device."
support = "engineering-integration"   # with kind "runtime": "control-adapter"
default_endpoint = "192.168.1.10"

[[tools]]                             # optional
id = "admin"
name = "Controller settings"
models = ["controller"]
arguments = ["--endpoint", "{endpoint}", "--device", "{device}", "--language", "{language}"]

[tools.executables]
windows = "bin/your-tool.exe"
linux = "bin/your-tool"
```

- Texts in other languages go in `[i18n.<code>]`, `[devices.i18n.<code>]` and
  `[tools.i18n.<code>]`; see [UTVIDELSER.md](UTVIDELSER.md).
- An integration package cannot declare languages, objects or a build chain:
  the device has its own application. A runtime package declares what Studio's
  editors may offer in `[devices.editor]` and its build chain in `[build]`
  (see [PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md)).
- `{endpoint}`, `{device}`, `{project}` and `{language}` are the only
  placeholders in tool arguments. Studio never passes a password to a tool.
- A tool with a window can look like the Studio that starts it: the environment
  variable `PROCERION_THEME` (Studio 0.999.356 or later) holds the colours of the
  chosen theme, `light` or `dark` and then `;name=#rrggbb` for `toolbar`, `panel`,
  `editor`, `accent`, `muted`, `text`, `border`, `selection`, `error`, `warning`,
  `success` and `on_accent`. Ignore names you do not know. This holds for tools of a
  device, setup tools and tools for the project.
- Help pages: `help/<language>/<ID>.md` with `title`, `category: extensions`
  and `keys`; English should always be there. See "Help pages in an extension"
  in [INTEGRASJONER.md](INTEGRASJONER.md).
- Everything in the package folder is installed, so keep sources and build
  output elsewhere. Limits: 512 files and 64 MiB.

## The adapter

The adapter is a process that reads JSON-RPC 2.0 requests on stdin and writes
answers on stdout, each message framed with `Content-Length: <bytes>\r\n\r\n`
(at most 1 MiB). Studio sends one request at a time and waits up to 20 seconds
for the answer. Stdout is only for protocol messages; write logs to stderr, and
never log passwords or other secrets.

The exchange for a device adapter:

1. `plugin.initialize`: answer the API version you implement, `roles`
   (`["device"]`) and `capabilities`. Announce only what you implement; a
   missing capability is false, and Studio only calls what you announce.
2. `runtime.connect`: the user's address (`endpoint`) and, for devices with a
   login, user name and password. Answer a status (`Snapshot`).
3. `device.points`: the points as symbols (`path`, IEC `type`, and an
   `address` that only your adapter understands) and `program`, an identity of
   the device's application. When the application changes, the identity
   changes, and Studio lists the points again.
4. `runtime.read`: values for the symbols Studio asks for, in the same order,
   with `quality` (`good`, `uncertain`, `bad`) when the device says something
   about it.
5. `runtime.status`: called now and then to see that the device still answers.

Errors are JSON-RPC errors with `data.kind` (`unavailable`, `not_connected`,
`identity_mismatch`, `invalid_request`, `unsupported` …). The kind tells Studio
whether to keep the connection or connect again; see "Errors (v1.4)" in
[PLUGIN-API.md](PLUGIN-API.md).

A runtime adapter uses the same transport and answers more methods: start and
stop, deploy (`runtime.prepare`/`commit`/`operation`), `runtime.write`,
`runtime.subscribe`, and `compiler.build` when it builds. Studio checks the ST
source locally before it builds, so `[build] toolchain` must be one of the
names Studio knows today (`procerion-strucpp`, `openplc-v4`); your adapter does
the build itself. Start from the methods in [PLUGIN-API.md](PLUGIN-API.md) and
announce them one at a time.

### Other languages

Nothing in the protocol is tied to Rust. The machine-readable contract is
[`plugin-api/v1/plugin-api.schema.json`](plugin-api/v1/plugin-api.schema.json),
with examples and negative cases in
[`plugin-api/v1/examples.json`](plugin-api/v1/examples.json). Check your
messages against the schema in your own tests.

## Test

- Unit tests call the adapter's `dispatch` directly (see `src/lib.rs` in the
  example).
- `tests/host.rs` starts the built adapter with `RpcClient`, the client Studio
  and the HMI gateway use. It checks the handshake, the point list, the replies
  and the error kinds the way Studio will. Keep a test like it.
- Then try the package in Studio: Watch, trends, an HMI page with the points,
  and what happens when the device disappears.

## Install and try

1. Build the package so its executables are in place (`build.mjs` in the
   example).
2. In Studio: **Extensions** → **From a file** → **Install from a folder (package.toml)…**, read
   what it holds and confirm that you trust the source (the package has programs).
3. **Install** copies it to your package folder: `Documents/Procerion/Packages` in your home
   folder, or the folder in `PROCERION_PACKAGES`. **My package folder** in the same menu opens it.
4. Add the device with **Add device**. A device adapter's points appear in
   Watch; a tool is under **Tools → Open in …**.

Install again to replace it with a new version; close the windows that use it first.

## What the extension page shows

`store.toml` beside `package.toml` (Studio 0.999.364) tells the person choosing an extension what
it is. It is a file of its own because an older Studio refuses unknown fields in `package.toml`,
and it can be left out: the page then shows what the manifest has.

```toml
category = "engineering"   # scope, plc, engineering, motion or runtime; else it is under Other
icon = "plc"               # power, step, air, car, phone, house, drawing, mill, plc, or an icon of a scope view
publisher = "Example AS"
license = "MIT"
homepage = "https://example.org/extension"
studio = "0.999.364"       # the oldest Studio it works with
summary = "Settings of the Example relay in the project."

[i18n.nb]
summary = "Innstillingene til Example-releet i prosjektet."
```

The summary is one sentence of at most 200 characters. The longer description on the
extension's page is that of its service or first tool.

## A service for the PLC

A package with `kind = "service"` and `status = "service-ready"` brings a program for the PLC
(runtime v0.79.0 or newer, plugin API v1.44). Home Assistant is one:
`packages/org.procerion.homeassistant` with its program in `extensions/homeassistant`, and Apple
Home another: `packages/org.procerion.homekit` with `extensions/homekit`, a HomeKit bridge that
listens on a port of its own and keeps its pairings in the service's data folder (`--data`).

```toml
schema_version = 1
id = "org.example.weather"
name = "Weather station"
version = "0.1.0"
kind = "service"
status = "service-ready"

[service]
program = "weather-service"     # without .exe
description = "Gives the program the weather station's values."
```

Put the program, built for each platform, in `bin/service/<platform>/` (`linux-arm` for the
WAGO PFC200, `windows-x86_64` for the runtime Studio starts with **Simulate**), with the files it
needs (at most one folder deep). The package's id and version are the extension's on the PLC.

A program package uses the service through `services.json`: its id, the lowest version it
needs, its configuration (any JSON, given to the service as it is), the names of the PLC's
secrets it gets, and the variables it reads and writes. Before an upload Studio installs the
extension when the PLC lacks it or has an older version than the package, and the runtime
checks that each service is installed and that its variables are in the program before it
replaces the running one.

The runtime starts the program with `--config`, `--symbols`, `--data` (a folder of its own that
stays between uploads), `--endpoint`, `--username`, `--adapter` and `--ca`, its login secret in
`PROCERION_RUNTIME_PASSWORD` and each secret in `PROCERION_SECRET_<NAME>`. `plc_runtime_client::
service` (MIT) reads them and keeps the connection: `Arguments::from_env()`, `config()`,
`secret(name)` and `Link`, which logs in through the runtime adapter, keeps the values of the
service's variables and writes. The login reads only the service's variables and writes (never
forces) only those it writes; a symbol configuration limits it further. The service is
restarted when its extension is installed again or a secret it gets changes, and stopped when a
program without it is uploaded. What it writes on stderr is in the runtime's log. From runtime
v0.83.0 the runtime logs a service's successful writes as a count at most every ten minutes
(failed writes at once), so a service may write measured values as often as they change.
From runtime v0.84.0 the runtime also keeps the last 300 lines a service wrote on stdout and
stderr, across its restarts, with its own notes of each exit: in Studio, **Log …** beside the
service in the runtime card (role Engineer; `runtime.services.log` in the plugin API). Write
one line for each thing the user may need to follow, such as a device that connects or refuses
a command.

### The setup tool

A service is set up in its own window, not in Studio (Studio 0.999.294 or newer). The package
names a setup tool for the computer Studio runs on:

```toml
[service.setup]
executables = { windows = "bin/setup/windows-x86_64/weather-setup.exe", linux = "bin/setup/linux-x86_64/weather-setup" }
arguments = ["--setup", "{setup}", "--language", "{language}"]
build_arguments = ["--build", "{setup}", "--language", "{language}"]
```

The placeholders are `{setup}` (a folder Studio makes for the tool), `{language}` and `{device}`.
**Add object → Extension on the PLC …** lists the extensions that have a setup tool; the tree
row under the PLC opens the window again. Studio and the tool talk through files in the folder,
each written whole (a temporary file renamed); `plc_runtime_client::extension_setup` (MIT) has
the types and `read`/`write`:

- `setup.json` (from Studio): the extension's id, the device, the language and the setup the
  project keeps for it (any JSON; `null` the first time).
- `variables.json` (from Studio, written again when the program changes): the program instance
  the setup belongs to, whether the list comes from a build, and the variables with their type
  and comment. A path without a dot belongs to the instance (`ProgramVariables::full_path`).
- `result.json` (from the tool): the setup to keep, a one-line summary for the tree, the
  `ServiceUse` for `services.json` (or none), problems that stop the build, and notes.

In the window the tool writes `result.json` after each change, and Studio takes it into the
project (it shows as unsaved). A setup of `null` removes the extension from the PLC. When it
builds, Studio runs the tool once with `build_arguments` and waits for `result.json` (at most
30 seconds); its problems stop the build. The tool closes when the folder is gone.
`extensions/homeassistant-setup` is a complete example.

A tool may also offer a command on a variable (Studio 0.999.295):

```toml
[service.setup.offer]
label = "Show in Weather"
types = ["REAL", "LREAL"]       # empty or left out: every type

[service.setup.offer.i18n]
nb = "Vis i Weather"
```

Studio puts the command in the menu of a variable in the ST editor, the symbols panel and
Watch, when the PLC has the Procerion runtime. It finds the variable among the program's (a
name in a program a task calls, or a global one), opens the tool (or uses the open one) and
writes `offer.json`: a `seq` that grows with each offer and the variables, named as in
`variables.json`. The tool takes each `seq` once, also when it starts with the file there,
adds what it can or shows where the variable already is, and brings its window to the front.

## A tool for the project

A package of `kind = "tools"` (status `tools-ready`, Studio 0.999.321) has only tools, no
device, adapter, build or service. A tool with `scope = "project"` belongs to the whole project:
Studio lists it under **Tools** in the project tree and keeps its data in the project file
(`[information.tools."<package>/<tool>"]`, project schema 17). The package `org.procerion.cnc`
keeps its CNC tool's data there (the machine and the G-code program). A service package may carry project
tools too: `org.procerion.cnc` is one since the CNC engine (its tool is also the engine's setup tool).

~~~toml
[[tools]]
id = "cnc"
name = "CNC"
scope = "project"
arguments = ["--data", "{data}", "--language", "{language}"]
executables = { windows = "bin/procerion-cnc.exe", linux = "bin/procerion-cnc" }
~~~

`{data}` is a folder Studio makes for the tool (`plc_runtime_client::project_tool`, MIT):

- `data.json`: the tool's stored data, `null` the first time, with the project's name and
  the language.
- `result.json`: the tool writes it whole whenever its data changes (a JSON object without
  `null` values, at most 4 MiB, and a one-line summary for the project tree). Studio keeps it
  in the project, which becomes unsaved.
- `build.json`: the project's last build (program id and variables), when there is one.

The tool closes when the folder is gone: Studio removes it when the project closes. Studio
never reads the data itself. A template can start a project with the tool:
`tools = ["<package>/<tool>"]` in template.toml.

## An import from an electrical design tool

A tool with `scope = "design"` (Studio 0.999.349, also in a package of `kind = "tools"`)
reads the project file of an electrical design tool and gives Studio its PLC part. The package
`org.procerion.openecraft` does it for OpenECraft; another ECAD tool needs only a package of
its own, Studio is not changed.

~~~toml
[[tools]]
id = "import"
name = "OpenECraft"
scope = "design"
files = ["oec", "oecproj"]
folders = ["oecproj"]
arguments = ["--input", "{input}", "--output", "{output}", "--language", "{language}"]
executables = { windows = "bin/windows-x86_64/procerion-openecraft.exe" }
~~~

`files` are the file extensions offered in **Import electrical design…**. Studio starts the
program without a window with the chosen file as `{input}` and waits at most two minutes. The
program only reads that file and writes `{output}`, a `Design` as JSON
(`plc_runtime_client::electrical`, MIT, format 1): stations with their I/O cards in slot order,
and per card its order number, tag and channels (direction, number on the card, name, function
text). It exits with 0; on an error it writes one sentence to stderr, which Studio shows.

Studio also looks for these files in the project folder, and runs the program again when the
file was saved, to tell the user that the PLC part changed (Studio 0.999.351). `folders`
(optional) names those of `files` whose design is the whole folder the file stands in: every
file there then counts, except hidden ones.

The IDs are the design tool's own and must stay the same from one export to the next: the
project remembers which module and variable each became, and the next import shows only what
changed. Studio computes the addresses from the modules; the design's address is only shown.
A `.json` file in this format can be chosen without any package.

## An analysis for the scope

A tool with `scope = "analysis"` (Studio 0.999.357, also in a package of `kind = "tools"`) works
out something from the samples of the scope. It has no window: Studio starts it, sends samples and
draws the answer in its own theme, as panels the user places in a view. The package
`org.procerion.power` (`extensions/power`) is one: phasors, sequence components and power quality;
`org.procerion.control` (`extensions/control`) is a smaller one: the step response of a loop.

~~~toml
[[tools]]
id = "power"
name = "Power analysis"
scope = "analysis"
arguments = ["--language", "{language}"]
executables = { windows = "bin/power.exe", linux = "bin/power" }
~~~

Studio writes one JSON object per line to stdin and reads one per line from stdout
(`plc_runtime_client::analysis`, MIT, format 3); stderr is free for messages while developing.

- `{"describe":{"format":3,"language":"en"}}` is answered with `{"description":{…}}`: the
  `inputs` (`id`, `name`, `hint`, `required` and `usual_names`, lower-case letters and digits,
  from which Studio proposes channels), the `settings` (`choices`, or a number with a `range`),
  the `panels` (`id`, `name`) and the `views` it suggests, each with a layout of its own panels and
  the scope's (`scope.time`, `scope.xy`, `scope.fft`, `scope.spectrogram`, `scope.channels`,
  `scope.events`, `scope.compare`, `scope.records`, `scope.sequence`). `max_samples` says how many samples it wants at most.
- `{"analyse":{"id":7,"language":"en","settings":{…},"at_s":1.2,"times_s":[…],"inputs":{"u1":{"name":"Main.UL1","values":[…]}}}}`
  is answered with `{"report":{"id":7,"message":"…","panels":{…}}}`, or
  `{"error":{"id":7,"text":"…"}}` with a sentence for the user. A missing value is `null`.

A panel is one of these kinds: `phasors` (vectors with size, angle and scale), `table`, `bars`
(with limits per category), `lines` (over time or anything else), `values` (large figures with a
level: normal, good, warning, error) and `text`. Colours are numbers in the scope's palette.

Format 2 (Studio 0.999.359; analyses of format 1 still work):

- `plane`: areas, paths and marks with the same scale both ways, such as R and X; `bare` leaves out
  the axes. A path with `times_s` places cursor A when it is clicked.
- `lines` can have a second axis (`right`), the value now after a name (`value`), 0 always on the axis
  (`from_zero`) and a least height (`least`), so noise stays small.
- `values` can have buttons (`actions`); the next request has the pressed one's id in `action`.
- With `"fresh":true` in the description each request also has `fresh`: the samples recorded since the
  last request, each once and in order, whatever is in view. `restart` means another recording or
  other channels. Use it for what is counted up; lost samples show as a jump in the times.

Format 3 (Studio 0.999.361). An older Studio refuses a description with `format` 3, so an analysis that only
uses `field`, `icon`, `hint` and `kind`, which older ones ignore, can keep `format` 2:

- `field` in the description (`id` and `name`) is the group its views stand in in the **+ View** menu;
  packages with the same id share a group. Used so far: `process-control`, `power-systems` and `hvac`.
- A view can have an `icon` (one of `plc_runtime_client::analysis::ICONS`) and a `hint`.
- Each input has its variable's IEC type in `kind`. A `TIME` comes in nanoseconds.
- `chart`: curves with an axis each way that need not be time, in a given range or fitted, linear or
  logarithmic, with areas, curves (dashed, dots, with an arrow or a label) and marks: a moist air
  diagram, a pump curve, a valve characteristic. A curve with `times_s` places cursor A when clicked.
- `lines` can have `bands` (a tolerance, a period of time) and `flags` (a named moment).

Studio sends one request at a time and the newest samples after the answer; an answer that takes
more than 15 seconds ends the process. In Rust, implement the `Analysis` trait and call `serve`.

## A measuring instrument for the scope

A tool with `scope = "instrument"` (Studio 0.999.371, also in a package of `kind = "tools"`) talks to
an instrument, and Studio shows its measurements as channels in the scope, beside the PLC's or
alone. It has no window; Studio draws the settings. `extensions/instruments` has a simulated air
meter, power analyser and multimeter to start from, and SCPI and Modbus over the network and serial ports.

~~~toml
[[tools]]
id = "simulated"
name = "Simulated instrument"
scope = "instrument"
arguments = ["simulated", "--language", "{language}"]
executables = { windows = "bin/instruments.exe", linux = "bin/instruments" }
~~~

Studio starts one process per instrument, writes one JSON object per line to stdin and reads one per
line from stdout (`plc_runtime_client::instrument`, MIT or Apache-2.0, format 2; a tool of format 1 still works):

- `{"describe":{"format":2,"language":"en"}}` is answered with `{"description":{…}}`: the `settings`,
  such as an address, each a text, a number between two or one of several choices. Format 2 (Studio 0.999.372)
  adds `table`, rows the user fills in under the given columns (`table_rows` reads the value), and
  `shown_when`, a setting that is shown only while another has one of some values.
- `{"connect":{"settings":{"address":"192.168.10.20"}}}` is answered with `{"connected":{…}}`: the
  `identity` the instrument gives, its `channels` (`id`, `name`, `unit`, `on_off`) and the `periods_s` it
  can be asked for, with `period_s` as the one to begin with. The `id` is part of the channel's name in the
  scope, so it is the same in every language, and best one an analysis knows (`UL1`, `Temperature`).
- `{"start":{"channels":["Temperature"],"period_s":0.1}}` begins the measuring. From then on
  `{"samples":{"now_s":…,"times_s":[…],"values":[[…]],"uncertainty_s":…}}` comes by itself, a list of values
  per channel, until `"stop"` is answered with `"stopped"`. A missing value is `null`.
- `{"error":"…"}` is a sentence for the user. After it Studio tries to connect again by itself while the
  instrument was measuring.

The times are the tool's own clock, which only has to go evenly; `now_s` is that clock when the message
is written, and from it Studio finds how the clock stands to its own. Take the time of a sample as
close to the measurement as you can: halfway between a question and its answer, with half of the way as
`uncertainty_s`, when the instrument has no clock. Send at least every tenth of a second while there
is something to send.

The contract only reads. An extension must not set outputs, ranges or anything else on the instrument
that the user has not asked for in the settings.

In Rust, implement the `Instrument` trait and call `serve`.

## An extension that works on the project

A tool with `scope = "engineering"` (Studio 0.999.363, also in a package of `kind = "tools"`) works
on the project while the user does: another engineering tool that should follow the program, a
generator, or support for devices that are set up rather than programmed. The example is
`examples/adapters/example-relay` (MIT) with the package
`examples/packages/device-settings-example`: a made-up protection relay whose settings live in the
project and whose pickups are kept as constants in the PLC program.

~~~sh
cargo test -p example-relay
node examples/packages/device-settings-example/build.mjs
~~~

~~~toml
[[tools]]
id = "relay"
name = "Example relay"
scope = "engineering"
executables = { windows = "bin/example-relay.exe", linux = "bin/example-relay" }

[[tools.settings]]          # only when it knows a settings file
id = "relay"
name = "Example relay (EX-50)"
files = ["relay"]
~~~

Studio starts the program and both sides write one JSON object per line over stdin and stdout
(`plc_runtime_client::engineering`, MIT, format 1). The program may open a window of its own and
ends when stdin ends.

1. Studio: `{"hello":{"format":1,"studio":"0.999.363","language":"en","file":"C:/…/Plant.procerion"}}`.
   The first answer, within 15 s, is `{"ready":{"format":1}}`.
2. `{"project":{"id":1}}` is answered with the project's ID and name, its devices and its **items**:
   `main:<device>`, `object:<device>:<name>`, `io:<device>` (channels with address and variable) and
   `settings:<number>`. Each has a `hash`. The project ID stays when the project is renamed or moved.
3. `{"read":{"id":2,"items":["main:1"]}}` gives their contents: `text` (of a diagram the ST it builds
   to), `io` or `settings`.
4. From then on `{"changed":{"revision":4,"items":[…],"removed":[…]}}` comes within a second of a change.

**Changes are proposed, never made.** `propose` has a number, a title and up to 1000 changes:

~~~json
{"propose":{"id":7,"title":"Changes on drawing 12","changes":[
  {"set_text":{"item":"object:1:GVL_IO","hash":"9f…","text":"VAR_GLOBAL…"}},
  {"add_object":{"device":1,"kind":"gvl","name":"GVL_New","text":"VAR_GLOBAL…"}},
  {"set_settings":{"item":"settings:1","hash":"3a…","values":{"GROUP1/50P1P":"7.50"}}}]}}
~~~

The user sees each change and takes or leaves it, or has chosen **Take its proposals without
asking** for this extension. That choice belongs to the user on that computer; a project file cannot
make it. `hash` is the one the change was made from: when the item is another by then, the change
is refused, also for a trusted extension, and the user's work is never written over. Read the item
again and send the proposal with the same number to replace the one that waits. The outcome comes
as `{"decided":{"proposal":7,"outcome":"applied","changes":[0,1,2]}}` (`applied`, `partly`,
`rejected` or `undone`).

Rules for the two sides to keep one set of data: let each piece of information have one owner, and
use the owner's IDs. Remember what you were refused, so you do not ask about it again.

Only the project changes. This API cannot build, upload or write to a PLC or a device, and what it
gives has no runtime addresses, user names, passwords or certificates. It can not yet change
diagrams, library blocks, methods, tasks or the device view. The program itself runs with the user's
rights, like every extension: install only packages you trust.

### Settings of a device that is not a PLC

With `[[tools.settings]]` Studio offers **Settings from file** under **Device settings** in the project
tree and sends:

- `import` with a `path`: answer `imported` with the settings
  (`plc_runtime_client::device_settings`), or `failed` with one sentence.
- `export` with a `path` and the settings: write the maker's file and answer `exported`.
- `check` with the settings, when they are opened and half a second after an edit: answer
  `checked` with `problems` (path, text, `warning`) and `unused`, the settings that do not matter with
  the others as they are.

Settings stand in sections, which can be grouped ("Settings group 1"). A setting has an ID, a
value and, as far as you know them, default, unit, description and kind: `text`, `number` with
`min`/`max`, `choice`, or `logic` for equations in the device's own language. Studio checks ranges
and choices and draws the page; what only the device's rules can tell is yours to check. `keep`
holds what you need to write the file again. All of it is saved in the project, so the settings
can be read, compared between versions and searched without the extension. A path such as
`GROUP1/50P1P` must stay the same from one import to the next: other tools refer to it.

Studio does not send settings to a device. Do that in the maker's own program, or in a window of
your extension, as a step the user takes on purpose.

## Distribute

- Give people the package as a zip with its one folder (`org.example.x/package.toml` …) and the
  executables for the operating systems you support. They install it with **From a file**.
- Studio cannot tell who made a package from a file, and asks the user to trust the source of
  one with programs. Say on your download page who made the package and how to check it.
- The catalog on the extension page holds what Procerion publishes and signs. If you want your
  extension there, open an issue in `procerion-extensions`.
- An adapter runs with the user's rights. It is not sandboxed.
- Signatures of other publishers and permissions per package are planned; see
  [PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md).

## Licence

Your package is yours, under the licence you choose, open or closed. Procerion is under MIT
or Apache-2.0, at your option, so you can also copy from its adapters and extensions; keep
the copyright line and the licence text of what you copy. See "Your own work" in
[LICENSING.md](../LICENSING.md).
