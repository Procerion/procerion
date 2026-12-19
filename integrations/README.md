# Lab integrations

These folders are notes for devices Procerion works with or plans to, one folder per
device family. Code lives elsewhere: runtime adapters in `plugins/`, bus drivers in
`drivers/`, device descriptions in the `procerion-devices` catalog. A device-specific
function needs a documented model, firmware and test basis before it is announced as
supported. The Norwegian original is [README.nb.md](README.nb.md).

| Folder | Status |
| --- | --- |
| [OpenPLC](openplc/README.md) | alternative runtime, adapter in use (build, deploy, Watch, force) |
| [WAGO 750-362](wago-750-362/README.md) | Modbus TCP coupler, supported as remote I/O for the Procerion Runtime |
| [SAIA Burgess PCD1.M2160](saia-pcd1/README.md) | planned, no code |
| [SAIA Burgess PCD2.M5](saia-pcd2-m5/README.md) | planned, no code |
| [Siemens IOT2000](siemens-iot2000/README.md) | planned, no code |
| [Siemens LOGO! 6ED1 052-1FB00-0BA8](siemens-logo/README.md) | later candidate |

Each folder has a README and a PROTOKOLLER note with methods, GUI needs, open questions and
sources. New integrations can start from the [template](_template/README.md); the concepts
(adapter, tool, content) are in [INTEGRASJONER.md](../docs/INTEGRASJONER.md).

The identifiers `org.procerion.saia-pcd1`, `org.procerion.saia-pcd2-m5`,
`org.procerion.siemens-iot2000` and `org.procerion.siemens-logo` are proposed future package
IDs; nothing registers them in Studio.

The protocol notes keep vendor documentation apart from proposals for our adapters. A property
documented for a product family does not confirm that the lab unit has it, or the right licence
or firmware.
