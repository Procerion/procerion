# Design direction

The visual style of Studio. The Norwegian original (GUI v0.115–v0.119) is
[DESIGN.nb.md](DESIGN.nb.md); the arrangement of panes is in [LAYOUT.md](LAYOUT.md).

## Look

- **Procerion Dark** is the default: dark blue-grey surfaces with clear difference between
  editor, panel and toolbar, small roundings and tight spacing.
- Orange is the accent: the active tab, selection and the primary build action. Cyan marks
  declared types, green running signals and trends. Warnings and errors use the theme's own
  warning and error colours (`theme::warning()`, `theme::error()`), never fixed yellow or red.
- Light themes in vendor colours can be chosen as the theme; a package may also give
  its own branding colours.
- All icons (build, start, stop, objects, scope glyphs) are drawn in Rust; there is no icon
  font. Use only glyphs the bundled fonts contain (for example «×», not «✕»).

## Panels

- **Symbols** opens by default in the inspector: the compiler's model from the last analysis
  (names, types and scope across the device's ST), or the local model of the POU at the
  caret. Search covers name and type; a click selects the declaration.
- **Properties** shows the selected element of a graphical editor, or the language profile.
- **Watch** has its values, the trace of one variable and the variable selection side by side
  when wide, as tabs when narrow.
- Document tabs keep title and close button in one cell, with the orange line across the
  whole active tab.

## Principles

- No sample values, simulated plants or controls that look working but are not; an empty
  panel explains why it is empty.
- No copied images, icons or other assets from CODESYS, Blender or vendors.
- Texts go through the translation catalogue (English, Norwegian, German, French).
