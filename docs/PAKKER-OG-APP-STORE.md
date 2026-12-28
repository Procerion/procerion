# Stand-alone packages and the app store

The design of the next package system, with what exists today. The Norwegian original is
[PAKKER-OG-APP-STORE.nb.md](PAKKER-OG-APP-STORE.nb.md).

## Today

- Studio discovers local `packages/*/package.toml` (schema 1) and reads their device models,
  editor capabilities, build chain, executables and tools.
- Runtime packages start their adapter as a process with JSON-RPC over stdio
  ([PLUGIN-API.md](PLUGIN-API.md)); integration packages can have a device adapter and tools.
- The page **Extensions** ([UTVIDELSER.md](UTVIDELSER.md)) shows the installed packages and a catalog
  signed by Procerion, and installs, updates and removes them; a zip or a folder can be installed by
  hand. One version per ID is installed.
- Not built yet: schema 2, permission enforcement, signatures of other publishers, several versions
  side by side and project lock files.

## Architecture and responsibility

The Studio core owns project files, the standard editors, command routing and presentation. An
external package owns model profiles, protocols, configuration metadata, library descriptions
and any compiler, runtime or debug adapters. UI forms are to be declarative and validated; a
package never runs arbitrary GUI code inside the Studio process.

Adapters run as separate processes with a versioned protocol and can be built and tested apart
from Studio. Native Rust dylibs are not a public plugin ABI. Tools are separate programs with
their own window.

## One distribution, two ways to install

Proposed file extension `.procerion-package`, a ZIP archive with a fixed structure:

```text
package.toml
capabilities.toml
models/*.toml
schemas/*.json
docs/README.md
docs/PROTOCOLS.md
LICENSE
checksums.sha256
bin/<os>-<arch>/<adapter>
```

Libraries, examples and symbol or channel schemas can have their own folders. A package can
provide several models and roles and need not contain a runtime. Documentation explains the
functions to people; machine-readable metadata, not free Markdown or install scripts, decides
what Studio offers.

The app store is to deliver catalogue metadata and the same archive that can be installed by
hand. Browsing must work without an account, a network or the app store, and neither way copies
code into Studio or requires Studio to be rebuilt.

## Proposed manifest

The example is the **schema 2 design**, not valid input to today's schema 1 parser:

```toml
schema_version = 2
id = "org.example.lab-driver"
name = "Lab driver"
version = "0.1.0"
publisher = "Example"
license = "MIT"
api_major = 1
api_minor = 0
roles = ["device-driver"]
capabilities_file = "capabilities.toml"
models = ["models/exact-model.toml"]
documentation = "docs/README.md"

[host]
minimum_version = "0.1.0"

[executables]
"windows-x86_64" = "bin/windows-x86_64/adapter.exe"
"linux-x86_64" = "bin/linux-x86_64/adapter"

[[tools]]
id = "lab-admin"
name = "Lab administration"
models = ["exact-model"]
arguments = ["--endpoint", "{endpoint}", "--language", "{language}"]

[tools.executables]
"windows-x86_64" = "bin/windows-x86_64/lab-admin.exe"

[permissions]
network = true
serial = false
filesystem = false
```

`[[tools]]` already exists in schema 1; the rules for arguments and placeholders are in
[INTEGRASJONER.md](INTEGRASJONER.md). Complete schemas, API version rules, dependency ranges and
the signature format must be defined and contract-tested before schema 2 is frozen. Today the
executable choice is per OS only.

## Capability model

A capability entry is to describe its ID, role, support status, reason, the models concerned,
the firmware boundary and the test basis. Proposed `capabilities.toml`:

```toml
schema_version = 1

[[features]]
id = "device.identity.read"
role = "device-driver"
status = "planned"
reason = "No lab test yet"
models = ["exact-model"]
firmware_policy = "explicit-allowlist"
verified_firmware = []
evidence = []
```

Capability names are grouped as editor, device, io, library, compiler, runtime, deploy, debug
and import/export. ST editing does not mean ST compiling; reading process values does not mean
forcing; FBD does not mean every block or POU kind. Proposed statuses are `unsupported`,
`planned`, `implemented`, `fixture-tested` and `lab-verified`. An unknown capability grants
nothing, and only code that exists in the host can be enabled.

The effective offer is the intersection of the host's functions, the installed package, the
model, the firmware, the chosen profile, the current connection and the user's permitted
actions. The UI and the command execution must check the same offer; an enabled button alone
is no check.

### Editor capabilities today (`[devices.editor]`, schema 1)

```toml
[devices.editor]
languages = ["st", "fbd", "ld"]
objects = ["pou", "gvl", "dut"]
fbd_blocks = ["input", "and", "or", "not", "output", "ton", "add", "user_fb", "execute", ...]
ld_blocks = ["ton", "tof", "tp", "ctu", "ctd", "ctud"]
fbd_dynamic_timer_pt = ["ton"]
development_only = false
```

- `ld_blocks` lists the Ladder timers and counters. Without it the Ladder check falls back to
  `fbd_blocks`; `[]` denies all of them (contacts and coils are not affected). CTUD is never
  inferred from CTU and CTD, and listing it here does not enable it in FBD.
- `fbd_dynamic_timer_pt` opts in to a wired TIME PT for TON/TOF/TP (the timer must also be in
  `fbd_blocks`).
- `development_only` marks a profile for local testing.

These fields are to be carried into schema 2 through an explicit migration, never by silently
changing the meaning of existing manifests.

### Build chain (`[build]`, schema 1)

Studio does not decide build support from the package ID. A runtime package names the build
chain it uses, and the package's own plugin builds (`compiler.build`, see
[PLUGIN-API.md](PLUGIN-API.md)):

```toml
[build]
toolchain = "procerion-strucpp"   # or "openplc-v4"
runtime_io = ["modbus"]           # runtime I/O the chain can set up in the program
```

- Without `[build]` the package cannot build, and task setup and building are switched off.
- `toolchain` must be a name Studio knows (`openplc-v4`, `procerion-strucpp`), because Studio
  checks the source locally before building; the plugin must also report it in
  `capabilities.compile.toolchains`.
- Only `kind = "runtime"` can have `[build]`; integration packages never do.

## Installation flow (planned)

1. **Extensions → Install from file…**, or choose in the app store.
2. Read the manifest and show publisher, version, licence, models, platforms, capabilities and
   permissions before installing. The package is not run to read this.
3. Check format and API, size, dependencies, content hashes and signature or trust status.
   Archive paths must be relative; reject traversal, escaping links and duplicate paths.
4. Unpack to a temporary area and install atomically into the user's package store.
5. Register the package and update **Add device** and the toolbox. An adapter starts only on an
   explicit action such as Connect; installation triggers no PLC command.

Archive and app store use one installation engine. An interrupted update leaves the previous
version usable, and no package gets its own install scripts in the first version.

## Versions, projects and updates (planned)

The package store holds several versions side by side, apart from the projects. A readable
project lock file pins ID, version and SHA-256 of the packages used and their dependencies. A
catalogue update never changes an existing project's choice; a missing or incompatible package
gives an offline view with an explanation. Uninstalling shows which projects use the package.

## Publisher requirements

Each package provides a README, a protocol note, exact models and firmware, capabilities,
OS and architecture, a licence overview, source references, examples and contract tests.
Secret keys, lab passwords and firmware or tool files without distribution rights do not belong
in an example package. OpenPLC and vendor tools are installed separately. See the
[integration template](../integrations/_template/README.md).
