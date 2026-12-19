# WAGO 750-362: remote I/O over Modbus TCP

The 750-362 is a fieldbus coupler between Ethernet/Modbus TCP and WAGO I/O modules. It is
remote I/O, not a programmable PLC: the program runs in the Procerion Runtime (or OpenPLC),
which exchanges the process image with the coupler. The Norwegian original, a log of the first
lab work in November 2026 (GUI v0.221–v0.400), is [README.nb.md](README.nb.md).

## What is supported today

- **Device view**: add the coupler to a project with **+ Device…**, place its modules, and let
  Studio calculate the fixed address of every channel (word modules first, then digital bits).
  **Read from the coupler** reads its module list (registers 0x2030…) and process image sizes
  (0x1022–0x1025), shows differences per slot and can build the station from what the coupler
  reports. See [DEVICE-VIEW.md](../../docs/DEVICE-VIEW.md).
- **Procerion Runtime**: `"io": {"kind": "modbus", ...}` or a coupler in the program package
  (`fieldbus.json`) runs a separate I/O thread that writes outputs with FC16 and reads inputs
  with FC04 from register 0, sets up the coupler's Modbus watchdog (0x1000–0x100A) so the
  outputs go off if the runtime stops talking, and reconnects after interruptions. Several
  couplers can share a program, each in its own address area. See
  [PROCERION-RUNTIME.md](../../docs/PROCERION-RUNTIME.md).
- **Device catalog**: the coupler and its modules are described in `procerion-devices`
  (`[communication.modbus]` with registers and the module list); the catalog's description is
  the standard profile of the runtime.
- **OpenPLC**: runtime Modbus I/O in the build, see
  [examples/openplc/wago-blink](../../examples/openplc/wago-blink/README.md).

Lab tests: reading and writing against the lab coupler from the PC and from a WAGO PFC200
(K-bus and the 750-362 at the same time, November 2026); the watchdog switched the outputs off
when the runtime was killed.

## Notes

- Addresses are zero-based on the wire; `%IWn` is byte `2n` of the input image.
- A 753-1646 (KNX) on a fieldbus coupler is not supported by WAGO there, and its protocol is not
  public: Studio shows only its byte area.
- `crates/modbus` (`procerion-modbus`) is a small separate read-only client and CLI used for lab
  checks (`procerion-modbus IP:PORT UNIT FUNCTION ADDRESS COUNT`, `discover IP:PORT UNIT`); see
  [PROTOKOLLER.md](PROTOKOLLER.md).

## Sources

- [WAGO 750-362 manual](https://www.wago.com/wagoweb/documentation/750/eng_manu/coupler_controller/m07500362_xxxxxxxx_0en.pdf)
- [Modbus specifications](https://www.modbus.org/modbus-specifications)
