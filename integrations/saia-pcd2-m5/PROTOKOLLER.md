# PCD2.M5: methods and protocols

The Norwegian original is [PROTOKOLLER.nb.md](PROTOKOLLER.nb.md).

The PCD2.M5 manual and SBC's S-Net documentation are the basis for choosing a communication
profile. Ether S-Bus is a candidate on the right Ethernet-equipped model; a serial connection
must be described separately if relevant. Verify the physical port and configuration in the lab.

The adapter is proposed split into transport, media and symbol access, and a model profile.
Identity, status and reading come first. Register width, sign, symbol address, scaling and error
states must be documented with a known PG5 project and concrete test values.

S-Bus access does not give a compiler, program download or a compatible ST runtime. A PG5 bridge
would be its own optional adapter with its own host and tool requirements. Replacing the runtime
is a separate investigation of hardware, boot and I/O.

Sources, checked 28 October 2026:

- [PCD2.M5 manual, 26-856](https://prod-edam.honeywell.com/content/dam/honeywell-edam/hbt/en-us/documents/regulatory-documents/certificates-of-approval/sbc/26-856_EN_Manual_PCD2M5.pdf)
- [SBC S-Net / Ether S-Bus](https://sbc-support.com/uploads/tx_srcproducts/26-215_ENG18_ChB0200_S-Net.pdf)

Open: the complete model code, firmware, transport and port configuration, modules and an
available symbol or project export. The sources must be matched against the lab unit's revision.
