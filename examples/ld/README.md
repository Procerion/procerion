# Ladder examples

Open a Ladder object and choose **Ladder examples**, or use **Import Ladder**
to browse to any `.ld.toml` file. Review the preview, choose a unique program
name and select **Import as new program**. Existing objects are kept.

- **start-stop.ld.toml**: start/stop with a parallel seal-in branch. `Motor`
  remains true after `StartRequest` returns false. `StopRequest = TRUE` opens
  the normally closed contact in both branches and clears `Motor`.
- **timer-counter.ld.toml**: a one-second TON with `Elapsed : TIME`, followed
  by an independent CTU that counts three rising pulses. `CounterReset` resets
  the counter, `CountValue` receives CV and `Reached` receives Q.

All inputs start false. These examples contain local variables without physical
I/O addresses. Import creates editable logic; it does not run the program or
connect to a runtime. Configure a task call, check the program and use your
normal build/upload workflow when ready. External libraries and device mappings
are not included. File format 1 requires GUI v0.261.0 or later; the built-in
example menu is available from v0.262.0.

- **int-limits.ld.toml** (GUI v0.263.0): `Enable AND Measured >= Limit` drives
  `High`, and `Enable AND Measured < -10` drives `Low`. Choose a network's
  **Compare** properties to edit the operator and INT operands. Integer constants
  are decimal values from -32768 to 32767. Diagram schema 8 is required.

- **comparison-chain.ld.toml** (GUI v0.265.0 menu): INT comparison followed by
  CTU and TON. For a repeatable input generator and ordered task, use the complete
  project in `../openplc/ladder-pipeline` and follow its README.
