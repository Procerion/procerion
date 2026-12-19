---
title: Procerion Runtime
category: extensions
keys: PROCERION
---
Procerion Runtime is Procerion's own open-source PLC runtime. Studio builds the program, uploads it over the control port and reads and forces values while it runs.

## What it does

- Runs on a WAGO PFC200 (750-8212) with the local K-bus modules, and on a PC for tests.
- Builds ST, FBD and Ladder with STruC++ into a native program for the target.
- Swaps the program while running when a new build is uploaded. A new program starts without forces.
- Reads couplers such as the WAGO 750-362 over Modbus TCP, and KNX through a KNXnet/IP gateway that the runtime starts and watches.
- Supports Watch with live values and force, see [[WATCH]].

## Connection

- The control port uses TLS on port 7400, for example `tls://192.168.1.10:7400`. Choose the runtime's CA file when it uses its own certificate.
- Log in with the runtime user. Studio can remember the password in the system key ring; it is never stored in the project file.

## Notes

- The K-bus is free for the runtime only when the PLC runtime in the PFC200's web management is set to "None".
- See also [[GETTING_STARTED]].
