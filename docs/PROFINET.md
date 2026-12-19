# PROFINET in Procerion (roadmap F5)

Norsk: [PROFINET.nb.md](PROFINET.nb.md).

The Procerion Runtime is a **PROFINET IO controller** that reads and writes I/O on
PROFINET IO devices (remote I/O couplers, frequency converters, meters), the same
way it uses Modbus couplers and EtherCAT. The first lab device is a **WAGO
750-375** (PROFINET IO coupler) with a **750-495** (3-phase power measurement).

The architecture follows [FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md):
PROFINET is a **bus driver** (`procerion-profinet`, its own process,
`drivers/profinet/`), the devices are described in catalog format 3
(`[identity.profinet]`, `[communication.profinet]`), and the process data goes in
the shared process image (`procerion-driver::image`) the runtime reads each scan.

## Licence and sources

Everything is our own code. We write the protocol ourselves from public
descriptions (DCP, DCE/RPC, the RT frame format) and observations with Wireshark
in the lab. No code is copied from other stacks: p-net (GPL/commercial),
Wireshark's dissector (GPL) and CODESYS are only used as sources of knowledge, in
the same way as wago-kbus-daemon. IEC 61158-6-10 / 61784-2 are not freely
available; where we lack details, it is marked in the code and verified against
the device.

## Steps

| Step | Content | Status |
| --- | --- | --- |
| P1 | **DCP**: Identify (find devices), Get, Set name and IP, Signal (blink). The driver answers `bus.scan`; a command-line tool for commissioning | Done (driver 0.1.0) |
| P2 | **DCP from Studio**: a new request in the driver contract and the plugin API (`bus.configure`), "Set name"/"Set IP"/"Blink" in the device view, a PROFINET line in the network view with scanning through the runtime | Done (Studio 0.999.219, runtime v0.46.0, adapter 0.9.33, driver 0.2.0, API v1.28) |
| P3 | **GSDML import** to catalog format 3: DAP (`vendor_id`, `device_id`), modules and submodules with ident numbers, I/O lengths, parameters (`RecordDataList`) | Done (driver 0.3.0, Studio 0.999.220, catalog v3.3.0 with the 750-375) |
| P4 | **Start-up (CM over DCE/RPC/UDP 34964)**: Connect (AR, IOCRs, Expected Submodules), Write Record (parameters), PrmEnd, ApplicationReady from the device, Release | Done against a simulated device (driver 0.4.0, catalog v3.3.1, Studio 0.999.221); lab test remains |
| P5 | **Cyclic RT data (class 1)**: frames with a FrameID per IOCR, send cycle (1–512 ms, start 4–32 ms), IOPS/IOCS per submodule, DataStatus, watchdog (the device does not answer within n cycles → `lost`) | Done against simulated devices (driver 0.5.0, runtime v0.47.0); lab test remains |
| P6 | **Alarms and diagnosis**: Alarm CR (RTA), process and diagnosis alarms in the status and as scope marks, Read Record for diagnosis, module differences (Expected vs. Real) | Done against a simulated device (driver 0.6.0, runtime v0.48.0); lab test remains |
| P7 | **Studio**: addresses in the device view after the driver's image, PROFINET buses in `fieldbus.json`, station names from the project, "Read through the runtime" (Real Identification), choice of submodule and parameters per module | Done (Studio 0.999.222–0.999.226, driver 0.7.0–0.9.0, catalog v3.3.2–v3.4.0); lab test remains |

Not planned now: IRT (needs hardware), MRP/redundancy, Shared Device, the PROFINET
IO device role (Procerion as a device under another controller) and PROFIsafe.

## P1: DCP

DCP runs straight on Ethernet (EtherType 0x8892), without IP, and is how a new
device without a name and address is found and named.

- `drivers/profinet/src/dcp.rs`: frames and blocks (Identify to the multicast
  `01:0e:cf:00:00:00` with FrameID 0xFEFE/0xFEFF, Get/Set unicast with 0xFEFD),
  parsing of answers into `Identity` (name, vendor text, VendorID/DeviceID, role,
  IP/mask/gateway with BlockInfo), checking of station names (1–240 characters,
  labels of 1–63 of a–z, 0–9 and `-`, not `port-nnn`, not like an IP address) and
  IP settings, answer codes from Control/Response.
- `controller.rs`: `identify` (all or by name; the answers are sorted with named
  ones first), `find` (MAC address or current name), `read`, `set_name`,
  `set_ip`, `signal`; Get/Set are tried three times with 1 s waits and a new Xid.
- `link.rs`: a raw socket (`AF_PACKET`, EtherType 0x8892, multicast membership)
  on Linux, needs CAP_NET_RAW (root). On other systems, and in tests, the network
  `simulated` (`sim.rs`) is used, with a factory-new 750-375 and a named device.
  The device ids in the simulation are made up; the real ones come from the GSDML
  files.
- The driver contract: `scan` gives a `ScanResult` with the identity keys
  `vendor_id`, `device_id`, `name_of_station`, `mac`, `role`, `ip`, `mask`,
  `gateway` (these become `[identity.profinet]` in the catalog) and `label` = the
  vendor text.

The command line (as root on the PLC; `--temporary` gives a name/address that
lasts until the power goes):

```text
procerion-profinet identify --interface br0
procerion-profinet set-name 00:30:de:xx:xx:xx ahu-1 --interface br0
procerion-profinet set-ip ahu-1 192.168.10.60 255.255.255.0 --interface br0
procerion-profinet signal ahu-1 --interface br0
procerion-profinet read ahu-1 --interface br0
```

On the PFC200, X1 and X2 are in the bridge `br0` by default; DCP on `br0` goes
out on both ports. The lab script installs the driver in `drivers/profinet/` next
to the EtherCAT driver.

## P2: DCP from Studio

- Plugin API v1.28: `bus.configure` (`ConfigureRequest {protocol, interface,
  device, action}`, `action` = `name {name, permanent}`, `ip {ip, mask, gateway,
  permanent}` or `signal`; answer `{protocol, message, device}` where `device` is
  the device read again), the capability `capabilities.configure` (the
  protocols). Only a user's login, not the HMI gateway's.
- The driver contract: the request `configure` → the event `configured`; the
  manifest says so with `actions = ["configure"]`. The runtime refuses, as for
  scanning, while the bus runs with the program, and logs who changed what.
- Studio: the network view gets the PROFINET line when the runtime has the
  driver, and the button "PROFINET: find and name devices …" opens the window
  `bus_devices.rs`: network interface (default `br0`), scanning, a table (name,
  IP, device, vendor/device id, MAC), and for the selected device "Set name",
  "Set IP" (with mask and gateway), "Keep after a power failure" and "Blink". A
  name or address another device on the network already has is blocked.

## P3: GSDML import

- `drivers/profinet/src/gsdml.rs` reads GSDML V2.x (quick-xml, own code after the
  schema's element names): `DeviceIdentity` (VendorID, DeviceID),
  `DeviceAccessPointItem` (ident, `PhysicalSlots`, `MinDeviceInterval`,
  `IOConfigData`, `SendClock`/`ReductionRatio` from the interface, its own
  submodules including the interface 0x8000 and the ports, `UseableModules`),
  `ModuleItem` with `VirtualSubmoduleList` or `UseableSubmodules` →
  `SubmoduleList` (GSDML 2.3+), `IOData` (bytes per data type; an unknown type
  gives an error with its name), and `ParameterRecordDataItem` with the default
  bytes computed from `Const` and `Ref` (`DefaultValue`, big-endian,
  `Bit`/`BitArea`). Texts from `PrimaryLanguage` (English `Language` below). The
  files can be ISO-8859-1 (WAGO's are) or UTF-8.
- `UseableSubmodules`: `FixedInSubslots` = always included, `UsedInSubslots` =
  the default (`use = "default"`), the rest are alternatives for the same subslot
  (`use = "alternative"`), for example a 750-430 as 1, 2 or 4 bytes or without
  data.
- `procerion-profinet gsdml FILE` gives a summary; `--dap ID|order number
  --catalog` writes `[identity.profinet]` and `[communication.profinet]` for
  catalog format 3 (described in procerion-devices/FORMAT.md). This is what P4
  uses for Expected Submodules and Write Record.
- Studio: `Catalog::by_identity` accepts `device_id` (like EtherCAT's
  `product_code`), so a PROFINET scan finds the catalog entry; the "find and name
  devices" window shows it.
- The tests use a synthetic GSDML (`drivers/profinet/tests/synthetic-gsdml.xml`)
  with made-up numbers. The vendor's files are not in git; all seven WAGO files
  (750/753, 765, the switches) were read whole locally, with a catalog for each
  access point (`a_makers_file_is_read_whole`, ignored, `PROCERION_GSDML`=the
  file).
- Catalog v3.3.0 (procerion-devices): `buses/profinet.toml` (controller →
  device), the 750-8212 has the port `profinet`/`controller`, and `750-375.toml`
  has the tables from GSDML V2.43 (VendorID 0x011D, DeviceID 0x02EE, access point
  DIM 41 = firmware 11, ident 0x0B000177, 369 modules). The whole 750/753 family
  has the same DeviceID; the firmware distinguishes the access points (DIM 1–48).
  The order numbers in the file are `75x-NNN` (for both 750 and 753 modules).
- From catalog v3.7.0 (Studio 0.999.258) the catalog publishes only its own data:
  `750-375.toml` keeps the ports and `[identity.profinet]`, so a scan recognises the
  coupler, and the tables above come from the user's own GSDML file: Module catalog →
  "Import GSDML file …", choose the access point, "Add to own devices". Studio writes the
  catalog's entry with the file's tables as an own device (see
  [ENHETSKATALOG.md](ENHETSKATALOG.md)). Without it, planning the coupler stops with a
  message that says where to import the file.

## P4: starting the AR

- `rpc.rs`: connectionless DCE/RPC over UDP 34964 (80-byte header, `drep` read
  both ways, sent little-endian), the PNIO interfaces (device DEA00001-…,
  controller DEA00002-…), the object UUID
  DEA00000-6C97-11D1-8271-<instance><DeviceID><VendorID>, the NDR arguments
  around the blocks, the PNIO status in plain text (`status_text`). Fragments are
  sent without FACK and reassembled on receipt.
- `cm.rs`: `Plan` (identity, instance, station name, the controller's name/MAC,
  send clock × reduction ratio, watchdog, modules with submodules and
  parameters), `layout` (the input frame: data + IOPS for submodules with input
  data or without data, then IOCS for output data; the output frame the other way
  round; at least 40 bytes), the Connect blocks (ARBlockReq, two IOCRBlockReq,
  AlarmCRBlockReq, one ExpectedSubmoduleBlockReq per module), the answer
  (`Connected`: AR, frame ids, `ModuleDiff` in plain text), the Write header (64
  bytes), PrmEnd/ApplicationReady/Release, I&M0 and RealIdentificationData.
- `ar.rs`: `Rpc` (one UDP socket for our own calls and the device's call-backs,
  port 34964 on the PLC; retried every second, four attempts), `Ar::establish`
  (Connect → parameters by TransferSequence → PrmEnd → waits up to 20 s for
  ApplicationReady and answers Done), `release`, `read_implicit`.
- `plan.rs`: `plan(identity, communication, placements, settings)` from the
  catalog's tables (the same JSON as fieldbus.json): module by GSDML id, order
  number or article (`750-430` finds `75x-430`), submodule by name or ident where
  the module has alternatives, otherwise the default; the slot is checked against
  `slots`; cycle = the smallest send clock × reduction ratio ≥ the wanted one.
- `sim_device.rs`: a simulated device on UDP (Connect with module differences,
  Write, PrmEnd and then ApplicationReady to the controller, Release, I&M0,
  RealIdentificationData).
- The command line: `modules <name|mac> [--gsdml FILE]` reads I&M0 (firmware) and
  the actual modules without an AR and names the access point (DIM) and modules
  from the GSDML; `connect <name|mac> --gsdml FILE [--dap DIM] --module 1=750-430
  … [--cycle-ms 4] [--hold s]` runs a whole start-up and Release (without `--dap`
  the access point is read from the device first). `--interface simulated` runs
  both against the simulated device.

Chosen without the standard, to be checked in the lab: `AR_PROPERTIES`
0x00000011 (active, parameter server = CM initiator, legacy start-up),
`RT_CLASS_1` (IOCRProperties 1, frame ids in the 0xC000 range), the alarm CR with
an RTA timeout of 100 ms and 3 attempts, the controller's object UUID (instance
1, device 1, vendor 0; Procerion has no PROFINET vendor id), the device's instance
from `ObjectUUID_LocalIndex` (WAGO: 0).

## P5: cyclic RT data

- `rt.rs`: the RT frame (class 1): VLAN tag priority 6 (as `IOCR_TAG` in
  Connect), EtherType 0x8892, FrameID, data padded to at least 40 bytes, cycle
  counter (step = send clock × reduction ratio, in 31.25 µs), DataStatus
  (primary, valid, RUN, no station problem = 0x35) and TransferStatus. Receiving
  takes frames with and without a VLAN tag. `status_text` explains a DataStatus.
- `cyclic.rs`: one thread sends each AR's output frame every cycle and takes the
  device's input frame (by FrameID and the sender's MAC). The frames run from
  Connect (otherwise the device drops the AR during parameterisation); IOPS/IOCS
  are "bad" until ApplicationReady and "good" after. `Peer::inputs`/`set_outputs`:
  all submodules' data one after another in slot order (from P7 at their width,
  numbers turned), without status bytes. Watchdog: no input frame within the
  watchdog time (at least 100 ms; 3 s for the first frame after
  ApplicationReady) gives `lost`. Submodules with IOPS "bad" and a DataStatus with
  problems are in the status text.
- `bus.rs`: the driver contract's `start`. Each device in the `fieldbus.json` bus
  has `address` (the station name; otherwise the device's name), `identity` and
  `communication` (the catalog's `[identity.profinet]`/`[communication.profinet]`)
  and `modules` (`[{"slot": 1, "module": "75x-430", "submodule": …}]`). The
  inputs lie from `input_offset` and the outputs from `output_offset` in the
  process image (without an offset: after the previous device); an overlap, two
  equal station names or too small an image stop the bus with an explanation. DCP
  finds the device by name (checks vendor and device id, requires an IP), then
  start-up as in P4. A device that is lost or does not come up is tried again (5
  s; 1 s after a loss), one per bus cycle, while the others continue. The status
  is `online` when all are in data exchange without problems, `lost` when some
  are, otherwise `error`; the message is "N of M devices in data exchange: …". At
  stop Release is sent to each device.
- Linux: the raw socket for 0x8892 gets a sibling for 0x8100, because a VLAN tag
  the kernel does not strip keeps the frame from reaching a socket bound to
  0x8892.
- The watchdog in Connect is 10 cycles (40 ms at 4 ms): the frames come from an
  ordinary thread.
- The command line: `connect … [--outputs HEX] [--hold s]` holds the AR with
  cyclic data (at least 1 s); the outputs are all submodules' bytes in slot order;
  it shows frames out/in and the inputs at the end.
- The simulated device (`--interface simulated`, and `interface: "simulated"` on
  the bus) sends input frames from Connect, mirrors the outputs to the inputs and
  drops the AR when the output frames stop.

## P6: alarms and diagnosis

- `alarm.rs`: RTA over layer 2 (FrameID 0xFC01 high priority / 0xFE01 low, VLAN
  tag 0xC000/0xA000 as in AlarmCRBlockReq): DATA/ACK/NACK/ERR with alarm
  endpoints and sequence numbers (15 bits, the first sent 0, "none sent" 0xFFFF,
  "none received" 0xFFFE; a counter per priority, `Transport`).
  AlarmNotification (type, API, slot, subslot, idents, AlarmSpecifier, channel
  diagnosis 0x8000/0x8002/0x8003 or vendor data) and AlarmAck (0x8001/0x8002, the
  same fields + PNIO status). DiagnosisData (0x0010, version 1.0 and 1.1) from
  Read Record. Texts for alarm types and channel errors (short circuit, line
  break, over/undervoltage …), direction, maintenance and appears/disappears.
- `cyclic.rs`: alarm frames are handled in the cyclic thread: a transport ACK at
  once, the alarm added to `Peer::alarms`, AlarmAck sent as DATA and repeated
  every 100 ms (RTA timeout, 3 attempts) until the device acknowledges. An ERR PDU
  (the device aborts the AR) gives `lost` with the PNIO status in the text.
- `Ar::read` (Read, opnum 2, within the AR) and `Ar::diagnosis` (index 0xE00A,
  the whole AR, channel coding).
- `bus.rs`: each alarm goes to the runtime as the driver event `alarm`; after
  diagnosis, pull, plug and "diagnosis gone" alarms the diagnosis is read again.
  The status text shows module differences from Connect and the current
  diagnosis; the bus is `online` as long as all devices are in data exchange.
- The runtime (v0.48.0): `IoAdapter::take_events`, `DriverIo` gathers the alarm
  events (at most 64), and the scan loop puts them as alarm marks (A) in the scope
  and the black box.
- `connect` shows alarms that come while the AR is held, and the diagnosis at the
  end.

Chosen without the standard, to be checked in the lab: the sequence number rules
above, that process alarms come at high priority (AlarmCRProperties 0), and that
0xE00A is accepted with slot 0/subslot 1 in the read header.

## P7: Studio

- **Byte order and place in the image** (driver 0.7.0): PROFINET sends numbers
  with the high byte first (WAGO's DIM 41 is fixed "Big Endian (MOTOROLA)"). The
  catalog (v3.3.2) has `input_types`/`output_types` per submodule where a data
  item is a number of more than one byte (the GSDML type per item, `OctetString[n]`
  with length). The driver turns such numbers to the runtime's order
  (little-endian) in the process image and places the submodule's data at a
  multiple of the widest number (at most 4), so `%IW`/`%ID` hit. Without types
  the bytes stand as they are. A device without an offset in `fieldbus.json`
  starts at the multiple it needs; an offset that does not fit stops the bus with
  an explanation.
- **Addresses in the device view**: `io_addresses::profinet_layout` computes as
  the driver does: the submodules in slot order (the head's own first), per
  subslot the fixed one, otherwise the default, otherwise the first. Digital
  modules give their channels as bits from the module's first byte (a 750-430: one
  byte, not packed together with its neighbours as on the Modbus coupler),
  analogue modules with only 16-bit numbers one INT per channel on `%IW`, other
  modules their bytes (`In`/`Out`). A module the catalog does not have makes the
  addresses after it unknown.
- **`fieldbus.json`**: a PROFINET coupler with its own address area goes to the
  driver with `address` = the station name, `identity`/`communication` from the
  catalog, `modules` = `[{slot, module}]` with the catalog's module id (Studio
  finds the module by id, the whole model or the article number; `75x-NNN`
  applies to 750/753, and variants in parentheses such as `75x-455(/0..-000)` are
  ignored, also in the driver) and `interface` from the coupler's network
  interface. The build stops when the catalog lacks the PROFINET tables, a module
  is not in them, two couplers get the same station name or the area does not
  start at a multiple of 4.
- **The station name** is the coupler's name in the project in lower case
  (`io_topology::station_name`: "Tilluft Øst" → `tilluft-ost`, æøå transliterated,
  other characters to hyphens, "port-xxx" and IP-like names get `io-` in front, at
  most 63 characters). It shows in the device view. The find-and-name window shows
  which coupler a device belongs to, offers the project's names under "From the
  project", and says which couplers were not found on the network.
- **"Read through the runtime"** (driver 0.8.0): `bus.scan` with the station
  name in `address` finds the device with DCP and reads I&M0 and
  RealIdentificationData (0xF000) without an AR (`identify.rs`). The modules are
  named from `communication`: by the module's ident, the data size by the
  submodules' idents. The answer is one device with `name_of_station`, `order`,
  `serial`, `hardware`, `firmware`, `access_point` and `access_point_matches` in
  the identity, and the modules with `position` = slot and `label` = the catalog's
  module id. Studio shows a line about the device, differences per slot, and "Use
  the coupler's module list" (a project module that is the same catalog module is
  kept, so a 753 stays a 753). Like other scans it is refused while the program's
  PROFINET bus runs.
- **Choice of submodule** (Studio 0.999.224): where a module has several
  submodules for the same subslot (for example a 750-430 as "8DI", "8DI (+ 8 BIT
  I)" or "8DI (+24 BIT I)"), the device view shows "Submodule" by the module
  buttons. The choice is stored on the module in the project (`submodule` = the
  ident from the catalog, empty = the default), follows the module when it is
  moved, can be undone, and goes to the driver as `submodule` in `fieldbus.json`.
  The addresses are computed with the chosen one: a digital module with more data
  than channels gets the bytes after the channels as the row `In`/`Out`, and the
  modules after it move. A submodule the module does not have stops the build.
  Checked with WAGO's GSDML: `connect … --module 1=750-430:0x45000003 --module
  2=750-455` gives 12 input bytes, as in Studio.
- **Parameters per module** (Studio 0.999.226, driver 0.9.0, catalog v3.4.0):
  the GSDML reader includes the settings in each parameter record (`Ref` that are
  visible and changeable, of the types Bit, BitArea, Unsigned8/16/32 and
  Integer8/16/32): name, the menu they stand in (`MenuList`, for example a
  channel), byte, bit, bit width, default value, `AllowedValues` and the value
  names (`ValueList`). The catalog has them in `[communication.profinet.fields]`,
  each list once, and the value names in `[communication.profinet.values]`.
- The device view: "Parameters …" for the selected module and "Coupler parameters
  …" for the coupler itself (for example "Response to PROFINET IO failure", web
  server on/off). The window shows the settings per record and menu, drop-downs
  where the GSDML names the values, check boxes for bits, number fields with the
  allowed range otherwise; changed ones stand in bold with ↺ back to the default.
  Only changes from the default are stored in the project (`parameters` on the
  module and on the coupler: subslot, record, byte, bit, value). Module changes
  can be undone. Changing the submodule keeps the settings the new one has.
- The build fills the changes into the default bytes and sends the records in
  `fieldbus.json` as `records` (`[{"subslot", "index", "data"}]`) on the module,
  the coupler as slot 0 (`{"slot": 0, "records": […]}`). A setting the catalog
  does not have, or a value it does not allow, stops the build with its name. The
  driver (`plan.rs`, `RecordData`) writes those bytes instead of the catalog's and
  checks the record and its length. The communication tables in `fieldbus.json`
  hold only the modules the coupler uses and not the texts.
- New driver versions come with the runtime package; a PFC with an older driver is
  offered "New bus drivers available".

## The 750-495 values in the program (Studio 0.999.227)

The library `libraries/wago-power/0.1.0` (MIT, in Studio's library catalog) has
`FB_POWER_495`, written from the process image in the public module manual: the
module sends four 32-bit values at a time (least significant byte first), chosen
with collection 10 and four measurement value ids in output bytes 3–7. The block
asks for six groups in turn and takes a group when the module mirrors the
collection and ids (input bytes 3–7). It gives voltage L-N and L-L, current (also
N), active/reactive/apparent power per phase and in total, frequency and cos φ in
SI units (`Variant` 0 = 1 A, 1 = 5 A), the status bits for phases and module, and
per step the status of L1, L2, L3 and the module (under/overvoltage, overcurrent,
rotation). `FB_POWER_495_VALUES` gives four optional ids as raw 32-bit words
(energy, max/min, phase angle, harmonics). Behind a 750-375 the module's 24 bytes
are a port: choose the module under "Module" on the block in FBD, or "Block" in
the device overview. Studio knows the 750-495 also without a catalog (K-bus), and
catalog v3.4.1 has it with the block. Tested against a simulated module in
`crates/procerion-runtime/tests/wago_power.rs`; not against a real module yet.
Register communication (COM = 1) and the Rogowski variant are not included.

Lab test: Main with `FB_POWER_495` at the module's address (the device view shows
it), build and upload. `Power.Valid` becomes TRUE within a second; `Voltage[1..3]`
≈ the mains voltage, and a known load (for example a 1 kW heater on L1 with a
current transformer) gives `ActivePower[1]` ≈ 1000 and `CosPhi[1]` ≈ 1. Turn the
current transformer round: the power becomes negative. Pull L2: `ErrorL2` and
`Undervoltage[2]`.

## Lab tests (when the 750-375 is mounted)

### P1–P2

1. Connect the 750-375 to the same network as the PFC (X1 or X2), with the
   750-495 and an end module.
2. `su -c "cd ~/procerion && drivers/profinet/procerion-profinet identify
   --interface br0"`: the coupler should stand with its MAC address, vendor text
   and WAGO's VendorID (0x011D expected), without a name (or with the name from
   the DIP switch, see the manual) and without an IP.
3. `signal <mac>`: the coupler's LEDs blink.
4. `set-name <mac> lab-375` and `set-ip lab-375 192.168.10.61 255.255.255.0`, then
   `identify` again: the name and address stand; after a power failure they are
   still there (permanent).
5. Capture the traffic with Wireshark (filter `pn_dcp`) and keep the capture
   outside the repository, so P2–P5 can be checked against real answers.
6. From Studio (runtime v0.46.0 or newer on the PFC): Device view → network view
   → "PROFINET: find and name devices …" → Scan, choose the coupler, Blink, Set
   name, Set IP.
7. Note the DeviceID and the vendor text: they are needed in the catalog
   description together with the GSDML file from WAGO (downloaded from wago.com,
   not committed).

### P4

1. Copy the GSDML file to the PFC and install the runtime package with the lab
   script (the driver in `drivers/profinet/`).
2. `procerion-profinet modules lab-375 --gsdml GSDML-….xml --interface br0` (as
   root): I&M0 shows the firmware, slot 0 which DIM the device is, and each slot
   its module (`75x-430` and so on).
3. `procerion-profinet connect lab-375 --gsdml GSDML-….xml --interface br0
   --module 1=… --module 2=750-495` with the modules in the rack's order.
   Expected: "Connected", "… parameter records written", "PrmEnd done",
   "ApplicationReady", then Release.
4. Capture with Wireshark (filter `pn_io || pn_dcp || dcerpc`) on errors; the
   PNIO status in the message (for example "Connect error DB 81 …") says which
   field the device did not like.
5. With one module in the wrong place, the message should say "Not as expected:
   slot N: wrong module …".

### P5

1. Install the runtime package (v0.47.0 or newer) with the lab script.
2. `procerion-profinet connect lab-375 --gsdml GSDML-….xml --interface br0
   --module 1=… --module 2=750-495 --hold 30` (as root): expected "Cyclic data
   every 4 ms …", the coupler's LEDs go to data exchange (BF goes out), and at the
   end "N frames out, N in; inputs …" without "lost".
3. With a digital output module in the rack: `--outputs 01` (or the byte in the
   right place) lights the first output while the AR is held.
4. Pull the network cable during `--hold`: the driver should report
   watchdog/lost, and the coupler switches the outputs off (substitute values).
5. Check in Wireshark (filter `pn_rt || pn_io`) that the frames have a VLAN tag
   with priority 6 and that the cycle counter runs evenly; note the jitter at 4 ms
   and 1 ms.
6. With a `fieldbus.json` in the program package: the status in Studio should show
   "1 of 1 devices in data exchange", and the 750-495 values lie from
   `input_offset`.

### P6

1. `procerion-profinet connect lab-375 … --hold 60` with an analogue input module
   that reports a line break (for example 4–20 mA without a signal) or a module
   with diagnosis switched on in its parameters: expected "Alarm: slot N …:
   diagnosis: channel M: line break — appears" and "Diagnosis: …" at the end.
2. Connect the signal during `--hold`: the alarm with "— gone".
3. Pull a module from the 750-375's K-bus during `--hold` (if the coupler allows
   it): "submodule pulled" (or "module pulled") and then "submodule plugged" when
   it is put back.
4. With the bus from `fieldbus.json`: the alarm stands as an A mark in the scope,
   and the status in Studio shows the diagnosis.
5. Wireshark (`pn_rt || pn_io`): check that the device does not repeat the alarm
   (our ACK and AlarmAck are accepted).

### P7

1. Install the runtime package with the lab script, or update from Studio.
2. Fetch catalog v3.7.0 or newer in the device view (Module catalog), and import
   WAGO's GSDML file there ("Import GSDML file …", the access point of the coupler's
   firmware, "Add to own devices").
3. Add the 750-375 in the network view ("+ Device …" on the PROFINET line), name
   it "Lab 375" with its own address area, and add the modules as they stand in
   the rack.
4. Check that the station name is `lab-375`. Open "PROFINET: find and name devices
   …", choose the coupler, choose `lab-375` under "From the project", Set name, and
   give it an IP address.
5. "Insert into Main" for the channels, build and upload. The status should show
   "1 of 1 devices in data exchange". Digital inputs and outputs at the addresses
   in the device view.
6. An analogue input (for example a 750-455 4–20 mA): the value in Watch should be
   right (not byte-swapped, 12 mA ≈ 16383 for WAGO) and lie on the `%IW` the
   device view shows.
7. Stop the program and press "Read through the runtime" on the coupler: the line
   shows the 750-375 with serial number and firmware, and the module list matches
   the rack (or shows the differences; try "Use the coupler's module list" with a
   module swapped).
8. Rename the coupler in Studio without naming the device again: the build passes,
   but the status says that the station name is not found; the find-and-name
   window reports the coupler as not found.
9. Choose the submodule "8DI (+ 8 BIT I)" on a 750-430, build and upload: the
   status should still show data exchange, the modules after the 750-430 move one
   byte, and the values in Watch match. Wireshark: the input frame is one byte
   longer.
10. Parameters: switch on "Channel diagnosis" for channel 1 on a 750-455 under
    "Parameters …", build and upload, and pull the 4–20 mA signal: a diagnosis
    alarm (A in the scope) and the diagnosis in the status. In "Coupler parameters
    …": set "Response to PROFINET IO failure" to another value and pull the network
    cable – the outputs should behave as chosen. Wireshark: the Write records
    (index 16384) have the changed bits.
