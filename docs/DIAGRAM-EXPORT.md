# Diagrams for an electrical design tool

Studio can write the diagrams of a project as pages, so an electrical design tool such as OpenECraft
can show the PLC program in its own drawing set (Studio 0.999.374). This page describes the files for
those who read them.

Project → Diagrams for the electrical design… switches the export on for a project and chooses the
page size. From then on the files are written each time the project is saved.

There are three projects with their pages to try in
[examples/diagram-export](../examples/diagram-export/README.md).

## The folder

```text
plant/
  Plant.procerion
  diagrams/
    index.json
    .gitattributes         keeps Git from changing line ends, and with them the hashes
    dgm-3f0c…e1.svg        one diagram, or its first sheet
    dgm-3f0c…e1-2.svg      its second sheet
```

A diagram is one FBD network, one Ladder network, or one SFC chart with its macro steps. Structured
text is not exported, and neither are the blocks of locked libraries.

A file is written only when its content changed, each by writing a new file and renaming it. The index is
written last, so every file it names is there. Studio removes a sheet that the previous index listed and
that is no more; it touches no other file in the folder.

## The ID

Each diagram has an ID, `dgm-` and 32 hexadecimal digits. Treat it as plain text. It is kept in the
project file and stays when the network or the program is renamed, moved or changed, when the project
file is renamed or moved, and in a clone of the repository. A copy of a network or a program gets an ID
of its own. A diagram that is deleted takes its ID with it.

Remember the path of the folder and the ID of the diagram. The file names follow from the ID, but read
them from the index, since the number of sheets can change.

## index.json

```json
{
  "format": 1,
  "project": {
    "id": "prj-0123456789abcdef0123456789abcdef",
    "name": "Plant",
    "file": "Plant.procerion"
  },
  "paper": { "name": "A3", "width_mm": 420.0, "height_mm": 297.0 },
  "diagrams": [
    {
      "id": "dgm-0123456789abcdef0123456789abcdef",
      "title": "Pumps · Network 2: Circulation pump",
      "controller": "PFC200",
      "program": "Pumps",
      "language": "LD",
      "network": 2,
      "sha256": "…",
      "sheets": [
        { "file": "dgm-0123456789abcdef0123456789abcdef.svg", "sha256": "…" }
      ]
    }
  ]
}
```

| Field | Meaning |
|---|---|
| `format` | 1. New fields can come within a format; ignore those you do not know |
| `project.id` | The project's own ID; a copy made with Save as has the same |
| `project.file` | The project file in the folder above |
| `controller` | The PLC the program belongs to; left out for a program of the project |
| `language` | `FBD`, `LD` or `SFC` |
| `network` | The network's number in the program, from 1; left out for a chart. It changes when networks are moved |
| `sha256` | Of a sheet: the file. Of a diagram: the hashes of its sheets, joined with line feeds |

A diagram changed when its `sha256` did. Nothing in the files depends on the date, the version of
Studio, the language of its windows or the computer, so a project saved again without changes gives the
same files. A new version of Studio may draw a diagram differently.

## The pages

- SVG with `width` and `height` in millimetres and a `viewBox` in the same units, on its side: A3 (420 × 297),
  A4 (297 × 210) or ANSI B (431.8 × 279.4). All sheets of a project have the same size.
- Black on white; a network that is switched off is grey and says so.
- Only `rect`, `polyline`, `polygon`, `circle`, `text`, `title` and `g`. No scripts, style sheets, links, images or
  embedded fonts. Texts ask for Arial or another sans-serif font.
- The title and the comment of the diagram stand at the top, inside a margin of 10 mm. There is no frame or
  title block; those belong to the drawing set.
- A diagram too large to read on one page is cut into sheets, between its blocks where that is possible. «→ 2» at an
  edge says that the line goes on at sheet 2. The macro steps of a chart are sheets of their own.
- Names longer than their place end with «…»; the whole text is in the element's `title`.

## One folder, one project

The folder belongs to the project file named in the index. If another project is saved beside it, Studio
leaves the folder as it is and says so. When the project file is renamed, the folder follows it.
