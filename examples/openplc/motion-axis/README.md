# One axis with Motion / CNC

Add Procerion Motion / CNC 0.8.0 and use Main.st as an entry program. The example defines a single set of command and feedback signals for a drive adapter. It contains no physical I/O addresses. The position and speed values are examples in the units configured for the axis.

1. Call the stop block before mode selection. A stop or unavailable feedback withdraws mode permission before the operation blocks run in that scan.
2. Keep all mode inputs low until the drive reports idle. Select one mode and use a separate Execute or jog request.
3. While stopping, keep motion commands inactive and forward StopCommand to the adapter. Before rearming, require fresh standstill and idle feedback and release all mode requests.

The adapter must distinguish idle from standstill. Idle also means it has no pending or active operation. Home and move share busy and done feedback from the selected operation. DriveHomed represents the current position reference, independent of the last homing block result.

The native harness tests the generated MotionAxis program with a simulated 100 ms task. It checks homing, move, stop priority in the same scan, no automatic restart, and exclusive jog.
