# Arkitektur

English: [ARKITEKTUR.md](ARKITEKTUR.md).

Denne siden beskriver IDE-siden og hvordan den møter runtimene. Hvordan PLS-en
selv deles i prosesser (runtime, script-motor, CNC/motion, HMI-gateway,
edge-gateway), står i [PLS-PROSESSER.md](PLS-PROSESSER.md); selve runtimen i
[PROCERION-RUNTIME.md](PROCERION-RUNTIME.md).

## Prinsipper

- **Ingen leverandørkode i Studio.** Produkter kobles til gjennom utvidelser:
  adaptere, verktøy og innhold. Se [INTEGRASJONER.nb.md](INTEGRASJONER.nb.md).
- **IDE, ST-verktøykjede, transport og runtime er separate komponenter.** Å
  lese verdier fra en enhet gir verken kompilering eller programnedlasting. En
  kompilator som lager ARM-kode gir ikke i seg selv et program som kjører under
  en eksisterende kontrollers scheduler og firmware-ABI.
- **Offline arbeid krever ingen runtime.** Et prosjekt redigeres, sjekkes og
  bygges mot en målprofil; den tilkoblede instansen sjekkes på nytt før deploy.
- **Capabilities avgjør, ikke navn.** Studio viser det en adapter annonserer og
  antar aldri en capability som ikke er annonsert. Funksjoner som ikke støttes,
  skjules eller deaktiveres med forklaring, og samme sjekk håndheves igjen ved
  bygg og deploy.

```mermaid
flowchart TB
    UI[Logic Studio, egui] --> App[Prosjektmodell og tjenester]
    CLI[CLI og CI] --> App
    App --> Lang[ST-språktjeneste]
    App --> Build[Bygg og artefakter]
    App --> Host[Plugin-vert]
    Host --> RA[Runtime-adapter]
    Host --> CA[Compiler-adapter]
    Host --> DA[Enhetsadapter]
    Host --> Tools[Verktøy med eget vindu]
    RA --> PR[Procerion Runtime]
    RA --> OP[OpenPLC]
    CA --> STruC[STruC++ og en C++-kompilator]
    DA --> Dev[Enheter som ikke kjører vårt program]
```

Studio snakker med adaptere over [plugin-API-et](PLUGIN-API.nb.md): JSON-RPC
2.0 over stdio, én prosess per adapter. Disk, nettverk og kompilering skjer
utenfor tegnetråden. Adapteren for Procerion Runtime snakker med runtimens
kontrollport over TLS med de samme JSON-RPC-metodene.

## Teknologivalg

- **GUI:** egui/eframe 0.31.1. Arbeidsflaten er inspirert av Blender (dokkbare
  flater, kontekstegenskaper, lagrede arbeidsflater) og lagt opp som CODESYS;
  ingen Blender-kode eller pikselkopi. Panelene dokkes med egui_dock
  (`crates/studio/src/dock_layout.rs`); oppsett lagres i et eget format
  (delinger og fanegrupper), ikke egui_docks interne tilstand, så lagrede
  oppsett tåler nye versjoner. Innebygde arbeidsflater: Programmering,
  Igangkjøring, Diagnostikk, Enheter.
- **ST-editor:** egen editorflate på egui med språktjeneste
  (`crates/st-language` for lexing, strukturkontroll og forslag, og semantisk
  kontroll gjennom kompilatorens frontend): forslag, hover, signaturhjelp, gå
  til definisjon, referanser, omdøping, strukturkontroll og kodemaler med felt
  å fylle ut.
- **Kompilator:** [STruC++](https://github.com/Autonomy-Logic/STruCpp)
  oversetter ST til C++, som kompileres med Visual C++, g++ eller Zig mot en
  C-ABI (`crates/procerion-runtime/abi/procerion_program.h`). Før STruC++ tar
  en omskriving (`scripts/st-rewrite.mjs`) de IEC 61131-3:2025-formene STruC++
  ikke kan (klasser, navnerom, VAR_CONFIG, SFC i tekst, unioner m.m.) og
  beholder linjenumrene. FBD, LD og SFC genereres til ST. En egen kompilator i
  Rust kan senere erstatte STruC++ bak samme ABI.
- **Prosessisolasjon:** STruC++ er GPL-3.0 med unntak for runtimebiblioteket og
  kjøres som eget verktøy.

## Byggekjede

Prosjektvalidering → sjekk mot målets capabilities → ST generert fra FBD/LD/SFC
og oppsett (alarmer, oppskrifter, datakilder) → omskriving → STruC++ →
C++-kompilator → programpakke (`program.prcpkg`) med symboltabell.

Pakken har det kompilerte programmet og, når de brukes, filer for bussoppsett,
I/O-kilder, KNX-gateway, HMI på PLS-en, PLS-tjenester, svart boks, alarmer,
oppskrifter, symbolkonfigurasjon og datakilder. Runtimen sjekker hele pakken
før den bytter ut programmet som kjører, og beholder det gamle hvis noe er galt.

Siste bygg huskes per prosjektfil og enhet (nøklet på pakkens SHA-256), så
Watch virker uten nytt bygg.

## Online-funksjoner

- **Watch** leser eller abonnerer (`runtime.subscribe`, sekvensnummer uten hull)
  og viser verdier med alder.
- **Force** er en egen privilegert handling med bekreftelse, liste over aktive
  forcinger, varsel ved frakobling og revisjonslogg i `.studio/audit/`.
- **Skop** tar opp i runtimen, synkront med tasken; se [SCOPE.md](SCOPE.md).
- Brytepunkter og steg (DAP) er ikke implementert. Å stoppe en task kan påvirke
  prosessen, så brytepunkter avvises på fysisk I/O med mindre en målprofil har
  en dokumentert policy.

## Runtimen

Runtimen skiller scanen (typet tilstand, tasks, frister) fra I/O-adaptere,
klokke, vakthund og lagring. Scan: les innganger → kjør tasks → skriv utganger.
Ingen ubundet allokering, nettverk eller plugin-kall i den tidskritiske løkka;
en kontrolltråd utenfor løkka tar deploy, diagnostikk og policy. Rusts
minnesikkerhet er ingen garanti for deterministisk tidsbruk eller funksjonell
sikkerhet: WCET, jitter, overskridelser, prioriteter og vakthund måles på målet.
RETAIN lagres atomisk og bare ved endring.
