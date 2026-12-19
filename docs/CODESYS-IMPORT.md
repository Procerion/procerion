# Importing CODESYS projects

**File → Import CODESYS project…** opens a CODESYS V3.5 project (`.project`) and shows what
it contains before anything is added to the Procerion project. The Norwegian original is
[CODESYS-IMPORT.nb.md](CODESYS-IMPORT.nb.md).

## How it works

The `.project` format is not public: after a fixed 16-byte identifier the rest is encrypted
or compressed, even for ordinary projects. Studio therefore does not read the file itself.
The user's own CODESYS installation does the work:

1. Studio finds CODESYS under Program Files (`CODESYS*\CODESYS\Common\CODESYS.exe` and its
   profiles) and tries the newest profile first. If it gives no export (for example when an
   installation reports itself as corrupted), the next one is tried.
2. The project is copied to a temporary folder. CODESYS runs without a window (`--noUI`) with
   `crates/studio/src/codesys_export.py`, which opens the copy, writes `export.json` and closes
   without saving. The folder is deleted afterwards.
3. Studio turns the export into objects and a report (`codesys_import.rs`). The time limit is
   300 s; a typical project takes about 11 s.

The script reads only the project's own objects. Libraries are listed with name and version
and are never opened or exported, so WAGO and other vendor libraries are not copied.

## What is imported

| CODESYS | Procerion |
| --- | --- |
| PROGRAM, FUNCTION_BLOCK, FUNCTION in ST | object with the same name |
| METHOD in ST under a function block | placed in the block before its body |
| INTERFACE | interface object, with its method and property prototypes |
| GVL (`VAR_GLOBAL`) | GVL object; pragmas such as `{attribute 'qualified_only'}` are removed |
| DUT (`TYPE`) | DUT object |

The report (shown in the preview; **Copy report** gives Markdown) lists:

- What is not carried over: graphical bodies (FBD, LD, CFC, SFC), graphical methods, actions
  and properties of function blocks. Graphical POUs can be exported from CODESYS as PLCopen
  XML and imported with **Import PLCopen XML…**.
- Use of CODESYS libraries, with a suggested Procerion block where one exists, for example
  `WagoSysFieldbusModule.FbModule_750_643` → `FB_MPBUS`, `FbModule_753_647` → `FB_DALI_EASY` and
  `FbModule_75x_652` → `FB_SERIAL_*`.
- Tasks: name, type, interval, priority and the POUs they call. Tasks are not imported.
- Library references and the device tree.
- Modbus TCP slaves with IP, port, unit ID and channels (function code, start register and
  number of words for reading and writing). The channels are shown only and not set up as I/O.

## Requirements and limits

- Windows with CODESYS V3.5 installed. Projects from older V3 versions open too; the libraries
  need not be installed.
- CODESYS V2.3 (`.pro`) is not supported; CODESYS 2.3 can export to text (`.exp`).
- Password-protected projects fail in CODESYS without a window.
- Test against a real CODESYS: `PROCERION_CODESYS_PROJECT=<file.project> cargo test
  --manifest-path crates/studio/Cargo.toml a_real_project_opens -- --nocapture` prints the
  report.
