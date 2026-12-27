---
title: Panels and layouts
category: studio
keys:
---
The project tree, the documents, Symbols and properties, the message panel and Watch are panels you can arrange yourself. A layout you have muddled is always one click from the default.

## The ribbon

- The tabs at the top (Home, Insert, Online, Debug, Analysis, Project, View) hold the commands in named groups. In a narrow window the groups show smaller commands, then only the icons; the name stands in the tooltip.
- An open FBD, Ladder or SFC program, and a visualization in Visu Designer, has a tab of its own (FBD, Ladder, SFC or Visu) with its tools: edit, insert, arrange, view and the rest. It comes with the document and goes when you leave it. Over the drawing stands only one row with what you use all the time, such as undo and redo.
- Symbols and properties are shown beside programs. Pages of settings, such as alarms and recipes, use the whole width, and the panel comes back when you open a program. A question mark by the name of a page explains what the page is for.
- Build, Build and upload, Simulate, Start, Stop and Connect are always at the right of the tabs.
- Ctrl+F1 or a double-click on a tab folds the ribbon to its tabs. A click on a tab then shows its commands until you use one.
- Ctrl+Shift+P finds any command by its name. In the ST editor the same keys open the editor's own commands.
- File has the project commands, and all the former menus under All menus.

## Arrange the panels

- Drag a panel by its tab onto the arrows that appear: left, right, above, below, or the middle to stack it as a tab beside another panel.
- Drag it outside the panels to float it as a window, and back onto the arrows to dock it again.
- Drag the line between two panels to resize them.
- Close a panel with × on its tab; bring it back under View (Project tree, Message panel, Watch, Properties). It comes back where the default layout has it.
- The documents always stay; they cannot be closed or floated.
- Two documents at once: drag a document tab out of the tab strip (let go low in the window to put it below), right-click the tab → Open beside or Open below, or use View → Open beside. It puts the active document in a pane of its own, which you can drag, stack or float like the others. Click into a pane to make its document the active one (Symbols, Properties and shortcuts follow it). Right-click its tab → Back into Documents, or × to close the document. Documents beside the others are not saved with a layout.
- Watch: Open in its own window puts Watch in a real window of its own, which you can move to another screen; close it, or Bring Watch back here, to return it to its panel. The Watch graph has its own window button too.

## Layouts

- View → Workspaces → Reset layout: back to the default (tree left, documents in the middle, Symbols and properties right, messages and Watch as tabs below).
- Workspaces: Programming is the default; Commissioning gives Watch a tall panel with the messages beside it and leaves out Symbols and properties.
- Save the current layout as: give it a name and choose it later under Saved layouts; × deletes it. A name that exists is replaced. At most 20.
- Studio remembers your layout between sessions, per user (`.studio/layouts.json`). Floating windows open again at a default place.
- In the Visu designer and the CNC page the message panel, Watch and Symbols and properties step aside for room (Symbols also in Libraries) and come back when you leave.

## Notes

- See also [[GETTING_STARTED]] and [[WATCH]].
