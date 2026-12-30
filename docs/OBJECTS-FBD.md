# Objects and the FBD editor

This page describes the objects a project holds, which languages they can be
written in, and the Function Block Diagram (FBD) editor as it is today. Ladder
has its own page ([LADDER.md](LADDER.md)), and so do SFC ([SFC.md](SFC.md)) and the
project file ([PROSJEKTFILER.md](PROSJEKTFILER.md)). The Norwegian
[OBJECTS-FBD.nb.md](OBJECTS-FBD.nb.md) is a log of the first FBD versions.

## Objects

Every object belongs to a device in the project tree. **Add object** (right-click
on the device, or the Project menu) offers:

| Object | Short name | Languages |
| --- | --- | --- |
| Program | PRG | ST, FBD, Ladder, SFC |
| Function block | FB | ST, SFC |
| Function | FUN | ST |
| Global variable list | GVL | declarations |
| Persistent variables | GVL | `VAR_GLOBAL PERSISTENT RETAIN` |
| Data type (struct, enum, union …) | DUT | declarations |
| Interface | ITF | ST, with methods and properties as members |
| Class | CLASS | ST, with methods and properties as members |
| Method, property | METH, PROP | members of a function block, class or interface |
| Visualization | | Visu Designer |
| Trace, Symbol Configuration, Recipe Manager, Alarm Configuration, Data sources | | their own editors |

The tree shows the short name in brackets, as CODESYS does, and an icon for the
language or kind. Members are indented under their parent; deleting the parent
deletes them too, and renaming follows references in the code.

Ladder and SFC are allowed when the target builds ST, because both compile to
ST. FBD and Ladder are for programs only; SFC is for programs and function blocks.

### What the target allows

A runtime package declares what its devices support in `[devices.editor]` of
`package.toml`:

```toml
[devices.editor]
languages = ["st", "fbd", "ld"]
objects = ["pou", "gvl", "dut"]
fbd_blocks = ["input", "and", "or", "not", "output", "ton", "add", "user_fb", "execute", ...]
ld_blocks = ["ton", "tof", "tp", "ctu", "ctd", "ctud"]
development_only = false
```

Studio offers the intersection of what it implements and what the device
declares. A block type the target does not list is not in the toolbox, and a
document that uses one is opened read-only. `development_only` marks a profile
for local testing only. Integration packages (`kind = "integration"`) are not
programmable at all; their devices get **Connection and tools** instead.

## The FBD editor

An FBD program is a list of **networks**. Each network is its own canvas with
blocks and wires and runs top to bottom, in the order shown. A later network
reads what an earlier one wrote in the same scan.

### Networks

- Up to 128 networks per program, 512 blocks and 1024 wires per network.
- Each network has a title, a comment, an optional **label** (for jumps) and can
  be **disabled** (left out of the build, shown greyed).
- Insert, duplicate, move up/down/first/last, fold and unfold one or all, from
  the network header menu.
- Ctrl+Home/End go to the first/last network, Alt+Page Up/Page Down to the
  previous/next.

### Blocks

| Group | Blocks |
| --- | --- |
| Variables | IN, OUT (bound to a variable, a constant, or internal) |
| Logic | AND, OR, XOR, NAND, NOR (2–16 inputs), NOT |
| Bistable and edges | SR, RS, R_TRIG, F_TRIG |
| Timers and counters | TON, TOF, TP, CTU, CTD, CTUD |
| Arithmetic | ADD, MUL (2–16 inputs), SUB, DIV, MOD, ABS, SQRT |
| Selection | MIN, MAX (2–16), LIMIT, SEL, MUX (2–16 data inputs) |
| Comparison | EQ, NE, LT, LE, GT, GE |
| Conversion | BOOL↔INT, INT↔REAL, INT↔DINT, DINT↔REAL |
| Program flow | JMP (to a network label), RETURN |
| General | Execute (ST statements), project and library function blocks |

Signals are BOOL, INT, DINT, REAL or TIME, and types never mix implicitly: every
numeric input of a block must have the same type, and a conversion block is
needed between types.

The numeric blocks guard against values the compiled code could not handle:

- **DIV** and **MOD** give 0 for a divisor of 0 and for the minimum value
  divided by −1 (INT and DINT). REAL DIV gives 0.0 for a divisor of 0. MOD is
  for INT and DINT only.
- **DINT ADD/SUB/MUL** are calculated in LINT and give 0 when the result leaves
  the DINT range (MUL checks after every factor). INT ADD/SUB/MUL use ordinary
  INT arithmetic.
- **ABS** gives 0 for INT_MIN and DINT_MIN. **SQRT** is REAL only and gives 0.0
  for a negative input.
- **Narrowing conversions** (DINT→INT, REAL→INT, REAL→DINT) give 0 outside the
  target range and for NaN or infinity. REAL→INT rounds to the nearest integer,
  halves away from zero.
- **MIN/MAX** keep the earlier input on equality; **LIMIT** gives 0 when the
  bounds are reversed; **MUX** and **SEL** give 0/FALSE for a selector out of
  range.

The block's Properties explain the rule for the selected type.

### Wires

- Drag from an output to an input; a wire can be dragged to another input.
  Click a wire to select it (Delete removes only that wire).
- Right-click a wire: see source and input, delete, mark as **feedback** (reads
  the value from the previous scan; required for a loop), invert the input, or
  insert a NOT.
- An input can be inverted directly (a small circle), and an existing NOT
  between two blocks can be replaced by an inverted input.
- A BOOL IN or OUT takes the type of the pin it is connected to. If it is bound
  to a variable, Studio asks before removing the binding.
- **Block connections** in Properties lists the block's wires, with delete,
  invert and feedback per row.

### Values on pins

An input without a wire can have a value written on the pin, as in CODESYS: a
constant (`TRUE`, `16#FF`, `2.5`, `T#3s`, `T#1m30s`) or a declared variable of
exactly the pin's type, also a member of a structure (`Power.ThdU`, from
0.999.379). An output can name a variable it is copied to. Values are
shown at the pins, and online values next to them. A wire replaces a pin value;
both at once is rejected. An output variable counts as a writer, so two writers
of one variable are rejected.

### Variables

The program's declarations (`VAR`, `VAR_EXTERNAL` for globals in a GVL, located
variables such as `Sensor AT %IW0 : INT`) are edited above the diagram. IN and
OUT blocks bind to them, and Studio checks that the variable exists, has the
right type and has only one writer. **Variable usage** lists where each variable
is read and written, with filters and copying of the references.

### EN/ENO

Most blocks can show **EN** and **ENO** (Properties → EN / ENO). The block then
runs only when EN is TRUE, and ENO follows EN. The output keeps its value while
EN is FALSE.

### Jumps, labels and RETURN

A network can have a label. A **JMP** block jumps to the network with that label
when its input is TRUE, forwards or backwards; **RETURN** skips the rest of the
program. Forward jumps become guards around the skipped networks; a backward
jump becomes a loop with a program counter in the generated ST.

### Execute

**Execute** runs ST statements written in the block when EN is TRUE; ENO follows
EN. The code uses the program's declared variables and is limited to
assignments, calls and IF (no loops, declarations or RETURN), at most 16 KiB.
The code field has syntax colours, indentation and an expanded view, and build
errors inside it point at the line in the block.

### Project and library function blocks

A FUNCTION_BLOCK written in ST or SFC on the same device, or added from a
library, appears in the toolbox under **Project blocks**. Its interface comes
from the language service's analysis of the code:

- up to 16 inputs and 16 outputs of type BOOL, INT, DINT, REAL or TIME;
- array and `VAR_IN_OUT` ports (up to 32) bound to a declared variable of
  exactly the same type, or to another block of the right FB type (as with the
  `Master` port of the MP-Bus device blocks);
- **Module** as a port: an FB with `VAR_IN_OUT Inputs`/`Outputs` byte arrays can
  be given an I/O module from the device view, and Studio declares the addresses.

Each placed block is its own instance. Double-click opens the code. When the ST
interface changes, **Update interface…** on the block (or **Update all blocks…**
from the banner) keeps the wires and pin values whose names still match; a
constant on an old `XS` REAL input moves to the new `X` TIME input.

### Editing

The editor's tools are in the ribbon's **FBD** tab, which is there while an FBD program is open; over the
diagram stand undo, redo, find, the choice of network, zoom and fit.

- Snap to grid, arrow keys (Shift for ten times the step), Ctrl+C/V/X/D,
  Delete, F2 for the block name, Ctrl+F to find a block, F8/Shift+F8 to the next
  block with an unconnected input, Ctrl+Z / Ctrl+Y (32 steps per editor session).
- Switching a logic block's type keeps its wires (AND ↔ OR ↔ XOR …).
- **Keyboard shortcuts** in the FBD tab lists them.

### Checks, build and online values

Missing inputs, unknown or mistyped variables, double writers, Execute errors
and unsupported values appear in **Messages**, with the input name and expected
type (`LIMIT MN (REAL)`). A click selects the block. The compiler (STruC++)
checks the generated ST when building; its errors are mapped back to the block.

When connected, values are shown on wires and pins. The local preview simulates
pure BOOL logic offline; it is off when the diagram has numeric signals or
Execute.

### Files and exchange

FBD diagrams are stored in the project file. **Export PLCopen XML** writes TC6
FBD; pin values, EN/ENO, jumps and RETURN are written as the standard allows
(labels, `jump`, `return`, EN/ENO as formal parameters), and the import reads
them back. Blocks with no PLCopen counterpart are rejected with an explanation;
use ST export then.
