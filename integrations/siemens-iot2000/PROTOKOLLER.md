# IOT2000: methods and protocols

The Norwegian original is [PROTOKOLLER.nb.md](PROTOKOLLER.nb.md).

The transport is decided by the installed service, not the product name. First document
IOT2020/IOT2040, operating system, architecture and the ports that are actually open; then
choose an adapter for one explicit service.

Working hypotheses to test:

- The Procerion Runtime or OpenPLC as a separate runtime, if a suitable binary or toolchain and
  the resource needs can be verified for this exact machine.
- Host identity and diagnostics through a small versioned agent. Its service contract and
  installation must be specified; no such agent exists.
- Serial or network protocols only where hardware, drivers and installed software offer them.
  No S7, Modbus or OPC UA support is assumed.

The first adapter must read service and host identity without arbitrary shell commands.
Compiler, deploy, debug and I/O bindings get separate contracts and tests.

Sources, checked 28 October 2026:

- [Siemens SIMATIC IOT2000, with the earlier IOT2020/IOT2040 models](https://www.siemens.com/en-us/content/sce-educational-institutions/iot2000/)
- [SIMATIC IOT2020/IOT2040 Operating Instructions, 07/2022](https://cache.industry.siemens.com/dl/files/658/109741658/att_899623/v1/iot2000_operating_instructions_enUS_en-US.pdf)

Open: exact variant, OS image, architecture and toolchain, services, I/O and the chosen runtime.
The unit has not been started yet (28 October 2026).
