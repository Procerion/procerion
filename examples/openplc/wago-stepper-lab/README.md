# STEP/DIR sequence for the lab

The Norwegian original is [README.nb.md](README.nb.md).

`FB_LAB_STEPPER_PULSES` makes 1–32 slow test pulses for an indicator or a simulated drive. In
`Main.st`, `Run` can be wired to a lab switch: start with the switch off and turn it on. The block
latches direction and step count at the start and holds each high and low level for at least one
second at regular scans. Release the switch to abort; after a finished sequence the switch must go
off before a new one.

`CommandedSteps` counts rising edges in the PLC program. In the example each commanded step is
1 mm of simulated X position. Use a separate read-back of the WAGO output to see which levels
reached the process image. The block assumes lab I/O and has no axis control or mechanical
position feedback.

`native-harness.cpp` runs the block's generated C++ with a simulated 100 ms task clock. Build with
STruC++ by putting the block source and `Main.st` in the same ST build, and link the test program
with the generated block source and `pou_TON.cpp`.
