# Ladder

The Ladder Diagram (LD) editor in Procerion Studio. A Ladder program is translated to Structured Text,
which is then built like any other ST program: with STruC++ 0.8.1 for the Procerion Runtime, with 0.7.0
for OpenPLC. This page describes the editor as it is today (Studio 0.999.218, Ladder schema 14). The
Norwegian [LADDER.nb.md](LADDER.nb.md) is the original development log, version by version.

## Creating a program

Create a Program with **Add Object** and choose Ladder Diagram (LD). Ladder is offered when the target
builds ST, and only for programs (not function blocks or functions). Ladder programs have the LD icon in the project tree.

The editor's tools are in the ribbon's **Ladder** tab, which is there while a Ladder program is open; over
the diagram stand undo, redo, find and the choice of network.

Declare the variables in the declaration section, as ST (**Declarations** in the ribbon opens the ST declaration
editor in its own window). The diagram binds contacts, coils and blocks to declared variables; the
**Variables…** dialog can also declare new ones (see [Variables](#variables)).

`--show-ladder` opens a local example without contacting a PLC.

## The model

A Ladder program is a list of **networks** (rungs), at most 128. Each network has:

- **Parallel branches** (at most 16) with **contacts in series** (at most 32 per branch). Contacts in
  series are AND, parallel branches are OR. An empty branch is a direct connection (TRUE).
- **Nested parallel connections** (Ladder schema 12): a contact can have up to eight branches in
  parallel with itself and the next contacts of the series, nested four levels deep. They are edited in
  Properties and drawn under the contact.
- Optionally **one INT comparison** (`=`, `<>`, `<`, `<=`, `>`, `>=`; IN1/IN2 are declared INT variables
  or integers from −32768 to 32767). The result is ANDed with the branches.
- Optionally **one counter** (CTU, CTD, CTUD) and/or **one timer** (TON, TOF, TP), or instead **up to four
  function block or function boxes in series** (see [Function blocks in Ladder](#function-blocks-in-ladder)).
- **One output coil**, and from Ladder schema 11 up to seven more coils in parallel with it, all with the
  same power.
- A name, an enable switch, a comment (at most 4096 characters) and an optional **label** for jumps.

The power flows: branches → comparison → counter → timer or boxes → coil(s). Networks are evaluated in
order. A contact, a coil, a comparison or a pin can also name a member of a structure of the project, such as
`Water.HpAlarm` (Studio 0.999.382). Several networks may write the same variable; the last assignment executed wins. A disabled
network generates no ST.

### Contacts

| Contact | Meaning |
|---|---|
| NO | TRUE when the variable is TRUE |
| NC | TRUE when the variable is FALSE |
| P | Rising edge: TRUE for one program call when the variable goes from FALSE to TRUE |
| N | Falling edge: TRUE for one program call when the variable goes from TRUE to FALSE |
| N* | Falling edge with an initial pulse: as N, but its memory starts at TRUE, so it gives a pulse in the first call if the variable is FALSE (Ladder schema 9) |

Each edge contact has its own non-retentive BOOL memory in each program instance. The variable is sampled
at the start of the network when the network is enabled, also when other contacts block the branch.
A P contact gives a pulse in the first call if the variable starts TRUE. The memory is ordinary program
variables and does not survive a new download. A negated edge contact is rejected.

### Coils

| Coil | Meaning |
|---|---|
| Normal | Assigned the power every scan |
| Negated | Assigned the negated power |
| Set / Reset | Write TRUE / FALSE only when the power is TRUE; otherwise the value is kept |
| P / N | Edge coils: TRUE for one cycle when the power rises / falls (Ladder schema 10) |
| Jump `>>` | Jumps to the network with the given label when the power is TRUE |
| RETURN | Leaves the program when the power is TRUE |

Parallel coils must write a variable; a jump or a return can only be the first coil.

### Timers, counters and function blocks in a branch

A box can stand **in a branch**, anywhere among its contacts: a timer from 0.999.390, a counter and a
function block or function of the project from 0.999.391 (Ladder schema 16). The contacts to the left of
it in that branch are its input, and its output goes on to the right, so each branch can have boxes of its
own and contacts can follow them. Ways to place one:

- drag it from the toolbox into the branch, to the place where it goes;
- the **+** at the start of the branch (or between two contacts of the selected branch) → *Add timer*, *Add
  counter* or *Add function block*;
- select a contact and choose the box in the ribbon or the toolbox: it comes after that contact. With
  several branches and none of their contacts selected it goes to the end of the selected branch.

It is moved, copied, cut and deleted like a contact, and set up in Properties. A copied function block gets
an instance of its own. A box cannot stand inside a parallel connection nested in a branch; give it a
branch of its own.

The branches run from the top down. When a function block stands in one of several branches, each branch
keeps its power before the next runs, so a block never changes what a branch above it has read.

Native PLCopen LD has boxes after the branches only. In the export each box in a branch is a network of its
own before its network, and its output goes on through a BOOL named `PLCopenLdPower_<n>`. An import gives
those networks.

### Timers and counters

- **TON, TOF, TP** with PT from 1 ms to 1 hour. The power goes to IN, Q drives the coil. ET can be bound
  to a declared TIME variable; it is copied after the timer call and before the coil.
- **CTU** counts rising edges up to PV, **CTD** loads from PV and counts down to 0. PV is 1–32767. Reset
  (CTU) and Load (CTD) are bound to a declared BOOL, TRUE or FALSE (empty = FALSE). CV can be bound to a
  declared INT, which makes it available in the program and in Watch.
- **CTUD** takes the power as CU, has its own BOOL bindings for CD, Reset and Load, and passes on either
  QU (CV ≥ PV) or QD (CV ≤ 0). Reset takes priority over Load; simultaneous rising edges on CU and CD
  cancel each other.

The blocks come from the standard library of the installed STruC++. They are updated once per enabled
network and program call. A new program initialisation or download resets them; their state is not
project data. Changing CTUD to CTU/CTD removes CD, LD and QD; PV, Reset and CV are kept.

## Function blocks in Ladder

From Studio 0.999.211 a network can call the project's function blocks, ST or SFC, and from 0.999.218
its ST functions, in a box in place of the timer and counter. From 0.999.214 up to four boxes stand in
series, and each box gets the power the box in front of it gives.

A box has:

- **Type:** the block or function (the type chooser marks functions with "(FUN)").
- **Instance:** a declared instance of the type, or empty, in which case Studio declares one in the
  generated state variables (`ProcerionLdState_N<n>_Block`, `_Block2` …). Two boxes cannot call the same
  instance. A function has no instance.
- **Power in:** a BOOL input of the block, or empty for EN. With EN the call is guarded by
  `IF power THEN … END_IF`.
- **Power out:** a BOOL output of the block, or empty for ENO (ENO = the power). For a function, power
  out can be `OUT`, the function's result.
- **Inputs:** a constant or a declared variable per input pin. VAR_IN_OUT needs a variable.
- **Outputs:** a variable per output pin, copied after the call.

Pins the block no longer has, a power pin that is not a BOOL, a VAR_IN_OUT without a variable, a variable
of another type than the pin and an unknown block are marked in red on the box with the problems in the
tool tip, and listed in Messages. When the program is online, the value of each pin's variable is shown
at the left of the box on its row, and the value of power out at the right. These members are read even
when Watch is full.

The palette has **Function blocks** with the project's blocks and functions; the inspector has a
**Block** tab with "Box 1 2 … + ×". A timer or counter removes the boxes, and the other way round.

## Program flow

From Studio 0.999.170 a network can have a **label**, and the coils **Jump** and **RETURN** control the
flow (IEC 61131-3 table 72). ST has no GOTO, so:

- With only **forward jumps**, the networks a jump passes over are put in a guard
  (`IF NOT (ProcerionLdState_JumpN …) THEN … END_IF`). The flags are reset first in each call.
- With a **backward jump** (0.999.172), the networks become branches of a `CASE` on a program counter
  (`ProcerionLdState_Pc`) inside a `WHILE` loop. A target on a disabled network goes to the next enabled
  one. A backward jump that is always taken never ends the cycle; the runtime's watchdog stops the
  program, as in other PLCs.

Labels are unique, and a jump must have a target.

## Editing

### Selection and Properties

Click a contact, coil, comparison, timer, counter or box to select it; the **Properties** tab on the right
opens with its settings (also if the panel was hidden). Click empty background, a wire or a margin inside
a network to select the whole network. The selected network has an orange frame and a faint background.
Selection is kept per object, also in a read-only view, and is never a project change.

The **Toolbox** tab on the right has searchable tiles for contacts, coils, timers, counters, the INT
comparison, function blocks and networks. Click a tile to apply it to the selected element, or drag it:

- Contacts drop at an exact place in a branch (an orange line shows where) and open their variable field.
- Timers, counters, coils and the comparison drop on a network and set its stage.
- A network drops before or after an existing network, or on **Add network** at the bottom.

Dragging scrolls the diagram near the edges and opens a folded network after 0.65 s. A full branch is
marked red with an explanation.

### Contacts

- **Insert:** the **+** under each branch marker (B1, B2 …) appends a contact (NO, NC, P or N), also to an
  empty branch; selecting a branch shows **+** points on the wires between its contacts. The context menu
  has insert before/after. New contacts are unbound and open **Variables…** at their field; no default
  signal is assigned silently.
- **Move:** drag with the mouse to another place, branch or network in the same editor, or Alt+Left/Right
  within the branch. Hold Ctrl (Command on macOS) while dragging to copy instead.
- **Duplicate:** Ctrl+D.
- **Clipboard:** Ctrl+C, Ctrl+X and Ctrl+V with Procerion's own contact clipboard (type, edge and binding
  travel; declarations do not). It is shared between Ladder editors in the session, separate from the
  network clipboard, and never parses system clipboard text.
- **Delete:** Delete when the diagram has focus. Removing the last contact leaves a direct TRUE branch.

### Branches

The branch marker's context menu and the ribbon's **Branch** group duplicate, move up/down, remove, copy and paste
whole branches (contacts, types, edges and bindings; not the shared coil, timer or counter). **+ Branch**
in the network header adds a branch with one blank NO contact. The last branch cannot be removed.

### Networks

- **New network** adds at the bottom; **Network before** and **Network after** (and the context menu on the
  network number) insert beside the selected one. New networks have an unbound contact and coil.
- Drag the six-dot handle in the network header to move a network; the up/down buttons do the same.
- **Duplicate** copies everything in the network. **Copy network** and **Paste network** copy a network between
  Ladder programs in the session (comment, enable switch, contacts, stages and variable names; not
  declarations).
- Networks fold one by one or all at once; the name, comment, problems and a short summary stay visible.
  Search and jumps to problems unfold a network.
- **Go to network** lists number and name with a search field (number, name, comment, output coil);
  Previous and Next move the selection.

### Keyboard

| Key | Action |
|---|---|
| Left/Right, Home/End | Select contacts in the branch |
| Up/Down | Previous/next branch, across networks, keeping the column |
| Alt+Left/Right | Move the selected contact |
| Enter | Open Variables at the selected contact (or the network's overview for a branch) |
| Insert | Insert an unbound NO contact after the selection and open its setup |
| Ctrl+C / Ctrl+X / Ctrl+V / Ctrl+D | Contact clipboard and duplicate |
| Delete | Delete the selected contact |
| Ctrl+F | Find in Ladder |
| Ctrl+Z, Ctrl+Shift+Z / Ctrl+Y | Undo, redo |

Keys are left to text fields, open menus, modal windows and an active drag. A read-only view allows
navigation but no changes.

### Undo and redo

The Undo/Redo icons and Ctrl+Z / Ctrl+Y work on the diagram, with up to 32 steps per program. Text edits
are grouped per edit session; selection and navigation are not steps. The history is not saved in the
project. Declarations have the ST editor's own text history, and **Undo declaration** in the Variables
dialog restores the exact text from before a declaration if nothing has changed it since.

## Variables

**Variables…** in a network header lists every binding in the network: contacts, coils, the comparison,
the timer, the counter and the boxes' instances and pins, each with its type. Double-clicking an element
opens the dialog at its field (a counter at CV, a timer at ET, a comparison at IN1).

- Choose an existing variable of the required type (the dropdown searches, Up/Down and Enter choose, Esc
  closes), or type a new name and press **Declare BOOL / INT / TIME** (or the pin's type for a box). The
  new declaration is a local variable of the program; global declarations are never replaced.
- **Declare all missing (N)** declares all the missing names at once, after checking the whole set:
  conflicting types or invalid names block the batch.
- A count shows the fields that need attention; **Only fields needing setup** filters the list.

**Rebind variable** in Properties replaces one exact variable name with another declared variable in the
whole Ladder object: contacts, coils, counter controls, CV, ET, comparison inputs and the boxes' instances
and pin variables. A preview lists every change, each clickable to show the element, and disabled networks
can be left out. The type must fit every field, or nothing is changed. **Apply** is one undo step.

## Search

The magnifying glass or Ctrl+F opens **Find in Ladder**. It finds network names and comments, contacts,
coils, timer and counter bindings (CV, ET), comparisons and boxes, all words required, case ignored. Type
filters (networks, contacts, coils, counters, timers, function blocks), "include disabled networks" and
**Exact variable binding** narrow it; at most 200 hits are shown. Up/Down and Enter open a hit: the diagram
scrolls to it, selects it and opens the right part of Properties. **Find variable usages** in Properties
opens the search with the selected element's variable.

## Checks and messages

Studio checks the bindings of every enabled network as the diagram or the declarations change, with the
same rules as the ST generation: unbound contacts and coils, undeclared names, wrong types, comparison
inputs, counter and timer bindings, box pins, labels and jumps, nesting limits. Each problem is a
clickable row in **Messages** (object, network and element); clicking opens the object, unfolds the network,
scrolls to the element and selects Properties. The diagram marks the element in red, and a compact **!**
button opens Messages. First/Previous/Next issue step through them.

This is a local check of the bindings, not a full type check; the compiler's diagnostics still come when
building, and a build error points at the network when the source has not changed since.

## Building

Choose the Ladder program and use **Build**, or add it to the task configuration. The active program and
the tasks are built from the diagram. Check ST, the device analysis, online values, search, the project
report and renaming all use the same generation. **Generated ST** in the ribbon shows the generated code
read-only with Copy ST.

Generated state variables start with `ProcerionLdState_` (edge memory, flags, generated instances, the
program counter); the prefix is reserved. A negated coil is generated as a comparison with FALSE, to
avoid a fault in STruC++ 0.7.0 with NOT around compound expressions. The network comment is carried into
the generated ST with its comment delimiters neutralised.

Native tests run the generated code on the Procerion Runtime (ignored by default; they need
`PROCERION_COMPILER` and `PROCERION_VCVARS`): `ladder::tests::program_flow_runs_on_the_procerion_runtime`
(jumps, return, edge coils, parallel coils), `a_jump_back_runs_on_the_procerion_runtime`,
`a_nested_latch_runs_on_the_procerion_runtime`, `function_blocks_in_ladder_run_on_the_procerion_runtime`
and `functions_in_ladder_run_on_the_procerion_runtime`.

## Files and exchange

- **Project file:** the Ladder data is saved in the project in its own tables. The diagram has its own
  schema version (today 14); a document is raised only when its content needs a newer schema, and older
  Studio versions reject a newer one.
- **Export/Import Ladder** (`.ld.toml`, file format 1, at most 2 MiB with at most 256 KiB of declarations)
  saves a program with its declarations. Import shows a preview and creates a new program; nothing is
  overwritten. Devices, task calls, libraries, passwords and runtime state are not included.
- **Examples:** **Ladder examples** offers start/stop with latch, TON/CTU with ET/CV, INT limits and a
  comparison chain, also in [examples/ld](../examples/ld/). A complete project,
  `examples/openplc/ladder-pipeline/LadderPipeline.procerion`, has three ordered 100 ms task calls and
  expected Watch values.
- **PLCopen XML (native LD):** contacts with edges, coils with `edge="rising|falling"`, labels, `jump` and
  `return`, parallel coils as several `coil` elements with the same incoming connections, nested parallel
  connections as connections that share inputs and outputs (rebuilt as a series-parallel graph on import,
  otherwise flattened with the same logic), and function block boxes as TC6 `<block>` elements with their
  pins. Function boxes are rejected by the export. The export is valid against `tc6_xml_v201.xsd`.

## Limits

| What | Limit |
|---|---|
| Networks per program | 128 |
| Parallel branches per network | 16 |
| Contacts per branch | 32 |
| Nested branches per contact / nesting depth | 8 / 4 |
| Parallel coils besides the first | 7 |
| Function block or function boxes per network | 4 |
| Comment per network | 4096 characters |
| Undo steps per program | 32 |
| Search hits | 200 |

Still missing: more than one timer, counter or comparison after the branches (boxes in the branches have no such limit), comparisons of other types than
INT, free ST expressions in a network, and function boxes in the PLCopen exchange.
