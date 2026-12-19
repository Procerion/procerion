# Layout

How the Studio window is organised. The Norwegian original (28 October 2026, before the
dockable panes) is [LAYOUT.nb.md](LAYOUT.nb.md); the visual style is in [DESIGN.md](DESIGN.md).

## Panes

The structure follows CODESYS, with a menu bar and a compact toolbar at the top, and the
rest made of dockable panes (egui_dock):

| Pane | Content |
| --- | --- |
| Project | the project tree: devices, programs and objects, libraries, tasks, I/O, device view, KNX, traces, symbols, recipes, alarms, data sources, visualisations |
| Documents | the editors as tabs (ST, FBD, Ladder, SFC, Visu Designer, task configuration, scope …) |
| Inspector | Symbols and Properties of the active editor (toolbox for FBD and Ladder) |
| Messages | checks, build output and the status of the connection |
| Watch | values, trace and variable selection; can be opened in its own window |

Panes can be dragged to another place, split, stacked as tabs and resized. A document can be
opened beside or below the others (**Window → Open beside/below**, or drag its tab out of the
tab strip). The device view and the I/O configuration can live in their own panes.

## Workspaces

**View → Layout** has built-in workspaces and your own:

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
