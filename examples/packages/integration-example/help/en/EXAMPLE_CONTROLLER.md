---
title: Example controller
category: extensions
keys: EXAMPLE_CONTROLLER
---
The example controller comes from the package *Example controller integration*. It shows how a device from another maker is read in Procerion: the package's device adapter lists the device's points and reads them, and Studio shows them in Watch, trends and the HMI like the variables of a program.

## Try it

- Add the device with **Add device** and enter any address, for example `demo`. The device is simulated; nothing is sent on the network.
- Open Watch: the points are listed instead of a build. *Room1.Humidity* is shown with a warning, because the device says its sensor is missing.
- **Tools → Open in …** starts the package's tool, which prints the points in its own window.

## Notes

- The device has its own application, so there is nothing to build or upload.
- The source of the adapter and the tool is in `examples/adapters/example-device` in the Procerion repository, under the MIT License. See [[GETTING_STARTED]] for Studio itself.
