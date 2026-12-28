---
title: Extensions and settings
category: studio
keys:
---
Extensions add views to the scope, services on the PLC (such as Home Assistant or a charging station system), tools and devices. The settings of Studio itself are in one window.

## Extensions

Open the page with **Online → Extensions** in the ribbon, or in the project tree. The list to the left shows all of them, the installed ones, those with an update, or one category; the search looks in names and descriptions. Press a card to read what the extension does and where in Studio you find it afterwards.

- **Install** and **Update** download the extension and put it into use at once. Studio checks that the catalog is signed by Procerion and that the package is the one the catalog names.
- **From a file** installs a package you got in another way: a zip, or a folder with `package.toml`. Studio cannot tell who made such a package, so it asks whether you trust the source when it has programs of its own.
- **Remove…** is on the page of an extension you installed. What projects have set up for it stays in them, and one that runs on a PLC keeps running there.
- An extension that comes with Studio cannot be removed, but a newer version from the catalog is used instead of it. The Procerion and OpenPLC runtimes follow Studio.

Without a network the page shows the installed extensions and the catalog from last time.

## Settings

**Ctrl+,** or the button **Preferences** at the top right opens the settings on this computer: language, what Studio starts with, theme, zoom and ribbon, live checking of ST, the assistant, extensions, the module catalogue, and where Studio keeps its files. A change is used at once.

Settings that belong to a project or a PLC are in the project tree, not here.

See also [[GETTING_STARTED]], [[LAYOUT]] and [[ASSISTANT]].
