# Project templates (schema 1)

Each template is a folder containing `template.toml` and its own resources.
Start scans `templates/*/template.toml` and your own template folder (see
below). **Load template…** also opens a manifest from another folder for the
current session. To keep it in the catalog, copy the complete folder into your
template folder (or install it as a package) and choose **Reload templates**.

Templates are data, not scripts. Creation never downloads packages, connects
to a controller or writes physical I/O. The result is an unsaved project; use
Save As to choose its name and location. Existing unsaved work uses the normal
save/discard/cancel guard.

```toml
schema_version = 1
id = "com.example.my-application"
name = "My application"
description = "A reusable application starter."
category = "Building automation"
order = 20                        # optional catalog sort key; default 1000
main = "Main.st"                  # optional: omit for a blank Main
cover_image = "images/cover.png"  # optional
featured = 1                      # optional: in the start window's slideshow, in this order

[[hardware]]
id = "controller"
name = "OpenPLC"                 # IEC identifier used in the device tree
package = "org.procerion.openplc"
model = "openplc-v4"
selected = true
required = false

[[libraries]]
id = "controls"
name = "My control blocks"
version = "1.0.0"
description = "Editable, reusable ST source blocks."
selected = true
required = false

[[libraries.sources]]
name = "FB_Control"
kind = "FunctionBlock"            # Program, Function, Gvl and Dut also supported
file = "sources/FB_Control.st"

[[steps]]
title = "Controller"
description = "Choose the controller profile."
image = "images/controller.png"   # optional, independent picture for this step
hardware = ["controller"]

[[steps]]
title = "Software"
description = "Choose reusable blocks."
image = "images/software.png"
libraries = ["controls"]
```

Omit all `[[steps]]` sections for **direct creation without a wizard**. Selected
and required resources are then included automatically. A wizard ends with a
project-tree preview of Main, device profiles and the selected source objects; `required` resources cannot be deselected. Resources
not exposed by a step retain their defaults. IDs must be unique across hardware
and software libraries. Source names must be unique across the template and
must match the names in their ST declarations. Main is reserved.

Hardware entries refer to **already installed runtime/device profiles** from
the package catalog. Missing selected profiles stop creation with their package
and model IDs. Selection cards show installation status, and Create project
is disabled if a selected profile is missing. Wizard step headings can be
clicked to revise choices before creation. This does not install CODESYS `.package` files, import passive
device-description collections, or configure a remote-I/O rack.

Software libraries currently mean **source snapshots**, copied to each selected
controller (or local POUs for an offline template). They are saved inside the
`.procerion` project and project FBs are available through the existing FBD
project-block catalog. Versions describe the recipe's library contents; this
is not yet a managed library dependency, lockfile or update subscription. ST
sources still need Check ST/build validation for the chosen target.

### Libraries from the library catalogue

`[[catalog]]` names a library of Studio's library catalogue by its `id` and exact
`version` (at most 16). When the project is made, each one is added to every controller
as a library reference with its lock, as **Add** in the library catalogue does, so the
project can later be upgraded to a newer version of the library. A library that is not
in the catalogue, or that does not suit the controller, is named in the message after
creation; the rest of the project is still made. See `14-energy-metering`.

```toml
[[catalog]]
id = "org.procerion.library.mbus"
version = "0.5.0"
```

All assets use relative forward-slash paths inside the template folder.
Absolute paths, parent traversal and links resolving outside it are rejected.
Source and manifest files are limited to 1 MiB each. Selected source content
is limited to 8 MiB and 2048 generated POUs. Pictures support PNG, at most
8 MiB and 4096×4096 pixels. Missing or unsupported pictures use the built-in
illustration and expose the reason on hover; they do not block creation.

## Complete projects

A template can also be a finished project: `project = "Name.procerion"` names a
saved project file in the template folder, and `highlights` (at most 12 lines of
at most 160 characters) say what it contains. Such a template has no `main`,
`[[hardware]]`, `[[libraries]]` or `[[steps]]`. Creating it opens the whole
project (devices, programs, task, visualizations, alarms, recipes, traces) as a
new, unsaved project with its own project id; Save As gives it a name and place.

```toml
schema_version = 1
id = "org.procerion.brewing"
name = "Home brewery"
description = "Brew day and fermentation with a ready HMI."
category = "Application example"
order = 15
cover_image = "cover.png"
project = "Brewing.procerion"
highlights = ["HMI with the pages Brew day, Fermentation, Recipe and Alarms"]
```

The project file of a supplied template is generated from the ST sources in its
`src/` folder by a test in Studio (`template_brewing.rs`, `template_ventilation.rs`), so the sources and the
project never drift apart. After a change, rewrite it with
`PROCERION_WRITE_TEMPLATES=1 cargo test --manifest-path crates/studio/Cargo.toml --bin plc-studio template_brewing::tests::the_template_project_is_in_step_with_its_sources`.

## Texts per language

A template shows its texts in the language Studio runs in when the file
`translations.toml` beside `template.toml` has a table for that language (`nb`,
`de`, `fr`, or another code of 2 to 5 lower-case letters and `-`). The texts
are kept out of `template.toml` because Studio before 0.999.277 refuses unknown
fields there; it does not read `translations.toml` and shows the template in
English. Every key is optional; a missing text falls back to the plain one in
`template.toml`, and a category without its own text uses Studio's translation
of the built-in categories.

```toml
[nb]
name = "VVS"
description = "Varmebehov med hysterese og et applikasjonseksempel du kan endre."
category = "Brukseksempel"          # optional
highlights = ["…"]                  # all lines, in place of the plain ones

[[nb.steps]]                        # one per step, in the order of [[steps]]
title = "Mål for prosjektet"
description = "…"

[nb.hardware.controller]            # by the id of [[hardware]]
name = "OpenPLC"
approach = "…"
limitations = "…"

[nb.libraries.core]                 # by the id of [[libraries]]
name = "Grunnleggende styring"
description = "…"
```

Studio rejects a template with more than 16 languages, more step texts than
steps, hardware or library ids the template does not have, texts over 2000
characters, or highlights beyond the plain limits. Search in the start window
finds a template by its plain texts and by those of the current language.
Template packages carry the file like the template's other files.

## Your own templates and template packages

Templates are not built into Studio. Besides `templates/` next to Studio, the
start page reads **your template folder**: `Documents/Procerion/Templates` in
your home folder, or the folder in the environment variable
`PROCERION_TEMPLATES`. Templates there are shown under **My templates**. A
built-in template comes first when two templates have the same id.

- **File → Save as template …** makes the open project a template in your
  folder: name, description, category, highlights (one per line) and a PNG
  cover. The template gets a new id (`user.<name>-<8 hex digits>`). Connections
  (address, user, profile name and CA certificate) are never included, and
  passwords are never in a project file. The project information about the
  customer and plant (customer, site, responsible, contact, revision, status,
  notes, embedded documents) is left out unless you tick it.
- **Export template …** (in the template details on the start page) writes any
  template as one file, `Name.procerion-template`, to send to another user.
- **Install template …** on the start page installs such a file into your
  folder. Studio first shows what it holds (name, files, size, whether it
  replaces a template you have), and nothing in it is run. A package with the
  id of a built-in template is refused.
- **Show in folder** and **Delete template …** work on your own templates.

A template package (format 1) is a zip file: `procerion-template.toml` first,
with the template's id, name, the Studio version that wrote it and every file
with its size and SHA-256, followed by the template folder's files (hidden
files and links are left out). Installing reads only the listed files, checks
each against its size and SHA-256, refuses absolute paths, `..`, backslashes,
drive letters and hidden names, writes them to a new folder, reads the template
there and only then puts it in place. At most 256 files and 96 MiB.

The same packages are meant for a shared online template store later: the store
will be a list of packages, and Studio will fetch one only when you ask.

Included complete projects:

- Home brewery (`11-brewing`): brew day, fermentation, HMI, alarms, recipes,
  traces and a model of the brewery for Simulate. See its README.
- Air handling unit (FBD) (`12-ventilation`): the program drawn in seven FBD
  networks with two ST project blocks, HMI, alarms, traces and a model of the
  unit for Simulate. See its README.
- Home brewery (SFC) (`13-brewing-sfc`): the home brewery with its brew day
  drawn as an SFC function block (macro steps, a parallel branch, a selective
  branch with a loop and a reset). See its README.
- EV charging with electricity prices (`15-ev-charging`): spot prices from the
  internet into a price series, a charging plan for the cheapest hours before
  the car must be ready, and the charger's current limit over OCPP, with HMI,
  alarms and a trace. Its README describes the recipe step by step.
- Power quality in a switchboard (`16-power-quality`): voltages, currents,
  harmonics, dips, swells and interruptions measured every millisecond in a
  simulated switchboard, with HMI, alarms, ten scope views and five recordings
  to open in the scope. It was made through the MCP server; its README shows how.
- Demand-controlled ventilation (`17-demand-ventilation`): an air handling unit
  with a heat recovery wheel and four zones of a school that get air after CO₂
  and temperature, with a model of the building, faults, night cooling, HMI,
  alarms, ten scope views and seven recordings, among them whole days. Made
  through the MCP server.
- Hydronic heating with a heat pump (`18-hydronic-heating`): the boiler room of a
  block of flats with a ground-source heat pump, an electric boiler after degree
  minutes and a power limit, radiators, floor heating and hot water, with a model
  of the plant and the house, faults, HMI, alarms, nine scope views and seven
  recordings. In ST, FBD, SFC and Ladder. Made through the MCP server.
- Bottling line (`19-bottling-line`): a filler with four nozzles, a capper, a
  checkweigher, a pusher and a case packer, with tracking of every bottle, filling
  times learned from the scale, change of bottle, recipes, causes of stops and
  OEE, and a model of the line, faults, HMI, a big board, alarms, nine scope views
  and eight recordings. In ST, FBD, SFC and Ladder. Made through the MCP server.
- Traffic lights at a junction (`20-traffic-lights`): greens that follow the traffic,
  buttons for people, priority for a bus and an ambulance, a monitor that makes the
  signals flash after a fault, and a model of every car, with HMI, a map from above,
  alarms, eight scope views and nine recordings, among them a whole day. In ST, FBD,
  SFC and Ladder. Made through the MCP server.
- Model railway (`21-model-railway`): two trains on a digital railway (DCC) with a station,
  points and a level crossing, run through a Z21 command station or one that speaks its
  protocol, with the library Model railway. A simulated station and railway are built in,
  with faults, HMI, the railway from above, alarms, six scope views and eight recordings.
  In ST, FBD, SFC and Ladder. Made through the MCP server; not tried on a real railway yet.

Included starters:

- Motion / CNC: operation request/status logic; no axis, spindle or G-code driver.
- HVAC: heating-demand hysteresis.
- Building Automation: occupancy, lighting and ventilation demand signals.
- Solar / PV: self-consumption, import and export power calculations.
- Home Automation: lighting demand with manual override priority.
- Elevator: floor-request validation for offline learning; no lift movement,
  door control or safety functions.
- OpenPLC, portable ST and Empty project remain available as general starters.

Each illustrated application has a Main program already calling its required
FB, a target-selection step and a library-selection step. The default is an
offline project. Optionally include the installed OpenPLC profile. Six supplied
cover images are also used as step images, copied unchanged from the user's
artwork. Cards crop pictures proportionally, and selecting a card reveals the
details/create controls. `order` controls catalog order (lower numbers first).

These are editable development examples, not certified equipment applications
or complete vendor libraries. Check ST/build for your target and configure the
actual device/I/O separately.


OpenPLC hardware entries may optionally specify `modbus_config = "modbus_master.json"`. The relative JSON asset uses the existing runtime Modbus schema and size limits, is validated on load, and is imported as a disabled project draft for that selected device. It never enables polling or starts a service during template creation. Other device families are rejected. The project preview explicitly marks the recipe as excluded from builds.
