# Integrations, extensions and migration

Norsk: [INTEGRASJONER.nb.md](INTEGRASJONER.nb.md).

This page decides how products from other vendors are connected to Procerion
Logic Studio, and what the words extension, adapter, tool and content mean.
The goal is to integrate with as many products as possible and to migrate
between them, without rebuilding Studio for each vendor.

The plugin protocol is in [PLUGIN-API.md](PLUGIN-API.md), installation in
[UTVIDELSER.md](UTVIDELSER.md) and the package format in
[PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md).
A step-by-step guide from the working example to an installable package is
[WRITING-AN-EXTENSION.md](WRITING-AN-EXTENSION.md).

## Ground rule

**Studio contains no vendor code.** No product names, protocols, special tabs
or `if package == …` in Studio's source. Everything particular to a product
lives in an extension. Studio shows what the extension declares, from its
manifest and announced capabilities, never from the package ID or vendor.

The only exceptions are Studio's own formats (Procerion project, PLCopen XML,
ST) and the Procerion Runtime as the reference platform. The CODESYS import is
a documented exception until the converter role exists (see below).

## Terms

| Term | What it is | Process | Example |
|---|---|---|---|
| **Extension** (package) | What is installed and listed under Extensions: one package with a manifest. Holds one or more of the three below. | – | `org.procerion.openplc`, `org.procerion.runtime` |
| **Adapter** (= plugin) | A program without a window that Studio talks to over the plugin API (JSON-RPC over stdio). Has one or more roles. | Own process, started by Studio | The OpenPLC adapter, the Procerion Runtime adapter |
| **Tool** | A stand-alone program with its own window. Studio starts it with details of the device. | Own process with its own GUI | A vendor's administration tool |
| **Content** | Data only: device descriptions, libraries, templates, HMI templates, translations. | No code | The device catalog, ST libraries |

"Plugin" is only another word for adapter. "Integration" describes what an
extension does for a product; it is not a technical type of its own.

### Adapter roles

| Role | Does | Status |
|---|---|---|
| `runtime` | Connect, status, start/stop, deploy, read/write variables | Locked in plugin API v1 |
| `compiler` | Build a program for a platform | Locked in plugin API v1 |
| `device` | Online access to a device that does not run our program: point list, value and quality | Locked in plugin API v1.12 |
| `converter` | Import and export between a vendor format and the common format | Planned |
| `debug` | Debugging over DAP | Planned |
| `vcs` | Optional Git support | Planned |

An adapter can have several roles. Studio never assumes a role that is not
announced.

### Tools

A tool is the right choice when a product needs its own user interface that
does not belong in Studio: vendor-specific administration, commissioning over
USB, firmware information and the like. A tool is an ordinary program that can
also be started without Studio.

Studio only knows what the manifest says. From
`examples/packages/integration-example/package.toml`:

```toml
[[tools]]
id = "example-admin"
name = "Example controller"
description = "Settings of the controller."
models = ["example-controller"]
arguments = ["--endpoint", "{endpoint}", "--device", "{device}", "--language", "{language}"]

[tools.executables]
windows = "bin/example-tool.exe"
linux = "bin/example-tool"
```

Executables are given per operating system (`windows`, `linux`, `macos`).
`plc-catalog` (`Tool`, `ToolContext`) reads and checks the field; Studio uses
it in `device_tools.rs`.

- `models` are model IDs in the same package; an empty list means all the
  package's models.
- The package is refused when a tool has an unknown placeholder, unknown
  model, unknown operating system, duplicate ID or more than 32 arguments. The
  path must be inside the package.
- Studio shows "Open in …" under **Tools** for the active device, and on the
  connection page of devices that cannot hold a program ("Connection and
  tools" in the project tree). The button is greyed out with an explanation
  when the program is not built for the operating system.
- Placeholders: `{endpoint}` (the device's address), `{device}` (the device
  name in the project), `{project}` (the project folder) and `{language}`
  (`en`, `nb`, `de`, `fr`). Nothing else is passed. Passwords and tokens are
  never passed as arguments; the tool reads them from environment variables or
  the keyring when the user asks for it.
- Studio starts the tool directly, without a shell, and does not wait for it.
- The first version is one-way: Studio starts the tool, the tool does not
  answer. Later a tool may get a JSON-RPC channel over stdio, for example to
  send a point list back to the project.

A tool and an adapter for the same product share their protocol library but
are separate programs.

### Device adapters

A `device` adapter (plugin API v1.12) lists the points a device exposes as
symbols and reads their value and quality (`good`, `uncertain`, `bad`). Studio
then gives Watch and the HMI gateway access to them like variables of a
program: select the device, "Connection and tools", **Connect**, **Read point
list**, **Open Watch**. Watch → "Export symbol table …" gives the symbol table
the HMI gateway needs.

### Languages

Studio, tools, Visu and the HMI gateway use the same translation crate,
`crates/i18n` (`procerion-i18n`). Each program has its own catalogue
(`translations.tsv`: Norwegian, English, German, French) and installs it at
start-up. The chosen language is saved in `.studio/language` and passed to
tools with `--language`. The language menu is called "Language" in every
language, so it can always be found.

## Levels for a product

An extension states which levels it covers. The levels can be delivered one
by one and in any order.

| Level | What the user can do | Building block |
|---|---|---|
| 1. Description | Put the device in the project, see model, I/O and modules | Content |
| 2. Import and export | Open and save the vendor's projects | `converter` |
| 3. Online | Read and write points, see status and alarms | `device` (or `runtime`) |
| 4. Administration | Settings, users, network, firmware information | Tool |
| 5. Programming | Build configuration and program and download it | `compiler` + `runtime` |

| Product | 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|
| Procerion Runtime | ✓ | (PLCopen) | ✓ | – | ✓ |
| OpenPLC | ✓ | (PLCopen) | ✓ | – | ✓ |
| CODESYS | – | ✓ import (in Studio today) | – | – | – |

## Programming vendors' devices

When a product gets full support for configuration and programming, it
happens **in Studio**, the same way as for OpenPLC and the Procerion Runtime:
the user writes the program in Studio's editors (ST, FBD, LD, SFC), and a
compiler adapter builds it for the device, with a runtime adapter for the
download. A tool is kept for what is not programming.

Studio is the same for all platforms. The differences lie in what each
compiler supports: data types, blocks, libraries and I/O. The compiler reports
this (`compiler.describe`, planned), and Studio marks what the program uses
that the platform does not support, before the build starts.

## Migration

Migration means moving a plant from one product to another, for example from
CODESYS to the Procerion Runtime.

### Common format

All migration goes through Studio's project model, with PLCopen XML
(IEC 61131-10) as the interchange format. Each `converter` translates between
one vendor format and the common format, in one or both directions. That needs
one converter per vendor, not one for each pair of vendors.

```mermaid
flowchart LR
    CODESYS[CODESYS project] -->|converter| P[Studio project / PLCopen XML]
    Other[Other vendor format] -->|converter| P
    P -->|compiler| PR[Procerion Runtime]
    P -->|compiler| OP[OpenPLC]
    P -->|converter| Out[Export to a vendor format]
```

### Migration between devices in one project

A project can have several devices. Migrating between them is an action in
Studio:

1. The user chooses the source and target device.
2. Programs and declarations are copied to the target. Since both use Studio's
   editors, the program code is the same; what differs is the platform's
   support.
3. Studio checks the program against the target's compiler and lists what is
   not supported: blocks, data types, libraries, time resolution.
4. I/O and points are mapped from the source's model to the target's (module,
   channel, address). Studio proposes mappings where channel type and name
   match, and the user confirms the rest.
5. The result is a report of what was moved, what was changed and what must be
   done by hand. Nothing is written to any device before the user builds and
   downloads as usual.

Vendor-specific blocks without a counterpart on the target are never replaced
silently. They are listed in the report, and where a library has a known
replacement, Studio can propose it.

## Licence and origin

Code built on analysis of a vendor's protocols lives in its own extension
with its own libraries, not in Studio. Studio and the Procerion Runtime then
keep their own licence whatever applies to a particular platform. Vendor code,
headers and firmware are never taken in.

## CODESYS

The CODESYS import lives in Studio today (`codesys_import.rs`, see
[CODESYS-IMPORT.md](CODESYS-IMPORT.md)). It moves to a `converter` adapter when
the converter role is locked in the plugin API.

## Help pages in an extension

A package can ship its own help pages in a `help/` folder next to
`package.toml`, laid out like the built-in help in `crates/help/content/`:

- `help/<language>/<ID>.md` for `en`, `nb`, `de` and `fr`. English should
  always be there; a missing language falls back to English.
- `help/examples/<NAME>.st` for examples the pages show with
  `{{example NAME}}`. An example builds as it stands. `(* @insert *)` …
  `(* @end *)` marks the code inserted at the cursor, `(* @declare *)` …
  `(* @end *)` the declarations it needs, and a line `(* @fields T#5S, 12 *)`
  the values the user fills in afterwards: Studio selects the first, Tab jumps
  to the next.

Each page starts with a front matter block (`title`, `category`, `keys`) and
uses the same Markdown subset as the built-in pages. The category `extensions`
collects the pages under "Extensions". Keys open the page with F1. Links to
built-in pages are written `[[ID]]`.

Studio reads the pages when the package list changes and shows "From the
extension …" on them. A package cannot replace a built-in page or example;
such files are skipped and reported. At most 500 files of up to 256 kB are read
per package. Example: `packages/org.procerion.runtime/help/`.
