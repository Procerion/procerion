# Project files

A Procerion project is one `.procerion` file: readable TOML that suits Git. This page describes the format as
Studio 0.999.255 writes it (project schema 16). The Norwegian [PROSJEKTFILER.nb.md](PROSJEKTFILER.nb.md) is an
old development note about schemas 1–4.

## Saving and opening

**File → Save** (Ctrl+S) and **Save as** write the project; **File → Open project** opens one. Before a switch
the current project can be saved, or the opening cancelled.

- Saving writes a temporary file first and then replaces the project file. The previous version is kept beside
  it as `<name>.procerion.bak`, which can be opened to go back.
- Every 30 seconds Studio writes a recovery snapshot of an unsaved project to `.studio/recovery`, rotating and
  separate from the project and its `.bak`. After a crash Studio offers the copies in **Recovery copies**, where a copy is opened for review before it is saved; the original project is not changed.
- Opening never writes to the project file and never starts traffic to a PLC. After opening, connect yourself.
- The file is checked whole before the switch: schema version, size (at most 64 MiB), device and object
  references, diagrams and visualisations. A file with a newer schema than Studio knows is refused with an
  explanation, and the current project is kept.
- Adapter packages do not travel with the project file. If a device package or model the project needs is
  missing, the opening is refused with an explanation.
- A project file is never run automatically.

Older schemas are raised when the project is opened; the file itself changes only when it is saved, and the
project is shown as unsaved when the raise changed something. Fields from older versions that no longer exist
(such as the price profile) are read, ignored and reported, and disappear on the next save.

## What the file holds

At the top level:

| Field | Content |
|---|---|
| `schema_version` | 16 |
| `main`, `dialect` | Main of the local (unassigned) target and the chosen ST dialect |
| `information` | Project information (customer, site, responsible, revision, status, notes), embedded documents, the visualisations and whether the diagrams are exported ([DIAGRAM-EXPORT.md](DIAGRAM-EXPORT.md); each network and chart then has a `uid`) |
| `task` | The task configuration of the local target |
| `connection` | The connection profile of the local target |
| `[[devices]]` | The devices |
| `[[objects]]` | The objects |

Each **device** has its id, name, package and model, its own Main and task configuration (all tasks, priorities,
bus cycle task, event tasks), its connection profile and, when used:

- `remote_io` (couplers and fieldbus devices with modules, address areas, points, BACnet objects, EtherNet/IP
  settings, PROFINET parameters) and `local_io` (the controller's own K-bus modules)
- `runtime_io`, `knx`, `plc_hmi` (the HMI gateway on the PLC), `plc_services` (Modbus server, status page,
  Modbus RTU), `blackbox`, `scope` (the scope's view), `watch` (the Watch list), `traces`, `instruments` (measuring instruments in the scope), `symbols` (symbol configuration), `recipes`,
  `alarms`, `data_sources`

Each **object** has its owner device (or none), name, kind (PRG, FB, FUN, GVL, DUT, interface, method,
property, class), the parent of a method or property, language, source and declarations, and the diagram of its
language: `fbd` networks, a `ladder` document with its own schema version, or an `sfc` chart. Objects added from
a library carry a `library` lock with the version and the checksum of the source.

The **visualisations** lie under `information`: each with its name, HMI id, design and template instances.

## What is never in the file

- Passwords, session tokens, HMI tokens, API keys and other secrets. Passwords are kept in the operating system's
  key ring if the user chooses so; secrets for data sources are set on the PLC from Studio and stay there.
- Run-time state, generated builds, Watch values and the undo history.
- The layout of the panels (`.studio/layouts.json`) and the assistant's conversation (`.studio/assistant/`),
  which lie beside the project.

The connection profile holds address, user name and the CA certificate as PEM (`ca_pem`), so the project file
works on another machine. Private keys are refused.

## Embedded documents

Project documents (data sheets, drawings, manuals) are embedded in the file as base64 with SHA-256, at most
8 MiB per file and 24 MiB in all. "Open" unpacks to a temporary folder; programs and scripts are never opened,
only "Save as…". Reports do not include the content of the documents.

## Order of fields

TOML writes plain values before tables. Every structure saved in the project file therefore has its plain
fields (numbers, texts, optional values) before its tables and lists of tables; otherwise saving fails with
`ValueAfterTable`. New fields are added with this rule in mind, and tests save and reopen projects with the
new fields filled in.

## Project package

**File → Export project package…** writes a `.procerionpkg`: a zip with `package.toml`, the saved project file
and `history.bundle`, a `git bundle` of HEAD, all branches and tags. Remote addresses are saved without
credentials. **Open project package…** unpacks into a new or empty folder: `git init` and a fetch from the
bundle, checkout of the saved branch, remotes and upstream set, and the project file written (uncommitted
changes show as changed). Paths, branch names and remotes are checked, and the project and bundle have SHA-256
checksums.

## Templates

**File → Save as template…** saves a copy of the project as a template of one's own in
`Documents/Procerion/Templates` (or `PROCERION_TEMPLATES`). Connection data is always removed, and the project
information unless the user keeps it. Templates can be exported and installed as packages. See the help page
TEMPLATES.

## Ladder programs as files

**Export Ladder** saves one Ladder program with its declarations as `.ld.toml` (file format 1, at most 2 MiB);
**Import Ladder** creates a new program from such a file. See [LADDER.md](LADDER.md).
