# Diagrams for an electrical design tool: examples

Three projects as Studio saves them with Project → Diagrams for the electrical design… switched on. Each
folder has the project file and, in `diagrams`, the pages with their index. Use them to try reading the
format in [docs/DIAGRAM-EXPORT.md](../../docs/DIAGRAM-EXPORT.md) without installing Studio.

| Folder | Diagrams | Shows |
|---|---|---|
| [pumps](pumps/) | Ladder, A4 | A network cut into two sheets, parallel contacts, function blocks, a network that is switched off |
| [ventilation](ventilation/) | FBD, A3 | Seven networks of an air handling unit, values on pins, wires that branch |
| [brewing](brewing/) | SFC, ANSI B | A chart with parallel branches, and its macro steps as sheets of their own |

Things to try:

1. Read `index.json`, and show the first sheet of a diagram as a page.
2. Remember the folder and a diagram's `id`. Open the project in Studio, rename or move that network, and save:
   the ID and the file name are the same, `title`, `network` and `sha256` are new.
3. Save again without changes: no file is written.
4. Show `Pumps · Network 2` with both its sheets. They refer to each other at the edges.

The files are made by Studio's own code; a test keeps them in step with it. They are under the MIT licence,
as the other examples.
