# Lage en utvidelse

English: [WRITING-AN-EXTENSION.md](WRITING-AN-EXTENSION.md).

Denne siden er for utviklere som vil at Procerion skal virke med enheten,
runtimen eller verktøyet deres. Den går fra eksemplet som virker, til en pakke
andre kan installere. Referansesidene er [PLUGIN-API.nb.md](PLUGIN-API.nb.md)
(protokollen), [INTEGRASJONER.nb.md](INTEGRASJONER.nb.md) (begreper og nivåer),
[UTVIDELSER.nb.md](UTVIDELSER.nb.md) (hvordan Studio installerer pakker) og
[PAKKER-OG-APP-STORE.nb.md](PAKKER-OG-APP-STORE.nb.md) (manifestet).

## Hva du kan lage

En utvidelse er en **pakke**: en mappe med `package.toml` og filene den nevner.
Studio bygges aldri på nytt, og ingenting lastes inn i Studios prosess.

| Del | Hva den gjør | Kjører |
|---|---|---|
| Enhetsadapter (rollen `device`) | Lister punktene til en enhet som kjører sitt eget program, og leser dem. Studio viser dem i Watch, trender og HMI-gatewayen. | Egen prosess, startet av Studio og HMI-gatewayen |
| Runtime-adapter (rollen `runtime`) | Kobler til en PLS-runtime, starter og stopper den, laster opp program, leser, skriver og forcer variabler. | Egen prosess, startet av Studio |
| Kompilator (rollen `compiler`) | Bygger ST-en Studio lager, til et program for runtimen din. | I runtime-adapterens prosess |
| Verktøy | Et program med eget vindu for innstillinger Studio ikke dekker, startet fra Studio med enhetens adresse. | Egen prosess |
| Analyse for skopet (`scope = "analysis"`) | Regner ut noe fra skopets samplinger; Studio tegner det som paneler i brukerens visninger. | Egen prosess, startet når en visning bruker den |
| Hjelpesider | Sider i Studios hjelp under *Utvidelser*, åpnes med F1 på nøklene sine. | Leses av Studio |
| Bussdriver | Driver en feltbuss for Procerion Runtime på PLS-en. | Egen prosess på PLS-en, se [FELTBUSS-OG-ENHETSPAKKER.nb.md](FELTBUSS-OG-ENHETSPAKKER.nb.md) |
| Tjeneste for PLS-en (`kind = "service"`) | Et program Procerion Runtime kjører ved siden av seg selv på PLS-en, med variablene programmet gir det, for eksempel en integrasjon mot et annet system. | Egen prosess på PLS-en, se under |

Adaptere, kompilatorer og verktøy kan skrives i hvilket som helst språk.
Eksemplene er i Rust fordi plugin-API-ets typer og klient er Rust-crates under
MIT-lisensen.

## Start med eksemplet

Repoet har et komplett eksempel som virker, under MIT-lisensen:

- `examples/adapters/example-device/`: en enhetsadapter for et simulert
  ventilasjonsaggregat (`src/lib.rs`, med kommentarer til hvert steg),
  prosessen Studio starter (`src/main.rs`), et lite verktøy
  (`src/bin/example-tool.rs`) og en test som starter adapteren slik Studio gjør
  (`tests/host.rs`).
- `examples/packages/integration-example/`: pakken rundt: `package.toml`,
  hjelpesider i `help/` og `build.mjs`, som bygger adapteren og verktøyet til
  `bin/`.

Prøv det først:

```sh
cargo test -p example-device-adapter
node examples/packages/integration-example/build.mjs
```

Installer så pakken i Studio (se «Installer og prøv» nedenfor), legg til
enheten *Example controller* med adressen `demo` og åpne Watch.

Slik lager du din egen:

1. Kopier begge mappene ut av repoet.
2. Gi craten og programmene nye navn, og gi pakken en egen ID, for eksempel
   `com.dittfirma.kontroller`. ID-er som starter med `org.procerion`, er for
   Procerion-prosjektet.
3. La plugin-API-avhengigheten peke på Procerion-repoet i stedet for den
   relative stien. Crate-ene ligger ikke på crates.io, så bruk git med en
   versjonstagg:

   ```toml
   [dependencies]
   plc-runtime-client = { git = "https://github.com/<eier>/procerion", tag = "<versjon>" }
   serde_json = "1"
   ```

4. Implementer trekket `Device` i `lib.rs` for protokollen din, og bytt ut
   `Simulated` i `main.rs`. Resten av adapteren (håndtrykk, punktliste,
   identitetssjekk, feil) kan stå som den er.

## Pakken

`package.toml`, schema 1. Feltene Studio sjekker:

```toml
schema_version = 1
id = "com.dittfirma.kontroller"       # bokstaver, sifre, '.', '-' og '_'
name = "Kontrolleren din"
version = "1.0.0"
kind = "integration"                  # "integration" for en enhetsadapter, "runtime" for en runtime-adapter
status = "integration-ready"          # med kind "runtime": "adapter-ready"
libraries = []

[executables]                         # adapteren per operativsystem, inne i pakken
windows = "bin/din-adapter.exe"
linux = "bin/din-adapter"

[[devices]]
id = "kontroller"
name = "Kontroller"
vendor = "Ditt firma"
category = "Byggautomasjon"
version = "1.0"
description = "Hva Studio tilbyr for denne enheten."
support = "engineering-integration"   # med kind "runtime": "control-adapter"
default_endpoint = "192.168.1.10"

[[tools]]                             # valgfritt
id = "admin"
name = "Kontrollerinnstillinger"
models = ["kontroller"]
arguments = ["--endpoint", "{endpoint}", "--device", "{device}", "--language", "{language}"]

[tools.executables]
windows = "bin/ditt-verktoy.exe"
linux = "bin/ditt-verktoy"
```

- Tekster på andre språk står i `[i18n.<kode>]`, `[devices.i18n.<kode>]` og
  `[tools.i18n.<kode>]`; se [UTVIDELSER.nb.md](UTVIDELSER.nb.md).
- En integrasjonspakke kan ikke erklære språk, objekter eller byggekjede:
  enheten har sitt eget program. En runtime-pakke erklærer hva Studios editorer
  kan tilby i `[devices.editor]`, og byggekjeden i `[build]`
  (se [PAKKER-OG-APP-STORE.nb.md](PAKKER-OG-APP-STORE.nb.md)).
- `{endpoint}`, `{device}`, `{project}` og `{language}` er de eneste
  plassholderne i verktøyargumenter. Studio sender aldri passord til et verktøy.
- Et verktøy med vindu kan se ut som den Studio som starter det: miljøvariabelen
  `PROCERION_THEME` (Studio 0.999.356 eller nyere) har fargene i det valgte temaet,
  `light` eller `dark` og så `;navn=#rrggbb` for `toolbar`, `panel`, `editor`, `accent`,
  `muted`, `text`, `border`, `selection`, `error`, `warning`, `success` og `on_accent`.
  Se bort fra navn du ikke kjenner. Det gjelder enhetsverktøy, oppsettverktøy og
  prosjektverktøy.
- Hjelpesider: `help/<språk>/<ID>.md` med `title`, `category: extensions` og
  `keys`; engelsk bør alltid være med. Se «Hjelpesider i en utvidelse» i
  [INTEGRASJONER.nb.md](INTEGRASJONER.nb.md).
- Alt i pakkemappa installeres, så hold kildekode og byggeresultater et annet
  sted. Grenser: 512 filer og 64 MiB.

## Adapteren

Adapteren er en prosess som leser JSON-RPC 2.0-forespørsler på stdin og skriver
svar på stdout, hver melding med `Content-Length: <byte>\r\n\r\n` foran (maks
1 MiB). Studio sender én forespørsel om gangen og venter inntil 20 sekunder på
svaret. Stdout er bare for protokollmeldinger; skriv logg til stderr, og logg
aldri passord eller andre hemmeligheter.

Utvekslingen for en enhetsadapter:

1. `plugin.initialize`: svar med API-versjonen du implementerer, `roles`
   (`["device"]`) og `capabilities`. Meld bare det du har laget; en evne som
   mangler, er false, og Studio kaller bare det du har meldt.
2. `runtime.connect`: brukerens adresse (`endpoint`) og, for enheter med
   pålogging, brukernavn og passord. Svar med en status (`Snapshot`).
3. `device.points`: punktene som symboler (`path`, IEC-`type` og en `address`
   som bare adapteren din forstår) og `program`, en identitet for enhetens
   program. Når programmet endres, endres identiteten, og Studio lister
   punktene på nytt.
4. `runtime.read`: verdiene til symbolene Studio ber om, i samme rekkefølge,
   med `quality` (`good`, `uncertain`, `bad`) når enheten sier noe om den.
5. `runtime.status`: kalles nå og da for å se at enheten fortsatt svarer.

Feil er JSON-RPC-feil med `data.kind` (`unavailable`, `not_connected`,
`identity_mismatch`, `invalid_request`, `unsupported` …). Typen sier om Studio
skal beholde forbindelsen eller koble til på nytt; se «Feil (v1.4)» i
[PLUGIN-API.nb.md](PLUGIN-API.nb.md).

En runtime-adapter bruker samme transport og svarer på flere metoder: start og
stopp, deploy (`runtime.prepare`/`commit`/`operation`), `runtime.write`,
`runtime.subscribe`, og `compiler.build` når den bygger. Studio sjekker
ST-kilden lokalt før bygging, så `[build] toolchain` må være et av navnene
Studio kjenner i dag (`procerion-strucpp`, `openplc-v4`); adapteren din gjør
selve byggingen. Start med metodene i [PLUGIN-API.nb.md](PLUGIN-API.nb.md) og
meld dem én etter én.

### Andre språk

Ingenting i protokollen er knyttet til Rust. Den maskinlesbare kontrakten er
[`plugin-api/v1/plugin-api.schema.json`](plugin-api/v1/plugin-api.schema.json),
med eksempler og negative tilfeller i
[`plugin-api/v1/examples.json`](plugin-api/v1/examples.json). Sjekk meldingene
dine mot skjemaet i egne tester.

## Test

- Enhetstester kaller adapterens `dispatch` direkte (se `src/lib.rs` i
  eksemplet).
- `tests/host.rs` starter den bygde adapteren med `RpcClient`, klienten Studio
  og HMI-gatewayen bruker. Den sjekker håndtrykket, punktlisten, svarene og
  feiltypene slik Studio vil gjøre. Behold en slik test.
- Prøv så pakken i Studio: Watch, trender, en HMI-side med punktene, og hva som
  skjer når enheten forsvinner.

## Installer og prøv

1. Bygg pakken så programfilene er på plass (`build.mjs` i eksemplet).
2. I Studio: **Verktøy → Utvidelser → Bla gjennom …**, velg `package.toml`, les
   forhåndsvisningen og bekreft at du stoler på kilden (pakken har programmer).
3. **Installer pakke** kopierer den til pakkemappa di:
   `Documents/Procerion/Packages` i hjemmemappa, eller mappa i
   `PROCERION_PACKAGES`. **Pakkemappa mi** åpner den.
4. Legg til enheten med **Legg til enhet**. Punktene til en enhetsadapter
   vises i Watch; et verktøy ligger under **Verktøy → Åpne i …**.

For å installere en ny versjon lukker du Studio, sletter pakkens mappe i
pakkemappa og installerer på nytt. Oppdatering fra Studio er planlagt.

## En tjeneste for PLS-en

En pakke med `kind = "service"` og `status = "service-ready"` har med et program for PLS-en
(runtime v0.79.0 eller nyere, plugin-API v1.44). Home Assistant er én:
`packages/org.procerion.homeassistant`, med programmet i `extensions/homeassistant`, og Apple
Hjem en annen: `packages/org.procerion.homekit` med `extensions/homekit`, en HomeKit-bro som lytter
på en egen port og holder paringene i tjenestens datamappe (`--data`).
`[service]` har `program` (filnavnet uten .exe) og `description`. Programmet, bygget for hver
plattform, ligger i `bin/service/<plattform>/` (`linux-arm` for WAGO PFC200, `windows-x86_64`
for runtimen Studio starter med **Simuler**).

En programpakke bruker tjenesten gjennom `services.json` (id, laveste versjon, oppsettet som
JSON, hemmelighetene den får, og variablene den leser og skriver). Før opplasting installerer
Studio utvidelsen når PLS-en mangler den eller har en eldre versjon, og runtimen sjekker at
tjenesten finnes og at variablene er i programmet før den bytter program. Runtimen starter
programmet med `--config`, `--symbols`, `--data`, `--endpoint`, `--username`, `--adapter` og
`--ca`, med påloggingen i `PROCERION_RUNTIME_PASSWORD` og hver hemmelighet i
`PROCERION_SECRET_<NAVN>`; `plc_runtime_client::service` (MIT) leser dem og holder forbindelsen
(`Arguments`, `secret`, `Link`). Påloggingen leser bare tjenestens variabler og skriver (aldri
force) bare dem den skriver. Det tjenesten skriver på stderr, står i runtimens logg. Fra runtime
v0.83.0 logger runtimen tjenestens vellykkede skrivinger som et antall høyst hvert tiende minutt
(feilede straks), så en tjeneste kan skrive måleverdier så ofte de endres.
Fra runtime v0.84.0 tar runtimen også vare på de siste 300 linjene tjenesten skrev på stdout og
stderr, også over omstarter, med egne merknader når den avsluttet: i Studio **Logg …** ved
tjenesten i runtimekortet (rollen Ingeniør; `runtime.services.log` i plugin-API-et). Skriv én
linje for hver ting brukeren kan trenge å følge, for eksempel en enhet som kobler til eller avviser
en kommando.

### Oppsettverktøyet

En tjeneste settes opp i sitt eget vindu, ikke i Studio (Studio 0.999.294 eller nyere). Pakken
oppgir et oppsettverktøy for maskinen Studio kjører på, i `[service.setup]`: `executables` per
operativsystem (`bin/setup/windows-x86_64/…`), `arguments` for vinduet og `build_arguments` for
bygget, med plassholderne `{setup}` (en mappe Studio lager for verktøyet), `{language}` og
`{device}`. **Legg til objekt → Utvidelse på PLS-en …** viser utvidelsene som har et
oppsettverktøy; treraden under PLS-en åpner vinduet igjen.

Studio og verktøyet utveksler hele filer i mappa (`plc_runtime_client::extension_setup`, MIT):
`setup.json` fra Studio (id, enhet, språk og oppsettet prosjektet tar vare på, `null` første
gang), `variables.json` fra Studio (programinstansen, om lista kommer fra et bygg, variablene med
type og kommentar; skrives på nytt når programmet endres) og `result.json` fra verktøyet
(oppsettet, et sammendrag for treet, `ServiceUse` for `services.json`, problemer som stopper
bygget, og merknader). I vinduet skriver verktøyet `result.json` etter hver endring, og Studio tar
det inn i prosjektet; `null` fjerner utvidelsen fra PLS-en. Ved bygg kjører Studio verktøyet én
gang med `build_arguments` og venter på `result.json` (høyst 30 sekunder). Verktøyet lukker seg
når mappa er borte. `extensions/homeassistant-setup` er et fullstendig eksempel.

Et verktøy kan også tilby en kommando på en variabel (Studio 0.999.295): `[service.setup.offer]`
med `label`, valgfri `types` (tom: alle typer) og `[service.setup.offer.i18n]` med teksten per
språk. Studio legger kommandoen i menyen til en variabel i ST-editoren, symbolpanelet og Watch når
PLS-en har Procerion-runtimen, finner variabelen blant programmets (et navn i et program en task
kaller, eller en global variabel), åpner verktøyet (eller bruker det som er åpent) og skriver
`offer.json`: en `seq` som øker for hvert tilbud, og variablene, navngitt som i `variables.json`.
Verktøyet tar hver `seq` én gang, også når fila ligger der ved oppstart, legger til det det kan
eller viser hvor variabelen allerede er, og henter vinduet sitt fram.

## Et verktøy for prosjektet

En pakke med `kind = "tools"` (status `tools-ready`, Studio 0.999.321) har bare verktøy, ingen
enhet, adapter, bygg eller tjeneste. Et verktøy med `scope = "project"` hører til hele prosjektet:
Studio viser det under **Verktøy** i prosjekttreet og lagrer dataene i prosjektfila
(`[information.tools."<pakke>/<verktøy>"]`, prosjektskjema 17). Pakken `org.procerion.cnc` er ett
eksempel: CNC-verktøyet lagrer maskinen og G-kodeprogrammet der. En tjenestepakke kan også ha
prosjektverktøy: `org.procerion.cnc` er en siden CNC-motoren (verktøyet er også motorens oppsettverktøy).

~~~toml
[[tools]]
id = "cnc"
name = "CNC"
scope = "project"
arguments = ["--data", "{data}", "--language", "{language}"]
executables = { windows = "bin/procerion-cnc.exe", linux = "bin/procerion-cnc" }
~~~

`{data}` er en mappe Studio lager til verktøyet (`plc_runtime_client::project_tool`, MIT):

- `data.json`: verktøyets lagrede data, `null` første gang, med prosjektnavnet og språket.
- `result.json`: verktøyet skriver den hel hver gang dataene endres (et JSON-objekt uten
  `null`, høyst 4 MiB, og et sammendrag på én linje til prosjekttreet). Studio lagrer det i
  prosjektet, som blir ulagret.
- `build.json`: prosjektets siste bygg (program-id og variabler), når det finnes.

Verktøyet lukkes når mappa er borte: Studio fjerner den når prosjektet lukkes. Studio leser
aldri dataene selv. En mal kan starte prosjektet med verktøyet: `tools = ["<pakke>/<verktøy>"]`
i template.toml.

## Import fra et verktøy for elektrisk prosjektering

Et verktøy med `scope = "design"` (Studio 0.999.349, også i en pakke med `kind = "tools"`)
leser prosjektfila til et verktøy for elektrisk prosjektering og gir Studio PLS-delen av den.
Pakken `org.procerion.openecraft` gjør det for OpenECraft; et annet ECAD-verktøy trenger bare
sin egen pakke, Studio endres ikke.

~~~toml
[[tools]]
id = "import"
name = "OpenECraft"
scope = "design"
files = ["oec", "oecproj"]
folders = ["oecproj"]
arguments = ["--input", "{input}", "--output", "{output}", "--language", "{language}"]
executables = { windows = "bin/windows-x86_64/procerion-openecraft.exe" }
~~~

`files` er filendelsene som tilbys i **Importer elektrisk prosjektering …**. Studio starter
programmet uten vindu med den valgte fila som `{input}` og venter høyst to minutter.
Programmet bare leser fila og skriver `{output}`, en `Design` som JSON
(`plc_runtime_client::electrical`, MIT, format 1): stasjoner med I/O-kortene i plassrekkefølge,
og per kort bestillingsnummer, merking og kanaler (retning, nummer på kortet, navn,
funksjonstekst). Det avslutter med 0; ved feil skriver det én setning til stderr, som Studio viser.

Studio leter også etter disse filene i prosjektmappa, og kjører programmet igjen når fila er
lagret, for å si fra at PLS-delen er endret (Studio 0.999.351). `folders` (valgfri) nevner dem
av `files` der prosjekteringen er hele mappa fila står i: da teller alle filene der, unntatt
skjulte.

ID-ene er prosjekteringsverktøyets egne og må være de samme fra eksport til eksport: prosjektet
husker hvilken modul og variabel hver av dem ble, og neste import viser bare det som er endret.
Studio regner ut adressene fra modulene; adressen i prosjekteringen vises bare. En `.json`-fil i
dette formatet kan velges uten noen pakke.

## En analyse for skopet

Et verktøy med `scope = "analysis"` (Studio 0.999.357, også i en pakke med `kind = "tools"`) regner ut
noe fra skopets samplinger. Det har ikke eget vindu: Studio starter det, sender samplinger og tegner
svaret i sitt eget tema, som paneler brukeren plasserer i en visning. Pakken `org.procerion.power`
(`extensions/power`) er et eksempel: fasorer, sekvenskomponenter og effektkvalitet.

~~~toml
[[tools]]
id = "power"
name = "Power analysis"
scope = "analysis"
arguments = ["--language", "{language}"]
executables = { windows = "bin/power.exe", linux = "bin/power" }
~~~

Studio skriver ett JSON-objekt per linje til stdin og leser ett per linje fra stdout
(`plc_runtime_client::analysis`, MIT, format 1); stderr er fri til meldinger under utvikling.

- `{"describe":{"format":1,"language":"nb"}}` besvares med `{"description":{…}}`: `inputs` (`id`, `name`,
  `hint`, `required` og `usual_names`, små bokstaver og sifre, som Studio foreslår kanaler ut fra),
  `settings` (`choices`, eller et tall med `range`), `panels` (`id`, `name`) og foreslåtte `views` med
  oppsett av egne paneler og skopets (`scope.time`, `scope.xy`, `scope.fft`, `scope.spectrogram`,
  `scope.channels`, `scope.events`, `scope.compare`, `scope.records`, `scope.sequence`). `max_samples` er det meste analysen vil ha.
- `{"analyse":{"id":7,"language":"nb","settings":{…},"at_s":1.2,"times_s":[…],"inputs":{"u1":{"name":"Main.UL1","values":[…]}}}}`
  besvares med `{"report":{"id":7,"message":"…","panels":{…}}}`, eller `{"error":{"id":7,"text":"…"}}`
  med en setning til brukeren. En manglende verdi er `null`.

Paneltypene er `phasors`, `table`, `bars` (med grenser), `lines`, `values` (store tall med nivå) og
`text`. Farger er numre i skopets palett. Studio sender én forespørsel om gangen; et svar som tar mer enn
15 sekunder, avslutter prosessen. I Rust: implementer `Analysis` og kall `serve`.

## Del pakken

- Gi folk pakkemappa (for eksempel som zip) med programfilene for
  operativsystemene du støtter. De installerer den med **Bla gjennom …**.
- Pakker signeres ikke ennå, og Studio ber brukeren stole på kilden til en
  pakke med programmer. Si på nedlastingssiden hvem som har laget pakken og
  hvordan den kan sjekkes.
- En adapter kjører med brukerens rettigheter. Den er ikke isolert i en
  sandkasse.
- Arkivpakker (`.procerion-package`), signaturer, oppdatering og en pakkebutikk
  er planlagt; se [PAKKER-OG-APP-STORE.nb.md](PAKKER-OG-APP-STORE.nb.md).

## Lisens

Pakken din er din, under lisensen du velger, så lenge den bare snakker med
Procerion gjennom plugin-API-et eller driverkontrakten og bare bruker delene
som er under MIT-lisensen (blant dem `plc-runtime-client`, `procerion-driver`,
`procerion-i18n` og eksemplet). Les Procerion- og OpenPLC-adapterne for å
forstå, ikke for å kopiere fra dem: de er under Sustainable Use License. Se
«Your own extensions» i [LICENSING.md](../LICENSING.md).
