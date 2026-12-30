# The assistant in Studio

Studio has a chat panel, "Assistant", that helps technicians through the whole project: planning, devices and
I/O, ST code, build errors, upload and testing. The panel opens with View → Assistant or Help → Ask the
assistant… and can stay open beside the editor in every tab. In a window narrower than 1280 points the
Inspector is hidden while the assistant is open.

## Service and model

- Claude from Anthropic over the Messages API (`POST /v1/messages`), with plain HTTP because there is no
  official Anthropic SDK for Rust. The client is `reqwest` (blocking, rustls) in a thread of its own, so the
  interface never waits for the network.
- Model: Claude Opus 5.6 (default), Sonnet 5.6, Opus 5.5, Sonnet 5.5 or Haiku 5.5, chosen in the panel's settings. Effort `medium`,
  adaptive thinking, streaming, caching of the system text, tools and conversation (`cache_control`), and a
  server-side fallback on refusals (`fallbacks: "default"`, beta `server-side-fallback-2026-07-01`).
- The answer is streamed (SSE) and shown as it is written. Thinking blocks are sent back unchanged.
  They belong to the system text and tools they were made with, so when those are others (a newer Studio, another
  language, the switch for reading the project) all thinking so far is left out once, and the conversation goes on.

## Ollama (a local model)

Under Settings in the panel, choose Service → "Ollama (local model)". Studio fetches the models from Ollama
(`/api/tags`) and which of them support tools (`/api/show` → `capabilities`); models without tools are listed
but cannot be chosen. The default address is `http://127.0.0.1:11434`. Then nothing leaves the machine, and
the panel says so. With another address the panel says where the questions are sent. Ollama needs no key.

- Native `/api/chat` with tools, streamed as one JSON line per part. The conversation is saved as before (in
  the Messages format) and translated for each request: the system text first, tool calls as `tool_calls`,
  tool answers as `role: "tool"` with `tool_name` (errors as "Error: …"), thinking blocks left out. The answer
  is translated back, with `tool_use` when the model calls tools (Ollama reports `done_reason: "stop"` then
  too). The tool loop, the proposals, `check_st` and the saving are the same, and the service can be changed in
  the middle of a conversation.
- The context window is set to 16 384 tokens (`num_ctx`), because Ollama's default is too small for the tools
  and the help pages. Large models can take a while for the first answer.
- Tried against Ollama 0.40.16 with qwen3:14b and gemma4:12b: the model read Main with `read_source` and knew
  the global variables of a GVL (the tests `real_ollama_*`, ignored by default, `PROCERION_OLLAMA_MODEL`).

The chosen service, models, Ollama address and the switch for reading the project are saved in
`.studio/assistant/settings.json` (never a key).

## API key

- Read from the environment variable `ANTHROPIC_API_KEY`, otherwise from the system key ring (service
  "Procerion", account "assistant|anthropic"). The key is pasted into the panel's settings and stored only in
  the key ring, never in the project or in `.studio`.
- The key is never logged and never shown. Error messages show only the HTTP status and the service's text.
- The key ring is read only when the settings are opened or a message is sent.

## The draft (Claude, from 0.999.380)

Claude works on a draft: a copy of the project as it is open in Studio, unsaved changes included, in a temporary
folder. It gets the help, the live tools `get_project_overview`, `find_symbol`, `get_messages` and
`get_watch_values`, and the tools of the MCP server that can write ([MCP.md](MCP.md)), all but `new_project` and
`export_diagrams`: items in ST, FBD, Ladder and SFC, setups such as HMI and alarms, tasks, devices, libraries,
check, build, tests, simulation and the scope's analyses.

- The tools run in a program of their own (`--cli mcp <draft>`, no window), so Studio is not held up and its project
  is not touched. It starts with the first call, "Stop" ends it, and it starts again with the next. It is not given
  the API key or runtime passwords.
- Until Claude has changed something, the draft follows the project in Studio. After that the user's own changes stay
  out of it, and the card says so.
- When Claude ends its turn, is stopped or fails, the difference is one card: new, changed and removed items, with the
  lines of a changed ST source. "Take in" puts it into the open project without saving; files the assistant made
  (recordings, reports) go to `exports` beside a saved project. "Take back" restores the project from before, as long
  as nothing is changed since. "Reject" throws the draft away. A newer card replaces the one before it.
- Taking in replaces the project's content, so a connection to the PLC is ended.
- A project without a PLC has its program in a Main that belongs to none. The first PLC, added by the user or by the
  assistant, takes it over with its objects and task.

## The tools of a local model


| Tool | What |
|---|---|
| `search_help`, `read_help_page`, `get_example`, `list_help_topics` | The help, the same code as `procerion-mcp` |
| `list_templates`, `read_template` | The start page's templates and the example programs, the same code as `procerion-mcp` |
| `get_project_overview` | Devices (model, local modules, couplers) and objects per device; GVLs with their number of global variables |
| `read_source` | Main or an object; FBD translated to ST as Studio builds it, Ladder as JSON. For Main the global variables of the device's GVLs come first, with their comments (at most 400), so I/O variables from the device view are known |
| `find_symbol` | Where a name is declared and used on the active device (Main, ST objects with GVLs, the declarations in FBD/Ladder), the declaration first with the comment that says which module it belongs to; without a hit, similar names |
| `get_messages` | Errors and warnings from the ST check and the build, and the latest status messages |
| `get_watch_values` | The connection to the runtime, the latest Watch values (the variables chosen in Watch) with their age, and forced variables; reading only |
| `check_st` | Checks a candidate for Main or an ST object on the active device: the local structure check and Check ST with the other objects, without changing the project |
| `build_st` | A trial build with the real compiler and tool chain for the controller (as Build: task, I/O, KNX, target), of a candidate or of the project as it stands in Studio; nothing is kept or uploaded |
| `propose_st_change` | A new complete source for Main or an ST object, as a proposal |

The project tools can be turned off with "Let the assistant read the project and the messages"; the assistant
then sees only the help and what the user writes. No tool reads PLC profiles, passwords or the key ring. The
system text tells the assistant to use exactly the name the user gives (`R1_S9_AI1` is not `S9_AI1`).

## Check and trial build before a proposal

The system text asks the assistant to run `check_st` with the whole source and fix what is reported, then
`build_st` with the same source, before it makes a proposal.

- `check_st` builds the same package as Check ST, with the candidate in place of the current source, and puts
  Studio's state back at once. The analysis runs in the assistant's own analysis service, so the user's results
  from Check ST are not changed. The conversation waits for the answer (at most 90 s; "Stop" cancels).
- `build_st` builds as Build would (`configured_build_source` with the candidate in place for the moment, and
  `RuntimePanel::trial_build` with compiler, tool chain, target, task, runtime I/O, KNX and couplers), but in a
  thread and a build folder of its own under `.studio/editor-builds`. The result is not kept: the user's last
  build, Watch and upload are as before, and nothing is sent to the controller. The assistant gets "succeeded"
  with the number of variables and the compiler's warnings, or the compiler's errors. The conversation waits up
  to 5 minutes. Without a source the project is built as it is, for the question "why does it not build?".

One `check_st` or `build_st` at a time.

## Proposals instead of changes

A proposal is shown in the panel with a summary and a line-by-line comparison. "Apply the change" puts it in
through the editor (one undo step); "Reject" discards it. If the source has changed since the proposal, it is
not applied. The assistant learns the outcome with the next message. It cannot save, build for real, upload,
force or start and stop the controller, and FBD and Ladder are read-only.

## The conversation is remembered

The conversation is saved per project file in `.studio/assistant/` (the file name is a SHA-256 of the project
path), after each answer and when a proposal is applied or rejected, never while the assistant is working. It
is loaded when the project is opened, and the panel says the conversation continues from the last session.
"Save as" takes the conversation along to the new file; another project gets its own. An unsaved project is not
saved. "New conversation" deletes the saved one. The file holds the questions, the answers and what the
assistant read, never the API key. A damaged or too large file (over 16 MiB) is not read.

## Keys and limits

- Enter sends; Shift+Enter gives a new line.
- At most 150 API calls per user message with a draft, 25 with a local model; then the panel stops and asks the user to write "continue".
- A tool answer is at most 60 000 characters; an answer from the service at most 8 MiB.
- "Stop" cancels the reading; "New conversation" empties the conversation.

## Tested

The `assistant_api` tests (the stream parser with thinking, text and tool calls, incomplete JSON, the request
and error messages, the Ollama translation) and the `assistant` tests (the tools against a project, proposals
applied through the editor, an outdated proposal, the line diff, and the whole loop against a local test
server: question, tool call, tool answer back and the answer in the panel, also `check_st` waiting for the
check and `build_st` waiting for the trial build or saying so without a runtime package).
`the_assistants_trial_build_uses_the_real_compiler_and_changes_nothing` (workflow tests, ignored) trial-builds a
template with STruC++ and the C++ compiler: the project builds, a broken proposal gives the compiler's errors,
and the project and the user's build are unchanged. `real_check_st_finds_an_undeclared_variable_in_a_candidate`
runs the real Check ST (`PROCERION_TEST_ROOT`, ignored by default). Not tested against the real Claude service
in the test suite.
