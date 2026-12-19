# MCP server (`procerion-mcp`)

`procerion-mcp` (version 0.3.0, `crates/mcp`) is Procerion's server for the Model Context Protocol (MCP), a
process of its own. It lets an AI assistant explain things with the same text and examples as the
help in Studio, and read a saved project.

## The help

Without options the server reads only the built-in help (`procerion-help`): no project file, no network and
no passwords or tokens. It cannot change anything.

Tools:

- `search_help` (`query`, `language`): pages whose title, keys or text contain all the words.
- `read_help_page` (`id`, `language`): the whole page as Markdown. Takes a page ID (`TIMERS`) or a keyword the
  page explains (`TON`, `FUNCTION_BLOCK`, `INT_TO_REAL`). Links become "title (page ID)", and the examples
  stand as complete programs.
- `get_example` (`name`): the whole program, the code Studio inserts at the cursor, the declarations it needs
  and the fields to fill in.
- `list_help_topics` (`language`): all pages by category and the names of the examples.

`language` is `en` (default), `nb`, `de` or `fr`. Resources: `procerion-help://<language>/<ID>` (Markdown)
and `procerion-help://examples/<NAME>` (ST). The tools are marked `readOnlyHint`.

## Templates and example programs

The templates from the start page (`templates/*`: `template.toml`, README and the ST sources) and the example
programs (`examples/st/*.st` and Blink) are built into the server, with no files beside the program. Always
available, also without a project:

- `list_templates`: the templates in the start page's order with name, ID, category, what they are for and
  which controllers they offer, and the example programs with their first comment line.
- `read_template` (`name`): one template (name, ID or folder, for example `HVAC`,
  `org.procerion.hvac-starter`, `04-hvac`) with its choices (controllers, libraries), README and all its ST
  sources, Main first; or one example program. The sources build with Studio's compiler.

The assistant in Studio gets the same tools (see [ASSISTENT.md](ASSISTENT.md)).

## The project

With `--project <file>` the server also reads a Procerion project file (`.procerion`). The file is read again
on every call, so the assistant sees what Studio last saved; unsaved changes are not included. The file is
read as TOML, not through Studio's model, and every schema version is accepted. The server never writes to the
file.

Tools (only when a project is given):

- `project_overview`: name, customer, revision, devices (model, task interval, couplers and modules, local
  K-bus, KNX), all objects with type, language and device, and the visualisations.
- `read_object` (`name`, optional `device`): the ST source as written, or for FBD and Ladder the declarations
  and the networks or steps as JSON. If the name exists on several devices (for example Main), the device must
  be given.
- `list_io`: couplers and modules per slot, local K-bus, KNX setup and runtime I/O per device, and every
  variable with an address (`AT %I…`, `%Q…`, `%M…`) with the object it stands in.
- `find_symbol` (`name`): every line where the name stands as a whole word (regardless of case), as
  object:line, and the FBD and Ladder objects that mention it.

**Secrets:** the connection profiles (`connection`: endpoint, user name, certificate) are never read out, and
keys that look like secrets (password, token, secret, credential, pem, private, `*_key`, user) are removed from
everything shown. If the file is invalid, the error gives only the line number, not the content. Answers over
200 KiB are cut; files over 64 MiB are refused.

## Protocol

JSON-RPC 2.0 over stdin/stdout, one message per line (MCP stdio). Protocol version 2025-06-18, 2025-03-26 or
2024-11-05, as the client asks. A line over 1 MiB is refused with an error and skipped without being read into
memory.

## Setting it up in an assistant

```json
{ "mcpServers": { "procerion": { "command": "C:\\Procerion\\procerion-mcp.exe",
    "args": ["--project", "C:\\Projects\\Plant.procerion"] } } }
```

Without `args` the assistant gets only the help and the templates.

## Tested

`crates/mcp/tests/protocol.rs`: initialisation and version choice, the tools and resources against the actual
help content, errors (unknown method, unknown tool, invalid JSON, unknown language, URIs outside the help) and
the program over stdio. The project: a test project with two devices, a GVL with addresses, an FBD program and
connections full of secrets; all four tools, that no secret ends up in the answers, that the file is read again,
an invalid and a missing file, and `--project` over stdio.

## Next

The build log and the unsaved content in Studio, checking and building ST, and Watch values from the simulator
or a runtime. Changes go through Studio as proposals with undo; writing, forcing and uploading are blocked or
need a confirmation for each action.
