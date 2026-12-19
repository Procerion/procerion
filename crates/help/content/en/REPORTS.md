---
title: Project reports
category: studio
keys:
---
The report describes the project as it is in Studio right now: project information, controllers, I/O, tasks, objects, libraries and what the program takes with it to the PLC. It is opened from the Project information page → "Export report…".

## Formats

- **HTML** and **PDF**: a readable report with a table of contents. "with source and diagrams" also includes the ST code and the FBD/LD diagrams.
- **JSON**: the whole snapshot with exact text, for further processing.
- **Markdown**: an inventory that can be versioned.
- **I/O addresses CSV**: one row per channel of the device view with station, module, channel, address, type and the variable the program has on the address.
- **I/O mapping CSV**: the older OpenPLC channels with Modbus addresses.

## What the report shows

- **Snapshot**: Studio version, time, SHA-256 of the project, whether unsaved changes are included, and the Git commit the project file stands on (with branch, and whether the file has changed since).
- **I/O addresses**: every station (the PLC's own modules, couplers and field devices) with the addresses the device view computes and the variable declared on the address in Main, a GVL or a program.
- **Configuration on the PLC**: alarms, recipes, the symbol configuration, PLC services (Modbus server, status page, RTU), the HMI on the PLC, traces and the black box.

## Notes

- The report is made from the project, not from what runs. It does not read the modules on site.
- Passwords, the HMI token and other secrets are never included. Embedded documents are named only.
- See also [[DEVICE_VIEW]] and [[PROJECT_GIT]].
