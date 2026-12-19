# Adding devices

How a device comes into a project, and the icons of the project tree. The Norwegian
original is [ADD-DEVICE.nb.md](ADD-DEVICE.nb.md).

## The dialog

Right-click a device or empty space in the project tree and choose **Add device…**; the same
dialog is in the Project menu and on the toolbar. It has:

- a name (letters A–Z, digits and underscore, starting with a letter or underscore; unique
  in the project, case ignored),
- full-text search over model, name and vendor, a vendor filter and optional grouping by
  category,
- the list of models with version and support status, and the selected model's description
  and declared editor capabilities (languages, objects, blocks), marked when it is a
  development profile.

**Add device** is enabled when a model is chosen and the name is valid.

## Where the models come from

The models are the `[[devices]]` of the installed packages' `package.toml` (see
[UTVIDELSER.md](UTVIDELSER.md)); Studio has no built-in list of vendors or models. The
packages that come with Studio offer the Procerion Runtime (with a local test profile) and
OpenPLC Runtime v4. Integration packages (`kind = "integration"`) add devices that are not
programmable; they get **Connection and tools** instead of programs, tasks and I/O.
Device descriptions imported under **Device descriptions…** ([ENHETSKATALOG.md](ENHETSKATALOG.md))
do not become models in this list; I/O stations are added in the device view.

## What adding does

Adding creates a named device in the project with its own connection settings, program
(Main), task configuration and device view, and selects it. No adapter or network connection
is started; that happens on the next explicit Connect. The device is saved with the project
file; passwords are never stored there.

Right-click a device to connect, rename or remove it. Removing disconnects the adapter but
does not stop a runtime on the PLC.

## Icons

The icons are Procerion's own vector drawings in egui, not copied from CODESYS or an icon
font: project, device, program and object kinds (PRG, FB, FUN, GVL, DUT, interface, class,
method, property), library, task, I/O, catalog, connection, trace, symbols, recipes, alarms,
data sources and black box. They use muted theme colours and scale with the GUI.

`--show-add-device` opens the dialog at start for visual checks.
