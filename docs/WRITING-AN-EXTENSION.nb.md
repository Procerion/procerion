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
| Måleinstrument for skopet (`scope = "instrument"`) | Leser et instrument; målingene er kanaler ved siden av PLS-ens. | Egen prosess per instrument, mens det er tilkoblet |
| Utvidelse på prosjektet (`scope = "engineering"`) | Leser det åpne prosjektet, får beskjed når det endres, foreslår endringer brukeren tar inn, og leser, kontrollerer og skriver innstillingsfiler for enheter som ikke er PLS-er, for eksempel vern. | Egen prosess, startet av brukeren eller når innstillingene åpnes |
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
2. I Studio: **Utvidelser** → **Fra fil** → **Installer fra en mappe (package.toml) …**, les hva den
   har og bekreft at du stoler på kilden (pakken har programmer).
3. **Installer** kopierer den til pakkemappa di: `Documents/Procerion/Packages` i hjemmemappa,
   eller mappa i `PROCERION_PACKAGES`. **Pakkemappa mi** i samme meny åpner den.
4. Legg til enheten med **Legg til enhet**. Punktene til en enhetsadapter
   vises i Watch; et verktøy ligger under **Verktøy → Åpne i …**.

Installer på nytt for å erstatte den med en ny versjon; lukk vinduene som bruker den først.

## Det siden for utvidelser viser

`store.toml` ved siden av `package.toml` (Studio 0.999.364) forteller den som velger en utvidelse,
hva den er: `category` (scope, plc, engineering, motion, runtime; ellers under Annet), `icon`
(power, step, air, car, phone, house, drawing, mill, plc eller et ikon fra skopvisningene),
`publisher`, `license`, `homepage` (https), `studio` (eldste versjon den virker med) og `summary`,
én setning på høyst 200 tegn, med `[i18n.<språk>] summary`. Den er en egen fil fordi en eldre
Studio avviser ukjente felt i `package.toml`, og kan utelates. Et eksempel står på den engelske siden.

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
(`plc_runtime_client::analysis`, MIT, format 3); stderr er fri til meldinger under utvikling.

- `{"describe":{"format":3,"language":"nb"}}` besvares med `{"description":{…}}`: `inputs` (`id`, `name`,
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

Format 2 (Studio 0.999.359; analyser i format 1 virker fortsatt):

- `plane`: områder, baner og merker med samme skala begge veier, for eksempel R og X; `bare` gir ingen akser. En
  bane med `times_s` setter markør A når den klikkes.
- `lines` kan ha en akse til høyre (`right`), verdien nå etter navnet (`value`), alltid 0 på aksen (`from_zero`)
  og en minste høyde (`least`).
- `values` kan ha knapper (`actions`); neste forespørsel har ID-en til den som ble trykket, i `action`.
- Med `"fresh":true` i beskrivelsen har hver forespørsel også `fresh`: samplingene siden forrige forespørsel, hver
  nøyaktig én gang og i rekkefølge, uansett hva som vises. `restart` betyr et annet opptak eller andre kanaler.

Format 3 (Studio 0.999.361). En eldre Studio avviser en beskrivelse med `format` 3, så en analyse som bare bruker
`field`, `icon`, `hint` og `kind`, som eldre hopper over, kan beholde `format` 2:

- `field` i beskrivelsen (`id` og `name`) er gruppen visningene står i i menyen **+ Visning**; pakker med samme id
  deler gruppe. Brukt til nå: `process-control`, `power-systems` og `hvac`.
- En visning kan ha et `icon` (ett av `plc_runtime_client::analysis::ICONS`) og en `hint`.
- Hver inngang har variabelens IEC-type i `kind`. En `TIME` kommer i nanosekunder.
- `chart`: kurver med en akse hver vei som ikke trenger å være tid, i et gitt område eller tilpasset, lineær eller
  logaritmisk, med områder, kurver (stiplet, prikker, med pil eller etikett) og merker, for eksempel fuktig luft, en
  pumpekurve eller en ventilkarakteristikk. En kurve med `times_s` setter markør A når den klikkes.
- `lines` kan ha `bands` (en toleranse, et tidsrom) og `flags` (et navngitt øyeblikk).

## Et måleinstrument for skopet

Et verktøy med `scope = "instrument"` (Studio 0.999.371, også i en pakke med `kind = "tools"`) snakker
med et instrument, og Studio viser målingene som kanaler i skopet, ved siden av PLS-ens eller alene. Det
har ikke eget vindu; Studio tegner innstillingene. `extensions/instruments` har en simulert luftmåler,
effektanalysator og et multimeter å begynne med, og SCPI og Modbus over nettverk og serieport.

Studio starter én prosess per instrument, og de to skriver ett JSON-objekt per linje
(`plc_runtime_client::instrument`, format 2): `describe` → innstillingene, `connect` → hvem som svarte,
kanalene og hvor ofte det kan måle, `start` → samplinger av seg selv til `stop`. Meldingene står i
[den engelske siden](WRITING-AN-EXTENSION.md#a-measuring-instrument-for-the-scope).

Tidene er verktøyets egen klokke, som bare må gå jevnt; `now_s` er den klokka når meldingen skrives, og ut
fra den finner Studio hvordan den står mot sin egen. Har ikke instrumentet klokke, ta tiden midt mellom
spørsmål og svar og oppgi halve veien som `uncertainty_s`. Kontrakten leser bare: en utvidelse skal ikke
sette utganger eller måleområder brukeren ikke har bedt om i innstillingene.

I Rust: implementer `Instrument` og kall `serve`.

## En utvidelse som arbeider på prosjektet

Et verktøy med `scope = "engineering"` (Studio 0.999.363, også i en pakke med `kind = "tools"`)
arbeider på prosjektet samtidig med brukeren: et annet prosjekteringsverktøy som skal følge
programmet, en generator, eller støtte for enheter som stilles inn i stedet for å programmeres.
Eksemplet er `examples/adapters/example-relay` (MIT) med pakken
`examples/packages/device-settings-example`: et oppdiktet vern med innstillingene i prosjektet og
startverdiene holdt som konstanter i PLS-programmet. Bygg det med
`node examples/packages/device-settings-example/build.mjs`.

Manifestet, meldingene og reglene står i [den engelske siden](WRITING-AN-EXTENSION.md#an-extension-that-works-on-the-project).
Kort fortalt:

- Studio starter programmet, og begge sider skriver ett JSON-objekt per linje over stdin og stdout
  (`plc_runtime_client::engineering`, MIT, format 1).
- Utvidelsen henter prosjektet, leser delene den trenger, og får `changed` innen et sekund når noe
  endres.
- Den endrer ingenting selv, men sender `propose`. Brukeren tar inn eller avviser hver endring, eller
  har valgt «Ta inn forslagene uten å spørre». Valget ligger på maskinen, aldri i prosjektfila.
- Hver endring har hashen til det den ble laget fra. Er delen endret siden, avvises endringen også for
  en utvidelse brukeren stoler på, så brukerens arbeid aldri skrives over.
- Bare prosjektet endres. API-et kan ikke bygge, laste opp eller skrive til en PLS eller enhet, og gir
  ikke fra seg adresser, brukernavn, passord eller sertifikater.
- Med `[[tools.settings]]` leser (`import`), skriver (`export`) og kontrollerer (`check`) utvidelsen en
  innstillingsfil. Studio lagrer innstillingene i prosjektet, tegner siden og kontrollerer områder og
  valg. Studio sender aldri innstillinger til en enhet.

## Del pakken

- Gi folk pakken som en zip med den ene mappa (`org.example.x/package.toml` …) og programfilene for
  operativsystemene du støtter. De installerer den med **Fra fil**.
- Studio kan ikke se hvem som har laget en pakke fra en fil, og ber brukeren stole på kilden til en med
  programmer. Si på nedlastingssiden hvem som har laget pakken og hvordan den kan sjekkes.
- Katalogen på utvidelsessiden har det Procerion publiserer og signerer. Vil du ha utvidelsen din der,
  åpner du en sak i `procerion-extensions`.
- En adapter kjører med brukerens rettigheter. Den er ikke isolert i en
  sandkasse.
- Signaturer fra andre utgivere og tillatelser per pakke er planlagt; se
  [PAKKER-OG-APP-STORE.nb.md](PAKKER-OG-APP-STORE.nb.md).

## Lisens

Pakken din er din, under lisensen du velger, åpen eller lukket. Procerion er under MIT
eller Apache-2.0, etter eget valg, så du kan også kopiere fra adapterne og utvidelsene;
behold opphavslinjen og lisensteksten til det du kopierer. Se «Your own work» i [LICENSING.md](../LICENSING.md).
