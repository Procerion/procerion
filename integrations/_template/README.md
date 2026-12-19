# Template for a new integration

Create a folder here, and later a separate adapter package. Describe:

1. Package ID, roles, licence, version and supported host platforms.
2. Exact models, firmware or OS, and which variants are not verified.
3. Implemented operations, fixture tests and lab tests, each on its own.
4. Protocols, transport, addressing, authentication and the error and timeout model.
5. GUI needs: connection, channels, tasks, symbols and diagnostics.
6. Compiler, runtime and debug bridges and dependencies, if they really exist.
7. Sources with title, link, document version and date; open questions.

Write at least README.md and PROTOKOLLER.md. Machine-readable functions belong in the package
manifest; Markdown alone enables no GUI function. See the
[package design](../../docs/PAKKER-OG-APP-STORE.md) and
[INTEGRASJONER.md](../../docs/INTEGRASJONER.md). The Norwegian original is
[README.nb.md](README.nb.md).
