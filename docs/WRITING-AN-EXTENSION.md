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
2. In Studio: **Tools → Extensions → Browse…**, choose `package.toml`, read the
   preview and confirm that you trust the source (the package has programs).
3. **Install package** copies it to your package folder:
   `Documents/Procerion/Packages` in your home folder, or the folder in
   `PROCERION_PACKAGES`. **My package folder** opens it.
4. Add the device with **Add device**. A device adapter's points appear in
   Watch; a tool is under **Tools → Open in …**.

To install a new version, close Studio, delete the package's folder from your
package folder and install again. Updating from Studio is planned.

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
`org.procerion.power` (`extensions/power`) is one: phasors, sequence components and power quality.

~~~toml
[[tools]]
id = "power"
name = "Power analysis"
scope = "analysis"
arguments = ["--language", "{language}"]
executables = { windows = "bin/power.exe", linux = "bin/power" }
~~~

Studio writes one JSON object per line to stdin and reads one per line from stdout
(`plc_runtime_client::analysis`, MIT, format 1); stderr is free for messages while developing.

- `{"describe":{"format":1,"language":"en"}}` is answered with `{"description":{…}}`: the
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

Studio sends one request at a time and the newest samples after the answer; an answer that takes
more than 15 seconds ends the process. In Rust, implement the `Analysis` trait and call `serve`.

## Distribute

- Give people the package folder (for example as a zip) with the executables
  for the operating systems you support. They install it with **Browse…**.
- Packages are not signed yet, and Studio asks the user to trust the source of
  a package with programs. Say on your download page who made the package and
  how to check it.
- An adapter runs with the user's rights. It is not sandboxed.
- Archive packages (`.procerion-package`), signatures, updates and a package
  store are planned; see [PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md).

## Licence

Your package is yours, under the licence you choose, as long as it talks to
Procerion only through the plugin API or the driver contract and uses only the
parts that are under the MIT License (among them `plc-runtime-client`,
`procerion-driver`, `procerion-i18n` and the example). Read the Procerion and
OpenPLC adapters for understanding rather than copying from them: they are
under the Sustainable Use License. See "Your own extensions" in
[LICENSING.md](../LICENSING.md).
