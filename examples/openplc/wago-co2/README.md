# CO2 sensor on standard WAGO 750-466

Proposed LAB channel: slot 8 / channel 1 (first 750-466), first analog input word, FC04 address 0, %IW0. Confirm the physical channel after connecting the sensor. Sensor range supplied by the user: 4–20 mA corresponds to 0–2000 ppm.

This example is specific to the standard 750-466 data format. Other variants, especially /000-003, need different decoding. The WAGO-authored manual, version 1.4.0, pages 27–28, describes the standard format and status bits: https://www.anv-tech.ru/assets/docs/m07500466_xxxxxxxx_0en.pdf .

FB_WAGO_750466_CO2 accepts the unmodified INT word. Ppm and Current_mA reset to zero unless Valid is true; zero alone must never be interpreted as a valid concentration. SignalValid means the word has no detected format/module fault. It does not prove current communication or sensor accuracy. UnderRange includes the module's underflow/wire-break indication.

TransportHealthy defaults FALSE and must be supplied by an independent communication/freshness mechanism. OpenPLC's keep-last-value policy supplies no such proof. A permanently TRUE operator flag is an assumption, not a watchdog. The prepared GUI project deliberately leaves this input FALSE. Automatic transport health is still pending.

For accepted standard words: ppm = raw * 2000 / 32760. Endpoint checks give 0 and 2000 ppm; the encoded midpoint raw 16384 gives approximately 1000.244 ppm because of the module's quantization/endpoints. Current_mA is reconstructed from the same accepted raw word. No physical calibration is claimed.

Offline.st composes the block in an ST program without physical I/O. It was compiled with STruC++ 0.7.0 and exercised by native-harness.cpp over all 65536 INT values, plus endpoints, module faults, communication gating and output clearing. The six-word analog transport was verified separately; the CO2 example has not been deployed or tested with a connected sensor.
