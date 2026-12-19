# Extensions and manual local installation

How packages are seen and installed in Studio. The Norwegian original is
[UTVIDELSER.nb.md](UTVIDELSER.nb.md). What an extension can contain (adapters, tools,
content) is described in [INTEGRASJONER.md](INTEGRASJONER.md), and the planned package format
and app store in [PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md).

Open **Tools → Extensions**, or choose Extensions in the project tree. The overview lists the
local packages with search, details, device models and declared editor capabilities.

## Tools from an extension

A package can declare **tools**: programs with their own window. They open with
**Tools → Open in …** when a device of the right model is selected, or from the device's
connection page. Devices that cannot have a program (from packages with
`kind = "integration"`) show **Connection and tools** in the project tree, with the address
and the tools. Studio starts a tool without a shell, with the device's address, name, project
and language as arguments (`{endpoint}`, `{device}`, `{project}`, `{language}`), never with a
password.

A package can also bring help pages (`help/` in the package), shown in the help under
*Extensions*.

## Texts in several languages

A package writes name, category and description in its own language in the plain fields, and
may add texts per language in `i18n` tables. Studio shows the text for the chosen language
(`en`, `nb`, `de`, `fr`) and falls back to the plain fields when a language is missing:

```toml
name = "Example runtime"

[i18n.nb]
name = "Eksempel-runtime"

[[devices]]
id = "box"
name = "Box"
category = "Test environment"
description = "For testing."

[devices.i18n.nb]
category = "Testmiljø"
description = "For testing."

[[tools]]
id = "admin"
name = "Admin"
description = "Device settings."

[tools.i18n.nb]
description = "Enhetsinnstillinger."
```

The language code is 2–5 lower-case letters (or a hyphen), at most 16 languages and 2000
characters per text. The packages that come with Studio have English in the plain fields and
Norwegian, German and French in `i18n`.

## Browse and preview

1. Choose **Browse…** and find `package.toml` in its own package folder. A path can also be
   pasted and read with **Preview**.
2. Read name, ID, version, status, models, languages, objects and blocks.
3. Open the file list to see every file that will be copied. A missing adapter for the host
   operating system is shown, but an incomplete or metadata package can still be installed.
4. A package with adapters or other executables requires you to confirm that you trust its
   source. Signatures and publishers are not verified yet.
5. Choose **Install package**. The overview is refreshed when copying is done.

The manifest is schema 1. Archives (`.procerion-package`), schema 2 and the app store are
planned. The harmless metadata demo `examples/packages/org.procerion.catalog-demo/package.toml`
and the integration example `examples/packages/integration-example` can be used to try it.

## What is installed

Every ordinary file below the manifest's folder is included, also documentation and binaries,
so choose a separate package folder, not a whole repository or project root. The preview reads
a limited snapshot in the background, and installation uses exactly those bytes even if the
source files change afterwards. The package appears through a folder rename once the files are
copied.

Studio installs into your own package folder: `Documents/Procerion/Packages/<package-id>` in
your home folder, or the folder in `PROCERION_PACKAGES`. **My package folder** opens it. The
packages that come with Studio stay in `packages/` beside Studio and are read first; a package
in your folder cannot replace one of them (it is left out with a warning). Existing IDs and
folders are not overwritten, and there is one installed version per ID; to install a new
version, delete the package's folder in your package folder first. The HMI gateway finds a
package beside itself first, then in your package folder.

To make a package yourself, see [WRITING-AN-EXTENSION.md](WRITING-AN-EXTENSION.md).

Limits: 512 files, 64 MiB, 1024 file and folder entries, 12 folder levels, and a manifest of at
most 2 MiB. Links, junctions and executable paths outside the package are rejected, and hidden
staging folders are ignored. This is not an OS sandbox or a full production installer; signing
and dependency checks remain.

Installation starts no adapter, runtime or PLC operation. **Open connection** only opens the
settings; connecting happens on your next explicit action.

## Capabilities

A package's editor capabilities are declarations, not proof of compiler, deploy or debug
support, and Studio offers only what it implements itself. Packages without a working adapter
do not become programmable devices in **Add device**. Updating and uninstalling are shown
disabled with an explanation, and no catalogue service is contacted.

`--show-extensions` opens the overview for visual checks.
