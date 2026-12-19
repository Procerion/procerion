# WAGO raw analog input example

Six INT input words at %IW0..%IW5, read using Modbus FC04 registers 0..5 from the LAB WAGO 750-362 at 192.168.10.225, Unit 1. One register maps to one INT; there is no two-word DINT packing.

Main.st and modbus_master.json were packaged successfully with STruC++ 0.7.0. The minimal standalone package was built locally; the combined test below was deployed and verified. Direct reads from the coupler returned six raw words, but channel scaling, status-bit interpretation, electrical calibration and sensor-quality behavior remain unverified. Do not interpret the raw values as mA or engineering units.

In Studio, open I/O configuration and use **16-bit inputs…** to configure the block, or import modbus_master.json. New imports are excluded from builds until explicitly enabled. Copy the ST declaration snippet into the intended program. Rebuild/upload explicitly to change the runtime. Keep-last-value does not prove the current sensor value is valid; a separate validity strategy is required.

The running digital acceptance program was not changed while creating this example.

## Combined runtime test — 5 November 2026

A separate copy of the current Blink acceptance project was extended with AnalogRaw0..5 at %IW0..5 and a six-register FC04 point. The extra digital test input added by the user was preserved. The combined package was uploaded, compiled and started on OpenPLC v4.3.1. Five stable samples matched the six INT Watch values against direct FC04 reads: `[3, 3, 3, 3, 3, 3]`. The digital ST/FBD/LD chain and first output image also matched the current physical input; both I/O error registers were zero.

See runtime-verification.json, Combined.st and combined_modbus_master.json. Program identity is recorded in the measurements. Watch data is little-endian by variable width; response bytes 8–9 describe payload bytes, not variable count (15 variables occupy 21 bytes here). Watch and direct Modbus reads are sequential; the test checked unchanged raw input words before and after each Watch request.

This is not a calibrated 4–20 mA test. The observed constant raw 3 does not establish sensor validity, scaling, status-bit meaning, analog dynamics or signed-range behavior. Electrical output voltage remains unmeasured. Previous runtime files and both project files were backed up before deployment; the original project files were not overwritten.
