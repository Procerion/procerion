---
title: Device view and I/O mapping
category: studio
keys:
---
The device view shows the PLC and its couplers as they are connected, with the modules in a rack and an overview of every channel and address. That is where you map I/O, by typing a variable name and choosing a type.

## Opening it

- Under the device in the project tree, Device view opens the network: the PLC at the top and the couplers below. Click a box, or a station in the tree, to open it.
- The stations are the PLC with its own K-bus modules and each WAGO 750-362 coupler. + Coupler 750-362 adds a new one.

## Modules

- Add module, Remove module and the arrows build the module list in the same order as on the rail. Ctrl+Z undoes.
- Read from coupler reads the module list the coupler reports and shows differences per slot. Use the coupler's module list takes that list into the project.
- A Weidmüller UR20-FBC-MOD-TCP lays its modules out in slot order, byte by byte, a module of two bytes or more on a whole register. The coupler reports each module's ID and where its data lies, so Read from coupler also shows an address that differs from Studio's.
- On the PLC station, Read from device and Use the device's module list do the same with the K-bus table the runtime read. This needs a connection to the runtime.

## Mapping channels

- The device overview has one row per channel with a fixed address. Type a variable name and choose a type: BOOL for digital channels, INT, UINT, WORD or REAL (scaled) for analog ones, a byte area or Block for complex modules.
- Fill in default names gives empty rows names such as S1_DI1.
- Choose a target under Insert into (Main, a GVL or a new GVL) and press Insert. The declarations go there; scaling and block calls always go into Main.
- Insert as structure creates a data type with one member per channel for the selected module.
- Rows that already have a variable show its name and where it is declared.

## Field devices over Modbus

- A heat pump, an air handling unit or a meter is added as a field device: choose it from the device catalog under + Device …, or choose Generic → Modbus TCP device (own register list).
- A device on a serial line (RS-485) is added with Generic → Modbus RTU device. Choose the port on the PLC (/dev/ttyO0 on a PFC200, RS-485 is chosen in the WBM), unit, baud, parity and stop bits. The devices on one port share the line and need the same settings, but each its own unit.
- Import register list (CSV) … reads the maker's list. The first row names the columns; name and address are needed, and function (holding, input, coil, discrete), format (int16, uint16, int32, uint32, float32), scale, unit and direction (R, W, R/W) are read when present. Modicon addresses such as 40001 are understood, and Addresses start at 1 is for lists that count from 1.
- The points get fixed addresses in the device's area and appear as rows of the device overview. A point with R/W becomes both an input and an output.
- The runtime reads the inputs every cycle and writes an output only when its value changes. When the program stops, the device keeps the last value.
- Export CSV … and Export to the device catalog … write the list out again; the latter gives the tables a device in the catalog needs.

## BACnet/IP devices

- A room controller, an air handling unit or a meter with BACnet/IP is added with Generic → BACnet/IP device (own object list). Enter the IP address (with :port when the device does not use 47808).
- Import object list (EDE) … reads the EDE file from the maker or the integrator. When the file has several devices, enter the device's instance under BACnet device first. Inputs are read; outputs and settable values become both an input and an output. Schedules, calendars and trend logs are left out.
- Under BACnet device you choose the write priority (16 lowest, the default; 8 is manual operator), what happens when the program stops (hold the last value or relinquish the priority), and the network and MAC of a device behind a BACnet router.
- Values on change (COV) under BACnet device lets the device send the present value and status flags when they change instead of the runtime reading them every cycle (runtime v0.56.0). The subscription is renewed at half its lifetime, every object is still read every 10 seconds, and an object the device takes no subscription for is read as before (the status says so). Add status flags gives a BYTE point “…_Status” per object: in alarm %X0, fault %X1, overridden %X2, out of service %X3. An object in fault or out of service makes the device red in the status.
- Search the network (Who-Is) or Ask the device (Who-Is) lets the runtime find the devices from the PLC and show instance, name, maker and model; Apply takes the address and the instance. The Device catalog column shows which catalog device answered (vendor ID and model name); for a generic device Take the points takes the catalog's object list, and for a catalog device the column says so when the device that answered is not the one the project has.
- The runtime reads the values with ReadPropertyMultiple every cycle (1 s by default) and writes an output with WriteProperty when its value changes. Needs runtime v0.55.0 or newer.

## EtherNet/IP devices

- An adapter, a drive or a valve terminal with EtherNet/IP is added with Generic → EtherNet/IP device (own assemblies). Enter the IP address (with :port when the adapter does not use 44818).
- Enter the instance and size of the input, output and configuration assembly from the device's manual or EDS file. The input assembly becomes the row In (ARRAY OF BYTE from %IB in the address area), the output assembly the row Out (from %QB). An output size of 0 gives an input-only connection; the instance is then the adapter's heartbeat instance.
- The RPI is how often the data is sent both ways (10 ms by default). The connection counts as lost after RPI × (4 << multiplier) without data, and the runtime opens it again after a second. The run/idle header on the outputs says RUN while the program runs and IDLE otherwise.
- Import EDS file … reads the maker's EDS file and lists the I/O connections (Exclusive Owner, Input Only, Listen Only …) with assemblies, sizes, configuration and RPI. Apply fills in the settings, with the file's product as the electronic key (can be turned off). A connection the runtime cannot open (multicast only, for example) is marked. When the file does not give a size (modular devices), enter it afterwards. Export to the device catalog … writes the identity and the connection for procerion-devices.
- Electronic key lets the adapter refuse the connection when the vendor ID, device type, product code or revision does not match.
- Search the network (ListIdentity) or Ask the adapter (ListIdentity) lets the runtime find the adapters from the PLC; Apply takes the address, Key also takes the identity as the electronic key. The Device catalog column shows whether the adapter that answered is the project's catalog device, or which catalog device it is; Use the catalog device makes a generic device that one (connection and key from the catalog, can be undone). An adapter from the catalog under + Device … comes with the catalog's connection.
- The runtime opens one class 1 connection (Forward_Open) and exchanges the data over UDP 2222. An assembly can have at most 505 bytes. Needs runtime v0.57.0 or newer.

## EtherCAT terminals behind an EK1100

- The EL terminals behind an EK1100 are EtherCAT slaves of their own. Add them as modules of the EK1100 station. The device catalog has their identity and their process image as raw bytes; their typed PDO entries come from the maker's ESI file, which you import (below).
- Every PDO entry becomes a row: a bit a BOOL (%IX), a field of several bits one BOOL per bit, a word on a whole word %IW with the file's type (INT for analog values). Each terminal starts on the next multiple of its widest word, so the addresses are whole; the driver puts the data the same way.
- Import ESI file … on an EtherCAT coupler reads the maker's XML file and lists its devices with their input and output bytes and whether the catalog has them. Add to own devices saves the chosen ones as own devices (below), with their PDO entries; Save in catalog folder … writes them as device files elsewhere.
- The runtime checks that the terminals sit in the project's order, with the same product code and amount of data, before the line goes into operation. An EK1100 with terminals must for now be alone on its EtherCAT line, and its address area must start on a multiple of 8. Needs runtime v0.62.0 or later (EtherCAT driver 0.2.0).

## Own devices from the makers' files

- The device catalog Studio fetches holds only its own data: what the makers' manuals say and what the devices report. What only a maker's description file holds comes from the file you import, and Studio keeps it as an own device in Documents/Procerion/Devices (or the folder in PROCERION_DEVICES), laid over the catalog.
- PROFINET: Module catalog → Import GSDML file … reads the GSDML file you downloaded from the maker. Choose the access point (the coupler and its firmware) and Add to own devices. A WAGO 750-375 then gets its modules, submodules and parameters; until then it is recognised in a scan but cannot be planned.
- EtherCAT: Import ESI file … on an EtherCAT coupler, then Add to own devices (above).
- Module catalog shows how many own devices there are, a file that cannot be used with its reason, Show the folder and Read again. An own device replaces the catalog's device with the same article; delete its file to go back.

## Import from an electrical design

- Project → Import electrical design… brings the I/O cards, channels, tag names and function texts of an electrical design onto the selected PLC. An OpenECraft project (.oec) needs the package OpenECraft and OpenECraft itself on this computer; the project is only read.
- Keep the drawing and the PLC project in the same project folder, for example plc/ beside or inside the folder of the OpenECraft project. Studio then finds the drawing by itself: in the project's own folder, the folders in it, the folder above and the folders beside it. When there are several, you choose. Choose another file… takes a file from elsewhere.
- The project remembers the file by a relative path, so the whole folder can be moved or shared. While Studio is in front it follows the file. Electrical design under the device in the project tree says «changed» when cards, channels or texts are other than at the last import. Click the row to see the changes.
- To have changes taken in by themselves, right-click the row and choose Take in changes when the design is saved. Studio then follows the drawing also while you work in the other window. When something needs a decision, such as a channel that is gone, the import window opens instead. Click the row to see what was last taken in and to undo it. Only the project changes; uploading to the PLC is always a step of your own.
- OpenECraft leaves a folder it does not know alone when it saves, but does not take it along when it copies or archives the project. Copy the whole folder when the PLC project is to come along.
- The window shows what changes before anything is changed: the module each card becomes, new variables with their names, and variables that move with their module. Choose the module yourself where Studio does not know the order number, take the tick away from what you do not want, and choose the list new variables go to.
- The design owns the cards, channels and function texts; the program owns the name of a variable once it exists. The addresses are Studio's, computed from the modules in order, and can differ from those in the drawing.
- The project remembers what each channel became, so the next import of the same design shows only what changed. A card gone from the design leaves its module and variables in place until you say otherwise. Undo the import works while the window is open.

## Diagrams for the electrical design

- Project → Diagrams for the electrical design… writes the FBD and Ladder networks and SFC charts as pages (SVG) in the folder diagrams beside the project file, each time the project is saved. OpenECraft or another design tool can show them in its drawing set. DIAGRAM-EXPORT in the documentation describes the files.
- Each diagram has an ID that stays when the network or program is renamed, moved or changed. A copy gets its own. Copy ID gives it to paste into the other program.
- Choose A3, A4 or ANSI B. A diagram too large to read on one page is cut between its blocks into sheets that refer to each other. Macro steps are sheets of their own.
- Only diagrams that changed are written again, so the other program sees what is new.
- Studio 0.999.373 and older cannot open a project once the export has been switched on.

## Devices that are set up, not programmed

- Protection relays, drives and the like can have their settings in the project when a package for them is installed. Device settings → Settings from file in the project tree reads the maker's file. WRITING-AN-EXTENSION describes how such a package is made; the repository has an example with a made-up relay.
- The page shows the settings by section, with range, unit and description. Search all settings, or show only those changed from the default or with problems. Logic equations are written below the table. The extension checks them half a second after you stop typing.
- Save as file… writes the maker's file, and Read a file again… takes the values of a file into the same device. Studio never sends settings to the device; use the maker's program for that.
- The settings are saved in the project and compared in Versions. They can be read without the extension.
- An extension can also propose changes to the project, for example constants that follow a relay's settings. Proposed changes shows each change before it is made, and the last one taken in can be undone. Take its proposals without asking is a choice on this computer, and it never overwrites something you have changed since.

## Notes

- A coupler or field device is removed with Remove… beside its name, or by right-clicking its station in the device view or in the project tree. Studio asks first. Undo removal takes the last one back; variables in the program at its addresses stay.
- A coupler gets its own address area, for example from byte 1000, so its addresses do not collide with the PLC's own modules. Give it its own area from byte moves an older coupler.
- The addresses apply to Procerion Runtime. An OpenPLC device maps remote I/O with I/O configuration (OpenPLC).
- See also [[KNX_SETUP]] and [[WATCH]].
