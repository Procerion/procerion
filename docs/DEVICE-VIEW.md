# Device view in Studio

Norsk: [DEVICE-VIEW.nb.md](DEVICE-VIEW.nb.md).

Goal: PLCs and couplers are shown as they are connected, in a device view in the
style of TIA Portal ("Device view" with a device overview). I/O is mapped by
typing a variable name and choosing a type; "Insert into Main" makes the
declarations. Main is where the mappings live: the table reads back which
variables Main already has at each address.

This page records how the device view was built, step by step. Later work
(fieldbuses, field devices, PROFINET, BACnet/IP, EtherNet/IP, EtherCAT) is
described in [FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md),
[PROFINET.md](PROFINET.md) and the help page "Device view" in Studio.

## Step 1 – Studio 0.991.0 (done)

- **The project tree** (all devices, from 0.992.0): "Device view" with the
  stations below it – the PLC itself and each 750-362 coupler – then KNX (the
  Procerion Runtime only) and Connection. The old module tree (Devices / Remote
  I/O) is under "Advanced (OpenPLC I/O)". For OpenPLC devices "I/O configuration
  (OpenPLC)" is visible, because OpenPLC maps remote I/O through its own Modbus
  slaves with other addresses; the device view warns about this and does not let
  Main be changed there. 0.991.0 showed the device view only for Procerion
  devices, so projects with an OpenPLC device (such as Blink) did not find it.
- **Stations:** the PLC's own K-bus modules (`local_io`, project schema 15:
  controller, modules, given sizes) and the couplers (`remote_io`). Both use the
  same address calculation (`io_addresses::layout`): word modules first in slot
  order, then the digital bits packed.
- **The rack:** controller/coupler first, then the modules. Studio draws the
  modules itself with a colour code (DI yellow, DO red, AI green, AO blue,
  complex purple). When WAGO I/O-Check is installed, its pictures are used (the
  controller's own picture, generic module pictures); they are read from the
  installation and never copied or shared. A click selects a module. The tool
  bar: add a module (a list of known articles or a free article number), move,
  remove; for couplers "Read from the coupler" (the module list 0x2030 and the
  sizes) with differences per slot and "Use the coupler's module list". Name,
  IP:port and Unit are edited in the header; the runtime set-up can be copied.
- **Device overview** with a type per row:
  - digital channel: `BOOL`
  - the digital areas byte by byte: `BYTE`, or `WORD` from an even byte
    (`Inputs AT %IW16 : WORD`)
  - analogue channel: `INT`, `UINT`, `WORD` or **REAL (scaled)** with a raw and
    an engineering range: `Level_Raw AT %IW0 : INT;`, `Level : REAL;` and the
    scaling line first in the program (inputs) or last (outputs)
  - complex modules: `ARRAY OF BYTE`, or **Block** for the 750-643
    (`FB_MPBUS`), 753-647 (`FB_DALI_EASY`) and 750-652 (`FB_SERIAL_24`): both
    byte areas, the instance and the call `Damper(Inputs := Damper_In, Outputs
    := Damper_Out, Enable := TRUE);` first in the program. The message says
    which libraries the blocks need.
  - rows where Main already has a variable show its name and type ("in Main")
- The generated code has been compiled with STruC++ (scaling, WORD area and the
  MP-Bus block).

## Step 2a – Studio 0.993.0 (done)

- **Network view:** "Device view" in the tree (or "Network" at the top of the
  tab) shows the PLC at the top, the Ethernet line and the couplers below it,
  with name, IP address, Unit and a miniature of the rack (one stroke per module
  in its type colour). Couplers without an IP address are marked. A click on a
  box opens the station; "+ Coupler 750-362" adds a new one. The stations in the
  tree each open their station.
- **Structure per module:** choose a digital or analogue module in the rack,
  give the structure a name and press "Insert as structure". Studio makes the
  data type (`ST_750_466`, one member per channel) as a DUT object under the
  device when it is missing, and adds helper variables at the addresses
  (`Tank_AI1 AT %IW0 : INT;`), the structure (`Tank : ST_750_466;`) and the
  copying: inputs first in the program (`Tank.AI1 := Tank_AI1;`), outputs last
  (`Pump_DO1 := Pump.DO1;`). STruC++ does not accept a direct address as the
  target of an assignment, and digital modules are not byte-aligned, hence the
  helper variables. Complex modules are mapped as a byte area or a block.
  Compiled with STruC++.

## Step 2b – Studio 0.994.0, runtime v0.5.1, adapter v0.4.2, plugin API v1.10 (done)

- **The K-bus table from the PFC:** the runtime sends the module table it read
  at start-up in the status (`Snapshot.io`). "Read from the device" on the PLC
  station asks for the status and builds the module list with the same rules as
  for the coupler (project modules that fit are kept; digital modules get a code
  from their bits). Modules Studio has no size for (a 750-650 with 4 or 6 bytes)
  get the size the runtime reports. "Use the device's module list" puts the list
  in the project.
- **Address check:** Studio compares the start address and size of each module
  with the offsets in the runtime's table and shows differences per slot. Tested
  with the lab node's 29 modules: all match, both in the unit test and against
  the real 750-8212 through the adapter.

## Step 2c – Studio 0.995.0, runtime v0.6.0, adapter v0.4.3 (done)

- **An address area per coupler** (project schema 16): new couplers of
  Procerion devices get their own area, from byte 1000, 2000 and so on. The
  addresses in the overview move there (`%IX32.0` becomes `%IX1032.0`, `%IW3`
  becomes `%IW503`). Area 0 means that the coupler is the runtime's own I/O
  source (`"io": {"kind": "modbus"}` in runtime.json) and shares addresses with
  the PLC's own modules; the button "Give own area" moves it. This was why
  750-8212 → 750-362 did not work: the runtime had one I/O source, and both
  stations used addresses from byte 0.
- **At deploy** Studio puts `io.json` in the program package with the couplers
  that have their own area, and stops the build with an explanation when one
  lacks an IP address or the areas overlap (the PLC's own modules must fit
  before the first coupler).
- **"Insert into"**: Main, one of the device's GVLs or a new GVL (default
  `IO_PLS`, `IO_R1`). The declarations go there; scaling, block calls and
  structure copying are code and go in Main. The table reads back from Main and
  all the device's GVLs and shows where the variable lives. STruC++ includes
  located `VAR_GLOBAL` in the variable table, so they show in Watch.
- **Default names** have a prefix per coupler (`R1_S1_DI1`), so the names do
  not collide with the PLC's own (`S1_DI1`).
- **Watch** holds as many variables as the runtime reads at a time
  (`max_symbols`, 512 for the Procerion Runtime, 64 for OpenPLC).
- **Confirmed in Studio** (Blink): the coupler got area 1000, the variables were
  inserted in the GVL `IO_R1`, and after build and deploy to a 750-8212, DO1 in
  slot 3 of the 750-362 followed DI1 in slot 1, with the K-bus in use at the same
  time.

## Step 2d – Studio 0.996.0 (done)

- **Moving declarations:** when a coupler's address area changes (the number
  fields or "Give own area"), Studio remembers the old area and shows "The area
  has changed from %IB0/%QB0: N declarations use the old addresses" with "Move
  the declarations" and "Keep". The move covers Main and all the device's GVLs
  and keeps the names. From an area above 0, everything within the coupler's old
  bytes is moved. From area 0 (shared with the PLC's own modules), only
  declarations with Studio's comment for the coupler (`(* slot 1 750-400 DI1
  *)`) are moved; others at the coupler's addresses without such a comment are
  listed as not moved. When a new address is taken, nothing is moved and the
  collisions are shown. The block's `_Out` line now has a comment too.
- **The trend view** in Watch (Studio 0.997.0) has the same limit as Watch: 512
  variables for the Procerion Runtime, 64 for OpenPLC. Variables from a coupler
  after the first 64 can be plotted.

## Step 2e – Studio 0.998.0, runtime v0.7.0, adapter v0.4.4, plugin API v1.11 (done)

- **The coupler's module list through the runtime:** the runtime reads the
  module list (0x2030–0x2033) and the sizes (0x1022–0x1025) each time it
  connects to a 750-362, and the status reports it: as `io` when the coupler is
  the runtime's own I/O (area 0), otherwise in `remote_io` next to the K-bus.
- **"Read through the runtime"** on the coupler station (Procerion devices)
  fetches it and shows it like "Read from the coupler": the same comparison with
  the project and "Use the coupler's module list". This also works when the PC
  cannot reach the coupler (a coupler on the PLC's own network). Studio finds
  the coupler by its IP address.
- **Lab test:** a 750-8212 with K-bus and a 750-362 in its own area. The status
  reported the coupler's ten modules (2DI, 2DI, 4 × 2DI/2DO, 4DO, 750-466,
  750-466, 753-1646) and 256/192 word bits and 12/12 digital bits, the same as
  Studio's table gives.

## Step 3 – own device catalog, Studio 0.999.2, catalog v1.0.0 (done)

- **The repository `procerion-devices`** (a separate repository): module files
  with name, kind, process image (channels or bytes in/out, diagnosis), note,
  source, Procerion block and a description in nb/en/de/fr; own drawings as SVG;
  `catalog.toml` with format, version and the SHA-256 of each file;
  `tools/build.mjs` draws missing drawings and writes the manifest. The format
  is in `FORMAT.md` there. MIT for data and tools, CC BY 4.0 for the drawings. No
  WAGO pictures, logos, description files or library code.
- **Content v1.0.0:** the 107 articles of the built-in table, with the same
  process images and blocks (the test `the_catalog_matches_the_built_in_table`
  checks this against a checked-out catalog in `PROCERION_DEVICE_CATALOG`). The
  complex modules have names and sources from the public manuals; the simple ones
  have neutral names from the process image ("2 DI", "4 DO, diagnosis"), without
  voltages or ranges that have not been checked.
- **Studio** (`device_catalog.rs`), "Module catalog" in the device view
  (imported vendor files are called "Device descriptions"): address and version,
  "Fetch catalog" clones the tag with git (`--depth 1`, `core.autocrlf=false`, no
  terminal prompts), checks all the files and moves the catalog to
  `.studio/device-catalog/<version>` only when it is valid. At start-up the
  fetched version is used without the network, and it is checked again.
- **Use:** `io_addresses::module_kind` and `device_view::block` ask the catalog
  first; modules that are not in it use the built-in table. The rack draws the
  catalog's drawing before the I/O-Check picture. The selected module shows its
  name, description and source. "Add module" also lists the catalog's articles
  with names.
- **Safety:** only known file paths, a limited number of files and a size limit
  per file; module files refuse unknown fields; block names and libraries are
  checked, and extra inputs in the block call must be `, Name :=
  TRUE/FALSE/number`; the drawings are a limited SVG subset with numbers and
  `#rrggbb`, anything else gives Studio's own drawing.

## Step 3b – catalog format 2: vendors, buses and ports, Studio 0.999.3, catalog v2.0.0 (done)

- **Structure:** `vendors/<vendor>/vendor.toml`,
  `vendors/<vendor>/devices/<article>.toml`,
  `vendors/<vendor>/drawings/<article>.svg` and `buses/<bus>.toml`. Vendors:
  WAGO, Phoenix Contact and Weidmüller (the last two first with the backplanes
  Axioline F, Inline and u-remote, devices added from the vendors' public
  documents). Buses: `wago-kbus` (backplane, `layout = "wago-750"`),
  `modbus-tcp`, `ethercat` and `ethernet`.
- **Connection rule:** each device has ports (`[[port]] bus, role`), and the bus
  says which roles connect (`[[link]] upstream, downstream`: head → module,
  client → server, master → slave). A device can hang under another when they
  have a port on the same bus with roles the bus connects. A 750-400
  (`wago-kbus`/`module`) fits all WAGO heads with K-bus; a 750-362
  (`modbus-tcp`/`server`) hangs under a 750-8212 (`modbus-tcp`/`client`); an
  EtherCAT coupler (`ethercat`/`slave`) only under an EtherCAT master.
  `Catalog::link`, `modules_for`.
- **Categories:** `controller`, `coupler`, `io-module`, `gateway`, `device`.
  Only I/O modules have `[process]`; controllers and couplers can have
  `max_modules` (750-362: 64, from the manual). The bus's `layout` says how the
  process image is built; Studio knows `wago-750` (later also line order and slot
  order). For other backplanes Studio lists and connects the devices, but does
  not compute addresses until the layout is added.
- **Studio:** "Add module" shows the modules that fit the station head's
  backplane (with names); the selected module or head shows its description,
  source and buses, and a module that does not fit the head's bus gets a
  warning. The heads get the catalog's drawing.

## Step 3c – drawings in real size, Studio 0.999.4, catalog v2.1.0 (done)

- **SVG reader** (`device_drawing.rs`): `g`, `defs`, `use`, `path` (M L H V C S
  Q T Z, no arcs), `polygon`, `polyline`, `ellipse`, `text`, `linearGradient`,
  `transform` and `style`, in addition to `rect`, `circle` and `line`.
  Everything is flattened to triangles (ear clipping, so concave outlines fill
  right), lines and text; gradients are split along their stops, so the colours
  are exact. Unknown elements (`script`, `image`, `foreignObject`) and `DOCTYPE`
  are refused; nothing is fetched.
- **Real size:** a root `width` in mm makes the drawing true to scale. The
  module gets its housing's width in the rack and stands against its neighbour;
  a viewBox that starts left of 0 (the hooks) is drawn over the module before.
  The cards are 200 points high; the frame shows only on hover or selection.
- **Catalog v2.1.0:** the default drawings for I/O modules are 12 × 100 mm; the
  750-652 has a hand-made drawing (housing 12 mm, hooks 2.8 mm, gradients).
- **Remaining:** heads in real size (widths from the manuals); couplers in the
  network view checked with `link`; the 750-650 with a configurable size;
  default ranges for scaling.
