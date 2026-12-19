# SAIA Burgess PCD1.M2160

Proposed package ID: `org.procerion.saia-pcd1`. Status: planned, no driver code. The Norwegian
original is [README.nb.md](README.nb.md).

The lab unit is a **PCD1.M2160** with **FW 1.16.52**, **HW F** and booter **1.16.14 1222**; see
the [recorded lab identity](IDENTITET.md). Transport, addressing and available protocol
functions must still be confirmed.

The first adapter goal is identity, status and reading an agreed PCD medium or symbol. S-Bus is
a candidate where the unit supports the right variant; other protocols must be confirmed
separately. General IEC ST/FBD deploy to a PCD1 is not assumed because PG5 can program it.

## GUI needs and lab tasks

- A connection profile with model, transport, station or endpoint addressing and timeout.
- A symbol or media view with address, data type and quality; raw value and scaling shown
  apart.
- Device status, firmware, an I/O overview and a clear statement that deploy and debug are not
  supported.
- Compare a known point with the existing PG5 project or engineering view.
- Test interruption and recovery before any write function is built.

The PCD1 profile needs its own test evidence even when transport code is shared with the
PCD2.M5. The folder itself enables no capability.

See [protocols](PROTOKOLLER.md).
