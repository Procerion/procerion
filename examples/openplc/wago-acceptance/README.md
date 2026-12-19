# Blink ST/FBD/LD acceptance test

Lab verified 5 November 2026 (Europe/Oslo), OpenPLC v4.3.1 and WAGO 750-362 at 192.168.10.225, Unit 1.

A physical switch on slot 1 / channel 1 was changed OFF -> ON -> OFF. The test reads FC02 address 0 into %IX1.0, passes the signal through Main (ST), AcceptanceFBD (generated from an actual FBD network), and AcceptanceLD (generated from an actual LD rung), and writes one coil using FC15 address 0, %QX0.0 (slot 3 / first output). Task execution order is ST, FBD, LD at 100 ms. Shared signals use a GVL.

Five read-only debug samples in each stable state matched all seven symbols and independent WAGO input/output-image reads. The other eleven output bits remained OFF and both I/O error registers read zero. The adapter checked program identity 665a780c1f2c897ea14677e2fffa44a7. See on.json and off.json. Samples across Watch and Modbus are sequential, not atomic or deterministic cycle traces.

Main.st is the combined source exported by Studio, including source mappings and task configuration. The original Blink project was not overwritten. Runtime files and the previous program were backed up before deployment.

This verifies the physical-input-to-runtime-to-output-image chain in both states. It does not verify electrical output voltage/load or the visual online annotations in the editors. Generic 16-bit analog mapping/scaling is not included in this test.
