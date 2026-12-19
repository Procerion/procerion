# PCD1.M2160: methods and protocols

The Norwegian original is [PROTOKOLLER.nb.md](PROTOKOLLER.nb.md).

SBC describes S-Bus as its proprietary communication for engineering and supervisory access.
The lab unit is a PCD1.M2160, HW F, FW 1.16.52 ([lab identity](IDENTITET.md)), so the PCD1.M2
manual is the family basis, but not proof of ports or functions in a firmware-verified lab
profile. Ether S-Bus is relevant for units with suitable Ethernet support; serial S-Bus needs
its own transport and port profile. Do not choose the variant from the family name alone.

Proposed adapter split: shared S-Bus framing and error interpretation in a reusable component,
with a PCD1-specific model profile and validation. Station address, port choice, media areas and
access level are documented from the right manual and the actual configuration.

Planned operations: identity, status and limited reading. Writing, online change, program
download and PG5 debugging are separate open interfaces. FUPLA/PG5 functions are not to be
presented as directly compatible with Procerion's FBD.

Sources, checked 28 October 2026:

- [PCD1.M2 hardware manual, 26-875](https://sbc-support.com/uploads/tx_srcproducts/26-875_ENG_Manual_PCD1M2.pdf)
- [SBC S-Net / Ether S-Bus](https://sbc-support.com/uploads/tx_srcproducts/26-215_ENG18_ChB0200_S-Net.pdf)

Open: configured transport, addressing, access, media and symbol map, and any export from the
existing project. The protocol implementation has not started.

## Transport basis, 31 October 2026

SBC's overview (26-215, chapter 2.5.2) gives UDP port 5050 for Ether S-Bus. That does not
confirm that the transport is enabled on the lab unit, and the overview alone is not a telegram
specification. The Modbus mapping is configurable (chapter 2.6.2) and must be taken from the
actual project before addresses are chosen.
