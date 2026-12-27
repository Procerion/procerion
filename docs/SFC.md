# SFC · the chart editor

Norsk: [SFC.nb.md](SFC.nb.md).

Create a Program through "Add object" and choose "Sequential Function Chart
(SFC)". SFC is allowed on all targets that take ST, because Studio translates the
chart to plain ST before building, as for Ladder. STruC++ has no SFC.

SFC written as text in ST (`INITIAL_STEP`, `TRANSITION`, `ACTION`) is also
supported on the Procerion Runtime; see the help page "SFC in text".

## Model

- **Steps** have a name, can be the initial step (exactly one), and have
  actions.
- **Actions** have a qualifier and a target: a BOOL variable or ST code.

  | Qualifier | Effect |
  |---|---|
  | N | While the step is active |
  | S | Set when the step is active, stays until an R (variable only) |
  | R | Reset when the step is active (variable only); R wins over S |
  | P1 | Once when the step becomes active |
  | P0 | Once after the step has become inactive |
  | L | While the step is active, at most the time |
  | D | While the step is active, after the time |
  | SD | Set the time after the step became active, also if it has been left; until an R (variable only) |
  | DS | Set when the step has been active for the time; until an R (variable only) |
  | SL | Set when the step becomes active, reset the time later, also if it has been left; or by an R |

  A variable driven by N, L, D, P1 or P0 is TRUE while at least one of the
  actions holds. A variable cannot be both driven and set/reset (S, R).
- **Transitions** go from one or more steps to one or more steps, with a BOOL
  condition in ST. From several steps: all must be active (simultaneous
  convergence). To several steps: all become active (simultaneous divergence).
  Several transitions from the same step are a selection divergence; the first
  in the list that fires wins.
- In conditions and action code you can write `Step.X` (active) and `Step.T`
  (time active) as in CODESYS. They become `Step_X` and `Step_T` in the
  generated code.

## Execution each cycle

1. Step time: one TON per step (`IN := Step_X`), so `Step.T` counts while the
   step is active and starts at zero when it becomes active again. A step that
   goes back to itself keeps counting.
2. The actions of the steps run.
3. `Step_Xp := Step_X` (for P1 and P0).
4. The transitions are evaluated on the active steps, in priority order. Then the
   source steps are deactivated and the target steps activated.

Generated state in its own `VAR` block: `Step_X`, `Step_Xp`, `Step_T`,
`ProcerionSfcTimer_Step` and `ProcerionSfcFireN`. Names that start with
`ProcerionSfc` are reserved, and `Step_X`/`Step_Xp`/`Step_T` cannot be declared
yourself. The state does not follow RETAIN. After a restart the chart is in its
initial step.

SD and SL have their own timer per action (`ProcerionSfcActN_Run`/`_Timer`), so
they work on after the step has been left. An R on the same variable cancels a
pending SD or SL.

## The editor

- **Diagram view** (the default):
  - The steps stand in rows by distance from the initial step, in the
    transitions' priority order. Steps no transition reaches come last.
  - Branches stand side by side. Simultaneous divergence and convergence are
    drawn with double lines. A selection divergence has its branches below their
    targets, numbered by priority.
  - Transitions back are drawn as jumps ("→ Step").
  - Several transitions from the same row are shifted down, so the conditions do
    not collide.
- **Column view** ("Column" in the ribbon's SFC tab):
  - Each step is a box; the initial step has a double frame.
  - The actions stand to the right of the step.
  - Below the step stand the transitions leaving it, with condition and target
    ("→ Step", "‖" for several). These are jumps as in CODESYS, so the chart
    needs no crossing lines.
- **The ribbon's SFC tab**, there while a chart is open:
  - "New step" adds a step and a transition to it from the selected step.
  - "New transition" adds a transition from the selected step.
  - Move up/down changes the order of the steps, or swaps a transition's
    priority with the next branch from the same step.
  - "New action" adds an action to the selected step.
  - "Auto layout" puts dragged steps back, and "Open macro step" shows the steps inside one.
  - Delete removes the selected step or transition.
- **Properties panel:**
  - For a step: name, initial step, comment and actions (qualifier, variable or
    code, time).
  - For a transition: condition, from steps and to steps, and comment.
- **Problems** stand above the chart and in the project tree. The build stops on
  the first.
- **Keys**, when no text box has focus and no menu is open:

  | Key | Effect |
  |---|---|
  | ↓ / ↑ | Along the chart: from a step to the transition out, and on to the next step; ↑ back |
  | ← / → | The neighbour in the same row, or the next alternative branch from the same step |
  | Alt+↑ / Alt+↓ | Move the selection; a transition swaps priority with the next branch from the same step |
  | Delete | Delete the selected step or transition |
  | Insert | A new step after the selected one, with a transition to it |
  | Enter | Open a macro step |
  | Esc | Out of the macro step, with it selected (only inside a macro) |

  The keys are also in the help text when nothing is selected.
- **Undo and redo** (buttons, Ctrl+Z and Ctrl+Y when no text box has focus).
  Changes within a second, such as typing, become one step. The history is kept
  until Studio closes.
- **Online:** with "Show online values" on, active steps light green with ● in
  front of the name and the step time above the box, in both views. The values
  are `Step_X` and `Step_T` from Watch, for the selected instance.

## Macro steps

A macro step has its own chart inside it. Tick "Macro step" in the properties of
a step without actions. The step then gets two steps inside, `<Name>Start` and
`<Name>Done`. Open the macro with "Open macro step" or by double-clicking the
step. The path above the chart ("Chart › Name") takes you back.

- The macro enters at its initial step. The transitions after the macro step
  wait for the final step, the one step inside without transitions out.
- `Macro.X` is TRUE while one of the steps inside is active. `Macro.T` is the
  time the macro has been active.
- Macro steps can lie inside macro steps.
- Step names are unique in the whole chart, also inside the macros, so `Step.X`
  can be written anywhere.
- A macro step has no actions of its own and cannot be the initial step, as in
  IEC 61131-3 (PLCopen has no room for it either).
- Drawn as a step box with a line at the top and one at the bottom.
- When building, the chart is flattened (`Chart::flatten`). The steps inside
  become ordinary steps, and `Macro_X` is computed as the OR of them first in
  each cycle.

## Drag and drop

- Drag a step in the diagram view to move it. The position is stored as an
  offset from the automatic layout, on a 10 px grid, so the rest follows when the
  chart changes.
- Drag from the handle at the bottom right of a step and drop on another step
  for a new transition. It is selected, so you can type the condition.
- "Auto layout" puts moved steps back.
- Moves are part of undo and redo, and of the positions in the PLCopen export.
  The import uses its own layout.

## Reset

The chart can have a BOOL expression as its reset (the field "Reset" in the
properties when nothing is selected, only in the top chart), like SFCInit in
CODESYS. While the expression is TRUE only the initial step is active: the other
steps are set FALSE first in the cycle (before macro steps and step times),
pending SD/SL are stopped, and no transition fires (`AND NOT
ProcerionSfcReset` on each). The initial step runs its actions, also P1 when it
becomes active again, and the steps being left run P0. Variables set with S keep
their value. `Step.X` can be used in the expression. PLCopen has no reset, so the
export refuses a chart with one.

## SFC in function blocks

Choose "Function Block" and "Sequential Function Chart (SFC)" in "Add object".
Declare the interface with `VAR_INPUT` and `VAR_OUTPUT`, and local variables with
`VAR`.

- The chart becomes a `FUNCTION_BLOCK` in ST. The state is instance memory, so
  each instance runs its own chart from its own initial step.
- The block is called from an ST program, for example `Unit(Start := TRUE);`. It
  is also a project block in FBD and Ladder, with its inputs and outputs as pins.
- The build includes all the device's SFC function blocks. When one of the
  charts stops on a problem, the build stops with the block's name.
- With "Show online values" the editor shows the steps of the selected instance.
- SFC is not allowed in functions (a `FUNCTION` has no memory for the chart).

## PLCopen XML

**Export:** "File → Export PLCopen XML (native SFC)…" with an SFC program or
function block open. The file is TC6 2.01 and includes the POU and its source
dependencies, as the FBD and LD exports do.

- Steps with the initial step, comment and an action block with the actions.
  Qualifier and `duration` are included; a variable becomes `reference`, code
  becomes inline ST.
- Transitions with the condition as inline ST and `priority` in Studio's order.
- A step with several transitions out gets a `selectionDivergence`. A transition
  from several steps gets a `simultaneousConvergence`, and a transition to
  several steps a `simultaneousDivergence`. A step with several transitions in
  gets a `selectionConvergence`.
- A transition back to the same or an earlier row becomes a `jumpStep`, as in the
  diagram.
- Macro steps become `macroStep` with their own `<SFC>` in `<body>`.
- The positions are rough. Other tools draw the layout their own way.
- An SFC block used by an exported program is written as generated ST; only the
  POU you export yourself is written as a chart.

**Import:** "File → Import PLCopen XML…" also takes a program or function block
with an `<SFC>` body. The import follows the connections:

- The source steps of a transition are found backwards through
  `selectionDivergence` and `simultaneousConvergence`.
- The target steps are found forwards through `simultaneousDivergence`,
  `selectionConvergence` and `jumpStep`.
- The priority is `priority`. Without it the left branch goes before the right,
  as IEC 61131-3 says, and otherwise the order in the file applies.
- Conditions can be inline ST, a named transition in the POU (`<transitions>`,
  ST) or a BOOL variable (`reference`), also negated.
- Actions can be inline ST, a named action in the POU (`<actions>`, ST), which
  becomes code, or a BOOL variable. `P` becomes P1, and without a qualifier it is
  N.
- These are refused with a message and never skipped:
  - comments, connectors and FBD/LD elements in the chart;
  - macro steps without a body or with something other than SFC inside;
  - conditions in FBD/LD;
  - IL bodies;
  - the qualifier DL;
  - indicator variables;
  - negated steps;
  - SFC in functions.
- The chart must build, so that the problem list is empty, before the import is
  accepted.

## Tested

- `sfc::tests` checks translation, problems, rewriting of `Step.X`/`.T`,
  editing, stored timed qualifiers (SD, DS, SL) with R cancelling them, macro
  steps and reset.
- Native runs (`--ignored`, need STruC++ and a C++ compiler) build with
  `procerion-runtime build` and run 100 cycles:
  `the_generated_program_runs_on_the_procerion_runtime` (simultaneous
  divergence/convergence, selection divergence, N, P1, S, R, SL, SD),
  `two_function_block_instances_run_their_own_charts`,
  `a_macro_step_runs_on_the_procerion_runtime`,
  `a_reset_runs_on_the_procerion_runtime`.
- `project::tests::an_sfc_program_builds_and_roundtrips` checks build and
  save/open, and `a_chart_with_comments_timed_actions_and_macro_steps_is_saved`
  the project file.
- `sfc_ui::tests` renders the editor headless: rows and branches, undo and redo,
  active steps online, the column view, macro steps, dragging on the grid and
  dragging out a transition with real pointer events.
- `sfc_ui::svg_preview` (`--ignored`, `PROCERION_SFC_SVG=file`) writes the
  editor as SVG, to look at it without a window.
- `plcopen_sfc::tests` covers round trips (export → import gives the same
  chart, also for function blocks and nested macro steps), import in the style
  other editors write, refusals and time literals. The exported files are
  validated against `tc6_xml_v201.xsd`. `import_a_file` (`--ignored`,
  `PROCERION_PLCOPEN_SFC=file`) tries a file from another tool.
- The template "Home brewery (SFC)" (`templates/13-brewing-sfc`) uses all of
  this, and `the_brew_day_runs_on_the_procerion_runtime` (`--ignored`) brews
  through all the steps, with Abort and Hold.

## Next

- No planned SFC steps. Possible: named actions shared between steps.
