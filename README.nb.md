# Procerion

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="branding/Procerion-Ladder.svg">
  <img src="branding/Procerion-Ladder-on-light.svg" alt="Procerion" width="520">
</picture>

Procerion er et PLS-programmeringsmiljø skrevet i Rust: en IEC 61131-3-IDE
(**Procerion Logic Studio**) og en egen PLS-runtime (**Procerion Runtime**),
med HMI, skop, feltbussdrivere og verktøy rundt. Målet er å gi fungerende
kontrollere lengre levetid og la ett prosjekt flytte mellom runtimer uten å
bytte verktøy.

Første maskinvaremål for runtimen er WAGO PFC200 (ARMv7 Linux). Runtimen går
også på Windows-, Linux- og macOS-PC-er, og det er slik **Simuler**-knappen i Studio
virker. OpenPLC støttes som alternativ runtime gjennom en egen adapter og
endres aldri.

> **Status: alfa.** Det meste som er beskrevet her virker og er dekket av
> tester, men mye er bare sjekket mot simulerte enheter, ikke i lab ennå.
> Filformater kan fortsatt endres. Ikke bruk det til å styre maskiner der en
> feil kan skade folk eller utstyr.

![Et funksjonsblokkdiagram med online-verdier, Watch og prosjekttreet](screenshots/function_block_diagram.png)

![Startvinduet med prosjektmalene](screenshots/templates.png)

<details>
<summary><b>Flere skjermbilder</b></summary>

Strukturert tekst med online-verdier

![Strukturert tekst](screenshots/structured_text.png)

Ladder

![Ladder](screenshots/ladder_diagram.png)

Sekvensielt funksjonsskjema med det aktive trinnet

![Sekvensielt funksjonsskjema](screenshots/sequential_function_chart.png)

HMI-designeren

![HMI-designeren](screenshots/hmi.png)

Alarmkonfigurasjonen og oppskriftene i malen for hjemmebryggeriet

![Alarmkonfigurasjon](screenshots/alarm_configuration.png)

![Oppskrifter](screenshots/recipes.png)

Enhetsvisningen: en PFC200 med K-bus-modulene og I/O-adressene

![Enhetsvisning](screenshots/device_view.png)

Nettverksvisningen: kontrolleren, en Modbus TCP-kobler og en EtherCAT-kobler

![Nettverksvisning](screenshots/network_view.png)

Runtime-tilkoblingen: versjon, bussdrivere, hjelpeprosesser, brukere og sertifikater

![Runtime-tilkobling](screenshots/runtime.png)

Skopet: et opptak fra PLS-en, og spekteret

![Skop](screenshots/scope.png)

![Skopets spekter](screenshots/scope_fft.png)

Visninger etter fagområde i skopet: menyen, og viserne i et trefasenett

![Menyen med visninger](screenshots/scope_views.png)

![Visere og sekvenskomponenter](screenshots/scope_phasors.png)

</details>

## Innhold

**Logic Studio (IDE-en)**

- Strukturert tekst med språktjeneste (forslag, signaturhjelp, diagnostikk,
  gå til definisjon, omdøping), og editorer for funksjonsblokkdiagram,
  ladder og sekvensielt funksjonsskjema. LD og FBD har hopp, retur, EN/ENO og
  prosjektets funksjonsblokker; SFC har makrotrinn, parallelle grener og reset.
- Objektorientert ST: grensesnitt, metoder, egenskaper, klasser, navnerom, og
  det meste av IEC 61131-3:2025 gjennom en omskriving før kompilering (se
  [samsvar med IEC 61131-3](docs/IEC61131-3.md)).
- Flere tasks (syklisk, hendelse, fritt løpende), hver i egen tråd i
  Procerion Runtime, med valgt busscyklus-task.
- Enhetsvisning i TIA-stil: stasjoner, rack, moduler, faste I/O-adresser,
  «les fra enheten», nettverksvisning.
- Watch og force, trend og **Procerion Scope**: opptak i runtimen, trigger,
  svart boks ved feil og alarmer, regnekanaler, FFT, spektrogram,
  overharmoniske og spenningskvalitet (THD, flimmer), hendelser og notater.
- Visu-designer og HMI: egen viser, nettside levert av HMI-gatewayen på PLS-en,
  kommandoer og settpunkt, alarmer med historikk, oppskrifter, flere språk.
- Alarmkonfigurasjon, oppskrifter, symbolkonfigurasjon, traces, datakilder
  (HTTP og MQTT) – generert inn i PLS-programmet eller programpakken.
- Biblioteker som versjonerte pakker (ST-kilde med manifest), oppgradering på
  stedet; medfølgende biblioteker for regulering, signalbehandling,
  energipriser, WAGO-spesialmoduler med mer.
- Prosjektet er én TOML-fil som kan ligge i Git; en prosjektpakke tar med
  Git-historikken. Prosjekt- og I/O-rapporter som HTML, PDF og CSV.
- Import fra PLCopen XML og CODESYS-prosjekter (via en lokal CODESYS-
  installasjon), eksport til PLCopen XML.
- En kommandolinje, `procerion-cli`, som lager, sjekker, bygger og tester
  prosjekter for skript, CI og agenter ([docs/CLI.md](docs/CLI.md)).
- Innebygd hjelp på engelsk, norsk, tysk og fransk, MCP-servere for hjelpen
  og prosjektet ([docs/MCP.nb.md](docs/MCP.nb.md)): med den ene kan en
  KI-assistent lage, bygge, teste og simulere et helt prosjekt; og en valgfri chat-assistent (Claude eller en lokal
  Ollama-modell).
- Brukergrensesnitt på engelsk, norsk (bokmål), tysk og fransk.

**Procerion Runtime**

- Kjører programmer kompilert fra ST til C++ med
  [STruC++](https://github.com/Autonomy-Logic/STruCpp) mot en C-ABI, så en egen
  Rust-kompilator kan erstatte den senere.
- Sanntidsscan med `SCHED_FIFO`, absolutte frister, jitterstatistikk, vakthund
  som slår av utgangene, RETAIN/PERSISTENT-variabler.
- Kontrollport med JSON-RPC over TLS, bruker- og tjenesteroller, opplasting
  mens programmet kjører, oppdatering av runtimen fra Studio.
- I/O: WAGO K-bus (PFC200), Modbus TCP-koblere, Modbus TCP/RTU-feltenheter,
  BACnet/IP, EtherNet/IP-scanner, EtherCAT og PROFINET (som egne
  driverprosesser), KNXnet/IP-gateway, Modbus TCP-server, statusside.
- Valgfrie tjenester som runtimen starter: HMI-gateway, KNX-gateway,
  datakilder, alarmhistorikk, oppskrifter.

## Last ned

[Siste utgivelse](https://github.com/Procerion/procerion/releases/latest) har:

| Fil | For |
|---|---|
| `procerion-<versjon>-setup.exe` | Windows: installeren; velg runtimer, funksjonsblokkbiblioteker og utvidelser |
| `procerion-<versjon>-windows-x86_64.zip` | Windows, portabel: pakk ut og start `procerion.exe` |
| `procerion-<versjon>-linux-x86_64.tar.gz` | Linux (x86-64, glibc 2.35 eller nyere): pakk ut og start `procerion` |
| `procerion-<versjon>-macos-aarch64.tar.gz` | macOS på Apple Silicon: pakk ut og start `procerion` |
| `procerion-runtime_<versjon>_armhf.ipk` | WAGO PFC200: første installasjon fra det nettbaserte oppsettet (WBM) |
| `procerion-runtime-<versjon>-linux-arm.zip` | WAGO PFC200: oppdateringspakken Studio tilbyr over kontrollporten |

Studio henter kompilatorene (STruC++ og Zig) og sjekker dem ved første bygg, og
på Windows også Node.js når PC-en ikke har det. På Linux og macOS må Node.js 22
eller nyere med npm være installert. Filene er ikke
kodesignert ennå: Windows SmartScreen kan advare, og på macOS kjører du
`xattr -dr com.apple.quarantine <mappe>` én gang når arkivet er åpnet i Safari
eller Finder. Utvidelser og CNC kommer som pakker fra egne utgivelser
([utvidelser](https://github.com/Procerion/procerion-extensions/releases),
[CNC](https://github.com/Procerion/procerion-cnc/releases)), hver zip for
Windows, Linux, macOS og PFC200. `SHA256SUMS` er signert; sjekk den med
`procerion-runtime verify-sums <mappe>`.

## Repoer

| Repo | Innhold |
|---|---|
| [procerion](https://github.com/Procerion/procerion) | Logic Studio, Procerion Runtime, runtimeadaptere, bussdrivere, hjelp, maler (dette) |
| [procerion-libraries](https://github.com/Procerion/procerion-libraries) | ST-bibliotekene; undermodulen `libraries/` her |
| [procerion-extensions](https://github.com/Procerion/procerion-extensions) | PLS-utvidelser: OCPP-sentralsystem, Apple Hjem-bro, Home Assistant |
| [procerion-cnc](https://github.com/Procerion/procerion-cnc) | CNC-motor, CNC-verktøy og operatørpanel |
| [procerion-devices](https://github.com/Procerion/procerion-devices) | enhetskatalogen Studio henter |

Klon med bibliotekene:

```sh
git clone --recursive https://github.com/Procerion/procerion.git
```

## Bygging

Du trenger Rust stable. Studio (`crates/studio`) er et eget workspace med egen
`Cargo.lock`; resten ligger i rot-workspacet.

```sh
# Runtime, adaptere, drivere og bibliotekene i rot-workspacet
cargo test --locked --workspace
cargo build --locked --release -p procerion-runtime

# Logic Studio
cargo run --locked --manifest-path crates/studio/Cargo.toml --release
```

Å bygge PLS-programmer for Procerion Runtime krever Node.js og STruC++
og en C++-kompilator: Zig, for PC-en selv og for krysskompilering til PFC200
(Studio installerer begge ved første bruk: `scripts/install-strucpp.ps1` og
`scripts/install-zig.ps1` på Windows, `scripts/install-toolchain.mjs` på Linux
og macOS), eller g++ når `PROCERION_CXX` peker på den. Runtimen krysskompileres for PFC200 med
`cargo-zigbuild`; se [Procerion Runtime](docs/PROCERION-RUNTIME.md).

HMI-gatewayen bygges uten skrivebordsdelene:

```sh
cargo build --release --manifest-path crates/studio/Cargo.toml \
  --no-default-features --bin procerion-hmi-gateway
```

## Mapper

Se den engelske [README.md](README.md#repository-layout).

## Dokumentasjon

Start med [dokumentindeksen](docs/README.md) og [veikartet](docs/ROADMAP.md) (engelsk). Der begge finnes, er `NAVN.md`
engelsk og `NAVN.nb.md` norsk.

## Bidrag og lisens

Procerion er åpen kildekode, under MIT-lisensen ([LICENSE-MIT](LICENSE-MIT)) eller
Apache License 2.0 ([LICENSE-APACHE](LICENSE-APACHE)), etter eget valg. ST-bibliotekene,
malene og eksemplene er bare under MIT. Du kan bruke Procerion i kommersielle og lukkede
produkter; behold opphavslinjen og lisensteksten. Dine egne PLS-programmer og prosjekter
er dine.

Bygger du et produkt på Procerion, setter vi pris på at du nevner det der brukerne ser
det, for eksempel «Basert på Procerion». En endret versjon må ha et eget navn. Se
[LICENSING.md](LICENSING.md).

Bidrag tas inn under de samme lisensene, uten egen avtale; se
[CONTRIBUTING.md](CONTRIBUTING.md). Eksterne runtimer, kompilatorer, biblioteker og pakker har
egne lisenser. Ingen OpenPLC-runtime eller leverandørprogramvare følger med
Studio, og leverandørheadere kopieres ikke: bindinger mot leverandørbiblioteker
skrives fra offentlig dokumentasjon.

Nye integrasjoner må oppgi modell, firmware, kilder, testdato og reproduserbare
tester før støtte erklæres.

WAGO, Beckhoff, Belimo, Phoenix Contact, Siemens, Weidmüller, CODESYS og de
andre produkt- og protokollnavnene er varemerker som tilhører eierne; EtherCAT®
er et registrert varemerke lisensiert av Beckhoff Automation GmbH, Tyskland.
Procerion har ingen tilknytning til dem og er ikke godkjent av dem. Se
[LICENSING.md](LICENSING.md#trademarks).
