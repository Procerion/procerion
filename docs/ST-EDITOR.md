# The ST editor

The Structured Text editor in Procerion Studio: what it shows while you type, how it
navigates, the checks before and during a build, and where its knowledge comes from. The
Norwegian [ST-EDITOR.nb.md](ST-EDITOR.nb.md) is the first design note (one editor with a
portable base and optional dialects), which still holds.

## One editor, two sources of knowledge

- **Local text model** (`crates/st-language`, no GUI or OS dependencies): lexer, colours,
  structure (block pairs), declarations, snippets and local checks. It works at once and
  without any tool installed.
- **Language service**: `scripts/st-language-service.mjs` runs the STruC++ compiler's
  analyser (0.8.1 when installed, otherwise 0.7.0) in its own Node process, with JSON lines
  over stdin/stdout. It gives diagnostics, types, symbols, declaration targets, references
  and signatures. The source passes through the same rewriting as a build
  (`scripts/st-rewrite.mjs`), and positions are mapped back to what you wrote.

Semantic answers are only used for the exact source they were computed from. When the text
changes, results are marked out of date and their links are disabled until the next
analysis; the local model fills in meanwhile.

## While typing

- Colours for keywords, types, comments (`//`, nested `(* *)`, `/* */`), pragmas (`{ }`),
  strings, typed and based literals (`T#1s`, `16#FF`, `INT#5`).
- **Completion** from two characters or Ctrl+Space: keywords, types, snippets for IF, CASE,
  FOR, WHILE, REPEAT and POUs, local variables, analysed globals, project and library
  functions and function blocks, members after `.` (FB ports, struct fields, methods), and
  named arguments (`:=` for inputs, `=>` for outputs) inside a call. The list shows a short
  description; F1 opens its help page.
- **Signature help** in a call shows the active parameter, for project blocks and the
  standard blocks.
- Enter indents after `THEN`, `DO`, `OF`, `VAR` …; closing words (`END_IF`, `ELSE`) move back;
  Backspace removes one indent step; brackets and quotes pair.
- Hover over code shows the declaration or the help text.

## Navigation

| Key | Action |
| --- | --- |
| F12 | Go to the declaration (also in another object) |
| Alt+F12 | Peek at the declaration without leaving |
| Shift+F12 | Find references (filter, copy, previous/next, assignment targets only) |
| Ctrl+I | Symbol information: type, kind, scope, declaration, uses |
| Alt+Left / Alt+Right | Back and forward through the navigation history |
| Ctrl+T | Go to an analysed symbol in the project |
| Ctrl+G | Go to line (and column) |
| F6 / Shift+F6 | Next/previous occurrence of the word |
| F8 / Shift+F8 | Next/previous message (check or build error) |
| Ctrl+Shift+\ | Jump to the matching bracket or block word |
| F1 | Help: the selected completion, the word under the mouse or the caret, or the block of the call |

The outline lists declarations by section, with search, and **Symbols** shows the analysed
model of the device's programs, globals and types.

## Editing

| Key | Action |
| --- | --- |
| Ctrl+F | Search and replace in the object (match case, whole word) |
| Ctrl+Shift+F | Search in the whole project (literal, or regex when chosen) |
| Ctrl+/ | Comment or uncomment lines |
| Tab / Shift+Tab | Indent / unindent selected lines |
| Alt+Up / Alt+Down | Move lines |
| Ctrl+D | Duplicate lines |
| Ctrl+Enter / Ctrl+Shift+Enter | New line below / above |
| Shift+Alt+F | Reindent the document (four spaces; only leading whitespace changes) |
| Ctrl+Alt+F | Reindent the selected lines |
| F2 | Rename a local variable (checked against the analysis) |
| Ctrl+Shift+P | Command palette |
| F7 | Build the active program |

Help examples with fields to fill in (`(* @fields … *)`) are inserted with **Insert into the
editor**, and Tab moves between the fields. Use ⌘ instead of Ctrl on macOS.

## Checks

**Local checks** run on every change and appear in Messages (and as marks in the editor):
unbalanced blocks, declarations without a type or with a missing `;`, `NOT` on an integer
variable (STruC++ gives logical not, CODESYS bitwise), octal-looking literals such as `0755`,
and similar. Warnings do not stop a build.

**Check ST** (and live checks shortly after you stop typing) sends the device's program with
its functions, function blocks, GVLs and DUTs to the language service and shows the
compiler's parser and semantic findings with types. At most 200 findings are shown; the
source may be up to 1 MB.

## Build diagnostics

A build merges the device's objects into one source with an origin for each object. Errors
from STruC++ (and from the C++ step) are mapped back to the object and its own line, with
the message, the source line and the compiler's suggestion; a click opens the tab at the
position. A link is disabled if the line has changed since the build. FBD, Ladder and SFC
errors point at the block, rung or step that generated the code. The build log shows the
phases (rewriting, ST, C++, packaging) and the build folder for later inspection.

## Dialects and profiles

The base is portable ST after IEC 61131-3 (see [IEC61131-3.md](IEC61131-3.md) for what the
Procerion Runtime supports). A dialect profile may add named extensions, such as CODESYS's
`AND_THEN`/`OR_ELSE`, with their own colour and hint; extensions are never silently part of
every project. What a target accepts is decided by its compiler and runtime, not the editor.
