# Documentation

`NAME.md` is English; where a Norwegian page exists, it is `NAME.nb.md` (for many
pages the original development note). The help
pages inside Studio (F1, `crates/help/content/`) are in English, Norwegian,
German and French and describe how to use each function.

## Overview

- [Architecture](ARKITEKTUR.md)
- [Target platforms and capabilities](PLATTFORMER.md)
- [Integrations, extensions and migration](INTEGRASJONER.md)
- [Processes on the PLC and the signal bus](PLS-PROSESSER.md)
- [IEC 61131-3:2025 conformance](IEC61131-3.md)
- [Technology sources](KILDER.md)
- [Roadmap](ROADMAP.md)
- [Licensing](../LICENSING.md) and [contributing](../CONTRIBUTING.md)

## Runtimes and interfaces

- [Procerion Runtime](PROCERION-RUNTIME.md)
- [Plugin API v1](PLUGIN-API.md), schema and examples in [plugin-api/v1](plugin-api/v1)
- [Diagrams for an electrical design tool](DIAGRAM-EXPORT.md): the SVG pages and their index, for those who read them
- [Writing an extension](WRITING-AN-EXTENSION.md): adapters, tools and packages from the working example
- [Signal bus v1](SIGNALBUSS.md), schema in [bus/v1](bus/v1)
- [Communication between PLC and HMI](HMI-KOMMUNIKASJON.md)
- [OpenPLC adapter](OPENPLC.md)
- [Command line](CLI.md): projects made, checked, built and tested from scripts, CI and agents
- [MCP servers](MCP.md): an AI assistant that reads, or makes, a project

## Devices and fieldbuses

- [Device view](DEVICE-VIEW.md)
- [Adding devices](ADD-DEVICE.md)
- [Packages and device descriptions](ENHETSKATALOG.md)
- [Fieldbuses and device packages](FELTBUSS-OG-ENHETSPAKKER.md)
- [PROFINET](PROFINET.md)
- [KNX](KNX.md)

## Studio

- [Design direction](DESIGN.md) and [layout](LAYOUT.md)
- [Project files](PROSJEKTFILER.md)
- [Objects and the FBD editor](OBJECTS-FBD.md)
- ST: [editor](ST-EDITOR.md), [language service](ST-SPRAKTJENESTE.md),
  [search](ST-SOK.md), [build diagnostics](ST-BYGGEDIAGNOSTIKK.md)
- FBD: [connection menu](FBD-KOBLINGSMENY.md), [numeric signals](FBD-NUMERISKE-SIGNALER.md),
  [variables and undo](FBD-VARIABLER-OG-ANGRE.md), [Execute](FBD-EXECUTE.md),
  [toolbox and networks](NETWORKS-TOOLBOX.md), [ST function blocks in FBD](ST-FB-I-FBD.md)
- [Ladder](LADDER.md)
- [SFC](SFC.md)
- [Watch](WATCH-UTVALG.md)
- [Procerion Scope](SCOPE.md)
- [Visual system awareness (LifeEdge)](PROCERION-LIFEEDGE.md)
- [The assistant](ASSISTENT.md)
- [PLCopen XML interchange](PLCOPEN-XML.md)
- [CODESYS import](CODESYS-IMPORT.md)
- [Runtime targets, templates and CNC operation](RUNTIME-TARGET-TEMPLATES.md)
- [CNC simulation over TCP](CNC-SIMULATION-TCP.md)

## Packages

- [Stand-alone packages and app store](PAKKER-OG-APP-STORE.md)
- [Extensions and manual local installation](UTVIDELSER.md)
- [Project templates](../templates/README.md)
