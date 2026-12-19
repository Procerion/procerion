# Siemens IOT2000

Proposed package ID: `org.procerion.siemens-iot2000`. Status: planned, no driver code. The
Norwegian original is [README.nb.md](README.nb.md).

The lab unit is a first-generation IOT2000, which is not enough to choose the exact variant.
Still open: IOT2020 or IOT2040, hardware revision, CPU architecture, OS image and installed
services. Siemens lists these as earlier models; IOT2050 data must not be used as the profile
for the lab unit.

The integration is to describe a gateway or host machine and a separately chosen runtime. The
Siemens brand gives no support for S7, TIA programs or a given PLC runtime. The Procerion
Runtime or OpenPLC can be examined as their own track once toolchain, OS, resources and I/O are
known.

GUI needs: host identity, OS and architecture, the endpoint of the chosen service, runtime
identity and any I/O extensions. Host diagnostics and PLC operations get separate capabilities.
An SSH terminal does not become a hidden deploy mechanism.

The first lab goal is an inventory and a documented service connection. No runtime, package or
OS update is installed as part of this survey.

See [protocols](PROTOKOLLER.md).
