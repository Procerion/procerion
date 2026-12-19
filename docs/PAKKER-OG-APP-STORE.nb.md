# Frittstående pakker og App Store

English: [PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md).

Dette er designet for neste pakkesystem. **Dagens implementasjon** oppdager
lokale `packages/*/package.toml`, leser editor-capabilities og kan starte OpenPLC-
adapteren via JSON-RPC over stdio. Installasjonsarkiv, utvidet manifest, generisk
driver-UI, tillatelseshåndheving og App Store er ikke implementert.

Første manuelle installasjon av schema-1-pakkemapper er nå implementert i Utvidelser, med Browse til package.toml, forhåndsvisning og bakgrunnskopiering. Lageret er prosjektets packages-mappe, med én versjon per ID og uten overskriving. Se [gjeldende veiledning](UTVIDELSER.md). Arkiv-/App Store-design nedenfor er fortsatt framtidig.

## Arkitektur og ansvar

IDE-kjernen eier prosjektfiler, standard editorer, kommandoruting og presentasjon.
En ekstern pakke eier modellprofiler, protokoller, konfigurasjonsmetadata,
bibliotekbeskrivelser og eventuelle compiler-/runtime-/debug-adaptere.
UI-skjema skal være deklarative og validerte; en pakke får ikke automatisk kjøre
vilkårlig GUI-kode i IDE-prosessen.

Adaptere kjører som separate prosesser med en versjonert protokoll. De skal kunne
bygges og testes separat fra IDE-en. Dagens Rust workspace er utviklingsoppsett,
ikke et distribusjonskrav. En publisert SDK/kontrakttestpakke er en M2-oppgave.
Native Rust-dylib-er brukes ikke som offentlig plugin-ABI.

## Én distribusjon for to installasjonsmåter

Foreslått filendelse: `.procerion-package`, et ZIP-arkiv med fast struktur:

```text
package.toml
capabilities.toml
models/*.toml
schemas/*.json
docs/README.md
docs/PROTOKOLLER.md
LICENSE
checksums.sha256
bin/<os>-<arch>/<adapter>
```

Biblioteker, eksempler og symbol-/kanalskjema kan ligge i egne kataloger.
En pakke kan levere flere modeller og roller; den trenger ikke inneholde en runtime.
Dokumentasjon forklarer funksjonene for mennesker. Maskinlesbare metadata, ikke fri
Markdown eller installasjonsskript, bestemmer hva IDE-en kan tilby.

App Store skal levere katalogmetadata og samme arkiv som kan installeres manuelt.
Browse skal fungere uten konto, nettverk eller App Store. Ingen av installasjonsmåtene
skal kopiere kode inn i IDE-kilden eller kreve at GUI-et bygges på nytt.

## Foreslått manifest

Eksemplet nedenfor er **skjema 2-design**, ikke gyldig input til dagens skjema-1-parser:

```toml
schema_version = 2
id = "org.example.lab-driver"
name = "Lab driver"
version = "0.1.0"
publisher = "Example"
license = "MIT"
api_major = 1
api_minor = 0
roles = ["device-driver"]
capabilities_file = "capabilities.toml"
models = ["models/exact-model.toml"]
documentation = "docs/README.md"

[host]
minimum_version = "0.1.0"

[executables]
"windows-x86_64" = "bin/windows-x86_64/adapter.exe"
"linux-x86_64" = "bin/linux-x86_64/adapter"

[[tools]]
id = "lab-admin"
name = "Lab administration"
models = ["exact-model"]
arguments = ["--endpoint", "{endpoint}", "--language", "{language}"]

[tools.executables]
"windows-x86_64" = "bin/windows-x86_64/lab-admin.exe"

[permissions]
network = true
serial = false
filesystem = false
```

`[[tools]]` er frittstående programmer med eget vindu som Studio kan starte for en
enhet; regler for argumenter og plassholdere står i [INTEGRASJONER.md](INTEGRASJONER.md).

Komplette schemas, API-versjonsregler, avhengighetsintervaller og signaturformat
må defineres og kontrakttestes før skjemaet fryses. Dagens executable-valg er bare
per OS; OS/arkitektur i eksemplet er en planlagt utvidelse.

## Capability-modell

En funksjonspost må beskrive ID, rolle, støttestatus, begrunnelse, berørte modeller,
firmwareavgrensning og testgrunnlag. Eksempel på foreslått `capabilities.toml`:

```toml
schema_version = 1

[[features]]
id = "device.identity.read"
role = "device-driver"
status = "planned"
reason = "Ingen labtest ennå"
models = ["exact-model"]
firmware_policy = "explicit-allowlist"
verified_firmware = []
evidence = []

[[features]]
id = "program.deploy"
role = "runtime"
status = "unsupported"
reason = "Ingen programoverføringsadapter"
models = ["exact-model"]
firmware_policy = "explicit-allowlist"
verified_firmware = []
evidence = []
```

Funksjonsnavn deles i editor, device, io, library, compiler, runtime, deploy, debug
og import/export. ST-redigering betyr ikke ST-kompilering. Lesing av prosessverdier
betyr ikke forcing. FBD betyr ikke at alle blokker/typer eller POU-varianter støttes.

Foreslåtte statuser er `unsupported`, `planned`, `implemented`, `fixture-tested`
og `lab-verified`. Ukjent funksjon gir ingen tillatelse. Bare kode som finnes i
verten kan aktiveres. En faktisk tilkobling kan begrense funksjonene ytterligere.
En utviklingsprofil kan tilby implementerte offline-editorfunksjoner uten å hevde
fysisk runtime-støtte. Fixture-status skal vises tydelig og aldri presenteres som labbevis.

Effektivt tilbud er snittet av vertens funksjoner, installert pakke, konkret modell,
firmware, valgt profil, gjeldende tilkobling og brukerens tillatte handlinger.
For runtime-operasjoner må håndtrykk og aktuell tilstand også passe. UI og
kommandoutførelse må kontrollere samme tilbud; en aktiv knapp alene er ikke kontroll.

Dagens `[devices.editor]` har `languages`, `objects`, `fbd_blocks`, `ld_blocks` og
`development_only`. Disse videreføres gjennom en eksplisitt migrering, ikke ved
å endre betydningen av eksisterende manifester i det stille.

### Byggekjede (`[build]`, schema 1)

Studio bestemmer ikke lenger byggestøtte ut fra pakke-ID. En runtime-pakke oppgir
hvilken byggekjede den bruker, og pakkens egen plugin bygger (`compiler.build`, se
`PLUGIN-API.md`):

```toml
[build]
toolchain = "openplc-v4"     # byggekjede pluginen bygger med
runtime_io = ["modbus"]      # runtime-I/O som kjeden kan sette opp i programmet
```

- Feltet er valgfritt. Uten `[build]` kan pakken ikke bygges, og task-oppsett,
  bygg og OpenPLC-programtesten er slått av.
- `toolchain` må være et navn Studio kjenner, fordi Studio sjekker kilden lokalt før
  bygging. Pluginen må i tillegg melde navnet i `capabilities.compile.toolchains`;
  ellers avviser verten bygget.
- `runtime_io = ["modbus"]` kreves for runtime-Modbus i prosjekter og maler.
- Bare `kind = "runtime"` kan ha `[build]`. Navnene er små bokstaver, tall, `.` og `-`.

Dagens eneste byggekjede er `openplc-v4`. OpenPLC-adapteren bygger med STruC++-skriptene
som `scripts/build-openplc.ps1` legger i `bin/toolchain/` ved siden av adapteren. En egen
Procerion-runtime får sin egen kjede i sin egen plugin.

## Installasjonsflyt

1. Åpne **Utvidelser → Installer fra fil …** og velg arkiv via Browse, eller velg i App Store.
2. Les manifest og vis utgiver, versjon, lisens, modeller, plattformer, funksjoner
   og tillatelser før installasjon. Pakken kjøres ikke for å lese denne informasjonen.
3. Kontroller format/API, størrelse, avhengigheter, innholdshasher og signatur-/tillitsstatus.
   Arkivstier må være relative; avvis traversal, lenker som rømmer roten og duplikate stier.
4. Pakk ut til midlertidig område og installer atomisk i brukerens pakkelager.
5. Registrer pakken og oppdater Add Device/palett. Start adapter først ved en
   uttrykkelig handling som tilkobling. Installasjon utløser ingen PLC-kommando.

Arkiv og App Store skal bruke én installasjonsmotor. Avbrutt oppdatering skal la
forrige versjon være brukbar. Ingen pakke får egne installasjonsskript i første versjon.
En separat prosess er ikke i seg selv en OS-sandbox; ressursbegrensninger må beskrives
og håndheves særskilt når produksjonsverten bygges.

## Versjoner, prosjekter og oppdatering

Pakkelageret skal holde flere versjoner side om side, adskilt fra prosjektene.
Prosjektets lesbare låsefil skal feste ID, versjon og SHA-256 for brukt pakke og
avhengigheter. En katalogoppdatering skal ikke endre et eksisterende prosjektvalg.
Manglende eller inkompatibel pakke skal gi offline-visning med forklaring.
Avinstallasjon må vise prosjekt-/avhengighetsbruk; rollback gjenbruker låst versjon.

## Utgiverkrav

Hver pakke leverer README, protokollnotat, nøyaktige modeller/firmware, capabilities,
OS/arkitektur, lisensoversikt, kildereferanser, eksempler og kontrakttester.
Hemmelige nøkler, labpassord og firmware-/verktøyfiler uten distribusjonsgrunnlag
skal ikke følge eksempelpakken. OpenPLC og leverandørverktøy installeres separat.

Se [plugin-API](PLUGIN-API.md) og
[integrasjonsmalen](../integrations/_template/README.md).


## 0.813.0 - Optional LD block capabilities

The optional `ld_blocks` field under `[devices.editor]` separates supported LD timers/counters from FBD editor blocks. For example:

```toml
ld_blocks = ["ton", "tof", "tp", "ctu", "ctd", "ctud"]
```

Omit the field to retain legacy LD timer/counter capability checks against `fbd_blocks`. Supply an explicit list to override that fallback. `ld_blocks = []` denies all currently gated LD timers/counters; it does not disable ordinary contacts/coils or replace language/object permissions. CTUD cannot be inferred from support for CTU and CTD. Advertising CTUD here does not expose it in FBD. Other LD constructs continue to use their existing model/language validation.

The same LD check runs before XML import application and active/task-bound LD build-source generation. Profiles must declare their supported implementation; host/compiler checks do not establish physical runtime, scheduler or restart/retention acceptance. The OpenPLC editor profiles and the offline profile explicitly declare the six supported LD timer/counter kinds. Existing profiles without the field remain readable with their previous fallback semantics.

0.817.0: FBD CTUD krever eksplisitt ctud i editor.fbd_blocks; ld_blocks = [ctud] aktiverer ikke FBD CTUD. Offline-editoren tilbyr blokken. Direkte FBD-programbygg og task-bygg avviser aktive blokker som ikke er oppgitt i fbd_blocks, med blokkens navn i feilen. OpenPLC-profilenes FBD-lister er forelopig uendret; dette trinnet kvalifiserer ikke fysisk CTUD-kjoring der.

0.821.0 legger til editor.fbd_dynamic_timer_pt (liste, standard tom). Eksempel inne i en devices.editor-tabell: fbd_dynamic_timer_pt = ["ton"]. Dette er eksplisitt opt-in til runtime-definert tilkoblet TIME PT for angitt standardtimer. Tilsvarende timer maa ogsa finnes i fbd_blocks. Bare ton/tof/tp godtas som aktive funksjoner; et ukjent navn eller et navn uten basistimer aktiverer ingen PT-inngang. Arves ikke fra ST, LD eller fast timerstotte. Modusen sender PT uendret til timeren en gang per kall, uten fast-nulltidsoverstyring. Offline tilbyr alle tre; eksisterende OpenPLC-profiler er ikke oppgradert automatisk. GUI og direkte/task-bygg kontrollerer denne kapabiliteten; native XML for dynamisk PT er forelopig sperret, mens ST XML er tilgjengelig.

0.822.0: Native dynamisk PT-import krever timerprofilvalg i tillegg til fbd_dynamic_timer_pt. Valg av Verified STruC++ 0.7.0 runtime-defined PT bekrefter brukerens verifiserte kilde-/maaloppforsel; det endrer ikke pluginmanifestet. Eksisterende OpenPLC-profiler er fortsatt uendret. Automatisk profilhash-/artefaktlaasing er ikke implementert.
