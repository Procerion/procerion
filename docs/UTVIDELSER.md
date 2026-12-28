# Extensions in Studio

How packages are seen and installed in Studio. The Norwegian original is
[UTVIDELSER.nb.md](UTVIDELSER.nb.md). What an extension can contain (adapters, tools,
content) is described in [INTEGRASJONER.md](INTEGRASJONER.md), and the planned package format
and app store in [PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md).

Open **Online → Extensions** in the ribbon, or choose Extensions in the project tree. The page shows
the installed packages and those in the catalog as cards, with search, categories and a page for
each: what it does, where in Studio it is found, versions, licence and what it holds.

## The catalog

The catalog is `extensions.json` in the newest release of
[procerion-extensions](https://github.com/Procerion/procerion-extensions/releases), with
`SHA256SUMS` and `SHA256SUMS.sig`. Studio fetches it when the page is opened (it can be turned off in
Preferences → Extensions) and uses it only when

- the signature is by a key Studio comes with (`crates/procerion-runtime/update-keys.pub`, the keys
  of the runtime's updates), and `SHA256SUMS` has the hash of the catalog;
- a downloaded package has the size and the SHA-256 the catalog tells, and the ID and version.

Nothing about the user or the project is sent. The last catalog is kept in Studio's state folder
and checked again when it is read. `PROCERION_EXTENSION_CATALOG` is another address to fetch it from,
for example a company's own mirror; the signature must still match. The catalog is made and signed
with `scripts/sign-extensions.ps1`. An extension that needs a newer Studio, or has no programs for the
operating system, is shown without an Install button.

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

## From a file

**From a file** installs a zip with one package folder, or the folder of a `package.toml`. Studio reads
it in the background and shows the name, ID, version, publisher and every file before anything is
copied. A package with programs of its own requires you to confirm that you trust its source: Studio
cannot tell who made a package from a file.

## What is installed

Every ordinary file below the manifest's folder is included, also documentation and binaries, so
choose a separate package folder, not a whole repository. Installation uses exactly the bytes that
were shown, and the package appears through a folder rename once all files are written.

Studio installs into your own package folder: `Documents/Procerion/Packages/<package-id>` in your
home folder, or the folder in `PROCERION_PACKAGES`. A new version replaces the installed one, which
comes back if the new one cannot be put in place. **Remove…** deletes the package's folder there and
nothing else; what projects have set up for the extension stays in them.

The packages that come with Studio are in `packages/` beside Studio. A newer version in your folder is
used instead of one of them, except the Procerion and OpenPLC runtimes, which belong to the Studio
they came with. The HMI gateway finds a package beside itself first, then in your package folder.

To make a package yourself, see [WRITING-AN-EXTENSION.md](WRITING-AN-EXTENSION.md).

Limits: 512 files, 256 MiB, 1024 file and folder entries, 12 folder levels, and a manifest of at
most 2 MiB. Links, junctions and paths outside the package are rejected, and hidden staging folders
are ignored. This is not an OS sandbox: a package's programs run with your rights when you use it.

Installation starts no adapter, runtime or PLC operation. **Open connection** only opens the
settings; connecting happens on your next explicit action.

## Capabilities

A package's editor capabilities are declarations, not proof of compiler, deploy or debug
support, and Studio offers only what it implements itself. Packages without a working adapter
do not become programmable devices in **Add device**.

`--show-extensions` opens the overview for visual checks.
