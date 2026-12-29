# Watch

Watch reads variables of the running program and shows their values in Studio, with
trend, force and export. The Norwegian [WATCH-UTVALG.nb.md](WATCH-UTVALG.nb.md) is the
development note from the first versions (GUI v0.16–v0.24); this page describes Watch as it
is today. Recording at the PLC's own scan rate is the job of the scope, see
[SCOPE.md](SCOPE.md).

## What is read

Watch reads from the last build of the program, using its symbol table. Each read is
checked against the identity of the program running on the PLC, so values are never read
with the addresses of another build. The last build is remembered per project file and
device, so Watch works again after reopening the project as long as the program on the PLC
is the same.

- **Selection**: only what the user has chosen; the list starts empty and is saved per PLC
  in the project file (`watch`). Add with the search field (name or type), with **Choose
  variables…** for many at once, or by right-clicking a variable in ST, FBD, Ladder, SFC,
  the symbols panel or a GVL. At most 512 variables.
- **Online values in the editors** (FBD, Ladder, SFC, ST) are read first, without being in
  the selection. The selection gets the room that is left of what the runtime reads at a
  time (`max_symbols`); Watch says how many of its variables have to wait.
- Variables that are missing from a new build are marked and stay until they are removed.

## Reading

- **Subscription**: when the runtime supports it (Procerion Runtime, OpenPLC adapter), Watch
  subscribes and gets only changes, with a sequence number; lost samples are shown in the
  toolbar. Otherwise it polls.
- **Interval**: 100, 250, 500, 1000, 2000 or 5000 ms (100 ms by default). This is the display
  rate, not the task cycle; short pulses can be missed.
- ▶/⏸ starts and pauses reading, **Read once** reads one time. The toolbar shows when the last
  value came, and a dot is green while reading.
- A value that differs from the previous read is marked; hover shows the previous value.

## Showing values

- **Number format**: decimal, hexadecimal (`16#`) or binary (`2#`), at the declared width;
  negative numbers in two's complement. BOOL, REAL and TIME are unchanged.
- **Filter** on name and type. Right-click a name to copy the name or the shown value.
- Each row has a small curve of the latest readings when there is room.
- **Open in own window** moves Watch to a separate window.

## Trend

For runtimes without the scope, a graph can be shown beside the list; with the Procerion
Runtime the scope takes its place. Right-click a variable → **Show trend** draws its received values over time (BOOL as steps,
TIME in ms), with min, max and the time span; hover reads the nearest point. The trend uses
the same variable limit as Watch, can be exported to CSV and is cleared by a new build. For
exact timing use the scope.

## Force and write

With the **Force** switch on (per connection, with confirmation), a variable can be forced or
released from Watch; the list of active forces stays visible and a warning appears on
disconnect. Every force, release and write goes to `.studio/audit/writes.jsonl`. OpenPLC
supports force but not write; the Procerion Runtime supports write, force and release.

## Export and lists

- **Export** writes the selected values to CSV (program identity, age, name, type, value,
  read flag), with formula prefixes guarded for spreadsheets. **Copy visible rows** copies
  the shown rows with the chosen number format.
- **Save/Open Watch list**: readable TOML with `version = 1` and the variable names only
  (at most 512 names, 64 KiB), suitable for Git. An existing file is kept as `.bak`.
- **Add to scope** sends selected variables to the scope.

## Help

The help page *Watch and force* in Studio (F1) has the same content for users, in four
languages.
