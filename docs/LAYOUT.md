# Layout

How the Studio window is organised. The Norwegian original (28 October 2026, before the
dockable panes) is [LAYOUT.nb.md](LAYOUT.nb.md); the visual style is in [DESIGN.md](DESIGN.md).

## Panes

At the top is the ribbon (0.999.342, `crates/studio/src/ribbon.rs`): the commands in tabs with
named groups, with Build, upload, Simulate, Start, Stop and Connect always at the right of the
tabs. Ctrl+F1 folds it, Ctrl+Shift+P finds a command by its name, and the former menus are under
File → All menus. While an FBD, Ladder or SFC program or a visualization is the active document the ribbon has a tab more
with that editor's tools (0.999.344–345, `diagram_tools.rs`): the editor says each time it is drawn which
tools it offers, and the ribbon asks it for one. The rest is made of dockable panes (egui_dock):

| Pane | Content |
| --- | --- |
| Project | the project tree: devices, programs and objects, libraries, tasks, I/O, device view, KNX, traces, symbols, recipes, alarms, data sources, visualisations |
| Documents | the editors as tabs (ST, FBD, Ladder, SFC, Visu Designer, task configuration, scope …) |
| Inspector | Symbols and Properties of the active editor (toolbox for FBD and Ladder) |
| Messages | checks, build output and the status of the connection |
| Watch | values, trace and variable selection; can be opened in its own window |

Panes can be dragged to another place, split, stacked as tabs and resized. A document can be
opened beside or below the others (**View → Open beside/below**, or drag its tab out of the
tab strip). The device view and the I/O configuration can live in their own panes.

## Workspaces

**View → Workspaces** has built-in workspaces and your own:

- **Programming**: tree left, documents in the middle, Symbols/Properties right, Messages and
  Watch as tabs below (the default).
- **Commissioning**: documents above a tall Watch, Messages beside it.
- **Diagnostics**: documents above Watch and Messages, the device view beside them.
- **Devices**: documents and the I/O configuration beside the device view.

**Reset** returns to the default; your own layouts can be saved and deleted. Layouts are
stored in `.studio/layouts.json`. The default layout adapts once to the window width on first
start.

## Visual checks

`--preview-capture <absolute PNG path>` saves one frame of Studio's own window after the
first layout passes; nothing else on the screen is captured. Flags such as `--show-split`,
`--show-device-view` and `--show-help` open a given view for such checks.
