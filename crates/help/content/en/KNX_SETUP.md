---
title: KNX
category: studio
keys:
---
A device with Procerion Runtime can read and write KNX group addresses over KNXnet/IP. A KNX gateway on the PLC translates between KNX and variables in Main.

## Setting it up

- Choose KNX under the device in the project tree and press Enable KNX for this device.
- Under Connection, choose Tunnel (KNX IP interface) with the IP address of the interface, or Routing (multicast) with the network interface.
- Add point creates a row: signal name, group address (for example 1/1/1), datapoint type (for example 9.001) and direction. In is KNX to PLC, Out is PLC to KNX.
- Read at start asks for the value when the connection comes up. For outputs, Answer reads replies with the last value, and Repeat writes the value again at a fixed interval.

## Importing from ETS

- Export the group addresses in ETS as CSV or XML and choose Import from ETS ….
- The names become signal names (æ, ø and å become ae, oe and aa) and DPST-9-1 becomes 9.001. Everything comes in as inputs; set the direction of the outputs afterwards.

## Using it in the program

- Insert into Main adds the missing Knx_ variables to Main, with Undo in the ST editor.
- The build stops with a message if the setup has errors or Main lacks variables. Otherwise the KNX setup goes with the program, and the runtime starts the gateway on upload.
- KNX gateway on the PLC shows whether the gateway is running while Studio is connected.
- Export setup … writes the generated files to a folder, for checking or manual operation.

## Notes

- WAGO's KNX modules (753-646/753-1646) are not used directly yet; use a KNX IP interface or an IP router.
- See also [[DEVICE_VIEW]] and [[GETTING_STARTED]].
