# Blink through OpenPLC and a WAGO 750-362

The Norwegian original is [README.nb.md](README.nb.md).

Verified on 1 November 2026 against a local OpenPLC v4.3.1 runtime and a WAGO 750-362 at
192.168.10.225:502, unit ID 1. The device in the Blink project is `openplc_v4_1`; the running
program is NavigationDemo/MainInstance.

MainTask runs every 100 ms. `WAGO_Blink1` and `WAGO_Blink2` toggle opposite each other about
every two seconds. They are the first two digital outputs, on slot 3 (the first 750-508 of the
lab rack).

| Variable | PLC address | Modbus |
| --- | --- | --- |
| WAGO_Blink1 | %QX0.0 | FC15, offset 0, bit 0 |
| WAGO_Blink2 | %QX0.1 | FC15, offset 0, bit 1 |
| WAGO_Readback1 | %IX0.0 | FC01, offset 512, bit 0 |
| WAGO_Readback2 | %IX0.1 | FC01, offset 512, bit 1 |

OpenPLC's `modbus_master` plugin writes and reads back every 100 ms; Studio need not be open.
FC15 writes only the two bits and leaves the other ten digital outputs alone. The read-back is
the coupler's output image; terminal voltage and load were not measured.

## Building a new test package

Run `build.ps1` in this folder from PowerShell. The output is `.studio/wago-blink-build/program.zip`
with `debug-map.json` and `artifact.toml` beside it. Use `-SourceFile` for another exported ST file
with the same I/O addresses. The script only builds; it does not upload or start the runtime.

The package contains `conf/modbus_master.json`. In Studio, the setup can be imported under the
device's runtime I/O and enabled for build and upload; the ST code must have explicit BOOL
addresses matching it, and a changed setup needs a new build before upload. This JSON is for the
lab rack only, not a general driver.

## Result

36 read-backs over about 14 seconds showed both opposite output states and 7 transitions. The ten
other outputs were off and the coupler's two I/O error codes were 0; OpenPLC reported
`STATUS:RUNNING`. The sample logs are `verification.json` and `blink-observations.json`.

The WAGO manual, section 11.2.4, describes FC5/FC15 writing at 0..511 and FC1/FC2 read-back of
outputs at 512..1023:
https://www.wago.com/wagoweb/documentation/750/eng_manu/coupler_controller/m07500362_xxxxxxxx_0en.pdf

The debug adapter also verified the program identity `fc77aa477f163a02fa0cd5592d5e0bfd` and read
`WAGO_Blink1/2` and `WAGO_Readback1/2`. A read-back can lag the program output by one
communication round at an edge, so the samples are not atomic; see `debug-verification.json`.
