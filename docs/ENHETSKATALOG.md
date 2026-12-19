# Packages and device descriptions

What packages, the device catalog and imported device descriptions are, and how they relate.
The Norwegian original is [ENHETSKATALOG.nb.md](ENHETSKATALOG.nb.md). Installing packages is
described in [UTVIDELSER.md](UTVIDELSER.md), the format of the catalog in the
`procerion-devices` repository (`FORMAT.md`), and the plan in
[FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md).

## IDE, runtime and libraries are separate

Studio owns documents, the project model, editors and the catalog services. A runtime is an
environment that runs programs; a library holds types, functions and function blocks. A
package can bind them together with a compiler and an adapter without Studio knowing the
vendor. Studio can edit and organise a project even when its package is not installed.

## Three kinds of description

| | What | Where |
| --- | --- | --- |
| **Packages** | runtimes, adapters, tools, editor capabilities, help pages | `packages/*/package.toml` ([UTVIDELSER.md](UTVIDELSER.md)) |
| **Device catalog** | I/O modules, couplers, field devices: identity, process image, channels, communication, drawings | the `procerion-devices` repository, fetched with git into `.studio/device-catalog/<version>` from the device view |
| **Device descriptions** | imported vendor files, kept as passive metadata | `.studio/device-library` (**Device descriptions…**) |

### The device catalog

The device view uses the catalog to lay out stations, give addresses, read couplers and
start field buses: WAGO, Beckhoff, Weidmüller and others, buses and their links (which
module fits which backplane), and for each device its `[identity.*]`, `[process]`,
`[[channel]]`/`[[point]]` and `[communication.*]` tables. The catalog is versioned with git
tags and a SHA-256 manifest; Studio uses a fixed default version and never changes it in place.

The published catalog holds only its own data: what the makers' manuals say and what the
devices report about themselves (identity numbers, process image sizes). Nothing in it is
extracted from a maker's description file. What only such a file holds (PROFINET modules and
parameters, typed EtherCAT PDO entries) comes from the file the user imports, and Studio keeps
it as an **own device**: a catalog entry in `Documents/Procerion/Devices` (or the folder in
`PROCERION_DEVICES`), with the catalog's layout `vendors/<vendor>/devices/<article>.toml`, laid
over the fetched catalog. An own device replaces the catalog's entry with the same vendor and
article and keeps its drawing; a file that cannot be used is named with its reason in Module
catalog (`own_devices.rs`, `device_catalog::with_own`).

Vendor files are turned into entries by importers in Studio and the drivers:

| Format | Importer |
| --- | --- |
| EtherCAT ESI (XML) | **Import ESI file…** on an EtherCAT coupler, then **Add to own devices** (`esi.rs`) |
| PROFINET GSDML (XML) | **Import GSDML file…** under Module catalog, choose the access point, **Add to own devices** (`own_devices.rs`, reading with `drivers/profinet/src/gsdml.rs`); `procerion-profinet gsdml FILE --catalog` prints the same tables |
| EtherNet/IP EDS | **Import EDS file…** on an EtherNet/IP device (`eds.rs`) |
| BACnet EDE (CSV) | **Import object list (EDE)…** on a BACnet device (`bacnet_list.rs`) |
| Modbus register lists (CSV) | **Import register list (CSV)…** on a Modbus field device (`field_list.rs`) |

Each importer reads only what it understands and says what it leaves out.

### Device descriptions

**Device descriptions…** imports CODESYS device descriptions (`.devdesc.xml`) and archives
(`.package`, `.zip`) as passive metadata: identity (type, id, version, name, vendor), the
original XML unchanged, and simple process channels (BOOL bitfields and raw WORD parameters)
where they can be read safely. Limits: 2 MiB per XML file, 64 MiB in all, archives up to
512 MiB with safe paths only. Duplicate identities are rejected without overwriting.

Nothing in a vendor package is executed: no installer, DLL, script or CODESYS runtime, and
referenced files are not downloaded. Procerion never changes an installed CODESYS device
repository. Imported descriptions do not become programmable models in **Add device**.

## Sources

- [CODESYS Device Repository](https://content.helpme-codesys.com/en/CODESYS%20Development%20System/_cds_cmd_device_repository.html)
- [CODESYS: Installing Devices](https://content.helpme-codesys.com/en/CODESYS%20Development%20System/_cds_installing_device.html)
