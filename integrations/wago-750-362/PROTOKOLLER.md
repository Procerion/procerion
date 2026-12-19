# Modbus TCP: the lab client

The Norwegian original is [PROTOKOLLER.nb.md](PROTOKOLLER.nb.md). This note describes
`crates/modbus` (`procerion-modbus`), the small read-only client used in the first lab work. The
runtime's own Modbus I/O (writing and reading every cycle, the coupler watchdog) is in
`crates/procerion-runtime/src/modbus_io.rs`; see [README.md](README.md).

## Addresses and data types

- The address is the explicit zero-based wire address (0–65535). Reference notation such as
  40001 is never sent as a wire address without a documented translation.
- FC01 reads coils, FC02 discrete inputs, FC03 holding registers, FC04 input registers.
- Registers are 16-bit big-endian and returned as raw `u16`. INT interpretation, scaling and any
  32-bit word order are properties of the channel, not guesses of the transport.
- FC01/02 bits are decoded LSB first. A BOOL inside a register needs an explicit bit index.

## The client

`crates/modbus` is a self-contained crate with its own workspace. A lab command looks like:

```text
procerion-modbus IP:PORT UNIT FUNCTION ADDRESS COUNT
procerion-modbus discover IP:PORT UNIT
```

All arguments are required; addresses and counts are decimal. No WAGO register is built in as a
default. It opens a TCP connection, sends one read, checks the answer and closes; the default
timeout is three seconds, with no automatic retry. `discover` reads identity, firmware, process
image sizes, I/O errors and the module descriptions with FC03.

Answers are checked for transaction ID, protocol ID, unit ID, function code, MBAP length and the
exact byte count. Exception answers and cut messages are errors, not process values; fragmented
TCP answers are handled. The client has no write functions.

## Verification

The automatic tests use a short-lived server on 127.0.0.1 and synthetic messages: wire addresses,
limits, bit and register decoding, bad headers, exceptions, truncated messages and fragmented
answers.

Sources: [Modbus Application Protocol V1.1b3](https://www.modbus.org/docs/Modbus_Application_Protocol_V1_1b3.pdf),
[Modbus specifications and TCP guide](https://www.modbus.org/modbus-specifications).
