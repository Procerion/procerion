---
title: Getting started
category: studio
keys:
---
From an empty project to a program running on the controller: write the program, check it, build it, upload it and watch the values.

## Steps

- Press New empty project in the start window, or choose a template. The project then has a PLC with the program `Main`; a project with nothing in it gets one the first time you press Simulate.
- Press Example: a blinking lamp in the empty program, and then Simulate: the program is built and runs on this PC, without a PLC, and the values stand beside the variables.
- The first build takes a few minutes, because Studio fetches the compilers (on Windows also Node.js when the PC has none). An error in the program is listed under Messages and marked on its line; correct it and press Simulate again.
- Open `Main (PRG)` in the project tree and write the program in Structured Text. More programs, function blocks, FBD and Ladder are added with Add object.
- Check ST checks syntax and types without building. Errors and warnings are listed under Messages and marked in the editor.
- Connect to the controller on the device's runtime page (address, user and password). The address alone is enough, for example `192.168.1.10`. The first time, Studio shows the PLC's certificate; compare its fingerprint and choose Trust the CA and connect. The password is not saved in the project file.
- Build compiles the program for the controller. Upload build and start sends it and starts it. Build and upload (Ctrl+F7) does both in one go when a PLC is connected.
- Open Watch to see the values: Read live values (read only) or Read once.

## Notes

- Press F1 in the ST editor on a keyword or a standard block for its help page, see [[PROGRAM]] and [[FUNCTION_BLOCK]].
- Values can be overridden for testing, see [[WATCH]].
- Curves of every cycle, traces and the black box on the PLC: [[SCOPE]].
- A new device (controller or I/O coupler) is added with Add device …
- I/O is mapped in the device view, see [[DEVICE_VIEW]]; KNX in [[KNX_SETUP]].
- Operator panels: [[HMI]]. Versions and sharing with Git: [[PROJECT_GIT]].
- Stuck? Ask the assistant: [[ASSISTANT]].
- Arrange the panels and go back to the default layout: [[LAYOUT]].
- Make your own templates and share them: [[TEMPLATES]].
- Extensions and the settings of Studio: [[EXTENSIONS]].
- Reports of the project, its I/O addresses and the configuration on the PLC: [[REPORTS]].
- Values the PLC fetches from web services (prices, weather): [[DATA_SOURCES]].
