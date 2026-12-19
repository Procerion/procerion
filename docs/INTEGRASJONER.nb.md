# Integrasjoner, utvidelser og migrering

English: [INTEGRASJONER.md](INTEGRASJONER.md).

Dette dokumentet bestemmer hvordan produkter fra andre leverandører kobles til
Procerion Logic Studio, og hva ordene utvidelse, adapter, verktøy og innhold
betyr. Målet er å kunne integrere med flest mulig produkter og migrere mellom
dem, uten at Studio må bygges på nytt for hver leverandør.

Plugin-protokollen står i [PLUGIN-API.nb.md](PLUGIN-API.nb.md), installasjon i
[UTVIDELSER.md](UTVIDELSER.md) og pakkeformatet i
[PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md).
En trinnvis veiledning fra eksemplet som virker, til en pakke som kan installeres, står i
[WRITING-AN-EXTENSION.nb.md](WRITING-AN-EXTENSION.nb.md).

## Grunnregel

**Studio inneholder ingen leverandørkode.** Ingen produktnavn, protokoller,
spesialfaner eller `if pakke == …` i Studios kildekode. Alt som er spesielt for
et produkt, ligger i en utvidelse. Studio viser det utvidelsen oppgir, ut fra
manifest og annonserte capabilities, aldri ut fra pakke-ID eller leverandør.

Unntak finnes bare for Studios egne formater (Procerion-prosjekt, PLCopen XML,
ST) og Procerion Runtime som referanseplattform. CODESYS-importen er et
dokumentert unntak til converter-rollen finnes (se under).

## Begreper

| Begrep | Hva det er | Prosess | Eksempel |
|---|---|---|---|
| **Utvidelse** (pakke) | Det som installeres og vises i Utvidelser: én pakke med manifest. Inneholder én eller flere av de tre under. | – | `org.procerion.openplc`, `org.procerion.runtime` |
| **Adapter** (= plugin) | Program uten eget vindu som Studio snakker med over plugin-API-et (JSON-RPC over stdio). Har én eller flere roller. | Egen prosess, startet av Studio | OpenPLC-adapteren, Procerion-adapteren |
| **Verktøy** | Frittstående program med eget vindu. Studio starter det med opplysninger om enheten. | Egen prosess med eget GUI | En leverandørs administrasjonsverktøy |
| **Innhold** | Bare data: enhetsbeskrivelser, biblioteker, maler, HMI-maler, oversettelser. | Ingen kode | Enhetskatalogen, ST-biblioteker |

«Plugin» brukes bare som et annet ord for adapter. «Integrasjon» beskriver hva
en utvidelse gjør for et produkt, ikke en egen teknisk type.

### Adapterroller

| Rolle | Gjør | Status |
|---|---|---|
| `runtime` | Koble til, status, start/stopp, deploy, lese/skrive variabler | Låst i plugin-API v1 |
| `compiler` | Bygge et program for en plattform | Låst i plugin-API v1 |
| `device` | Online mot en enhet som ikke kjører vårt program: punktliste, verdi og kvalitet | Låst i plugin-API v1.12 |
| `converter` | Import og eksport mellom et leverandørformat og det felles formatet | Planlagt |
| `debug` | Feilsøking over DAP | Planlagt |
| `vcs` | Valgfri Git-støtte | Planlagt |

En adapter kan ha flere roller. Studio antar aldri en rolle som ikke er
annonsert.

### Verktøy

Et verktøy er riktig når et produkt trenger et eget brukergrensesnitt som ikke
hører hjemme i Studio: leverandørspesifikk administrasjon, igangkjøring over
USB, firmwareinformasjon og lignende. Verktøyet er et vanlig program som også
kan startes uten Studio.

Studio kjenner bare det manifestet sier. Fra
`examples/packages/integration-example/package.toml`:

```toml
[[tools]]
id = "example-admin"
name = "Example controller"
description = "Settings of the controller."
models = ["example-controller"]
arguments = ["--endpoint", "{endpoint}", "--device", "{device}", "--language", "{language}"]

[tools.executables]
windows = "bin/example-tool.exe"
linux = "bin/example-tool"
```

Kjørbar fil oppgis per operativsystem (`windows`, `linux`, `macos`).
`plc-catalog` (`Tool`, `ToolContext`) leser og kontrollerer feltet; Studio
bruker det i `device_tools.rs`.

- `models` er modell-ID-er i samme pakke; tom liste betyr alle pakkens modeller.
- Pakken avvises hvis et verktøy har ukjent plassholder, ukjent modell, ukjent
  operativsystem, duplisert ID eller mer enn 32 argumenter. Stien må ligge inne
  i pakken.
- Studio viser «Åpne i …» under **Verktøy** for den aktive enheten, og på
  tilkoblingssiden til enheter som ikke kan ha program («Tilkobling og verktøy»
  i prosjekttreet). Knappen er grå med forklaring når programmet ikke er bygget
  for operativsystemet.
- Plassholdere: `{endpoint}` (enhetens adresse), `{device}` (enhetsnavnet i
  prosjektet), `{project}` (prosjektmappen) og `{language}` (`en`, `nb`, `de`,
  `fr`). Andre verdier sendes ikke. Passord og token sendes aldri som argument;
  verktøyet henter dem selv fra miljøvariabler eller nøkkelringen når brukeren
  ber om det.
- Studio starter verktøyet direkte, uten shell, og venter ikke på det.
- Første versjon er enveis: Studio starter verktøyet, verktøyet svarer ikke
  tilbake. Senere kan et verktøy få en JSON-RPC-kanal over stdio, for eksempel
  for å sende en punktliste tilbake til prosjektet.

Verktøy og adapter for samme produkt deler protokollbiblioteket sitt, men er
separate programmer.

### Enhetsadaptere

En `device`-adapter (plugin-API v1.12) lister punktene en enhet viser som
symboler og leser verdi og kvalitet (`good`, `uncertain`, `bad`). Studio gir da
Watch og HMI-gatewayen tilgang til dem som variabler i et program: velg enheten,
«Tilkobling og verktøy», **Koble til**, **Les punktliste**, **Åpne Watch**.
Watch → «Export symbol table …» gir symboltabellen HMI-gatewayen trenger.

### Språk

Studio, verktøy, Visu og HMI-gatewayen bruker samme oversettelsescrate,
`crates/i18n` (`procerion-i18n`). Hvert program har sin egen katalog
(`translations.tsv`: norsk, engelsk, tysk, fransk) og installerer den ved
oppstart. Valgt språk lagres i `.studio/language` og sendes til verktøy med
`--language`. Språkmenyen heter «Language» på alle språk, slik at den alltid
kan finnes.

## Nivåer for et produkt

En utvidelse oppgir hvilke nivåer den dekker. Nivåene kan leveres hver for seg
og i hvilken som helst rekkefølge.

| Nivå | Hva brukeren kan | Byggesten |
|---|---|---|
| 1. Beskrivelse | Legge enheten i prosjektet, se modell, I/O og moduler | Innhold |
| 2. Import og eksport | Åpne og lagre leverandørens prosjekter | `converter` |
| 3. Online | Lese og skrive punkter, se status og alarmer | `device` (eller `runtime`) |
| 4. Administrasjon | Innstillinger, brukere, nettverk, firmwareinformasjon | Verktøy |
| 5. Programmering | Bygge konfigurasjon og program og laste det ned | `compiler` + `runtime` |

| Produkt | 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|
| Procerion Runtime | ✓ | (PLCopen) | ✓ | – | ✓ |
| OpenPLC | ✓ | (PLCopen) | ✓ | – | ✓ |
| CODESYS | – | ✓ import (i Studio i dag) | – | – | – |

## Programmering av leverandørens enheter

Når et produkt får full støtte for konfigurasjon og programmering, skjer det
**i Studio**, på samme måte som for OpenPLC og Procerion Runtime: brukeren
skriver programmet i Studios editorer (ST, FBD, LD, SFC), og en compiler-adapter
bygger det for enheten, med en runtime-adapter for nedlasting. Et verktøy
beholdes for det som ikke er programmering.

Studio er det samme for alle plattformer. Forskjellene ligger i hva hver
compiler støtter: datatyper, blokker, biblioteker og I/O. Compileren melder
dette (`compiler.describe`, planlagt), og Studio markerer det programmet bruker
som plattformen ikke støtter, før bygget starter.

## Migrering

Migrering betyr å flytte et anlegg fra ett produkt til et annet, for eksempel
fra CODESYS til Procerion Runtime.

### Felles format

All migrering går gjennom Studios prosjektmodell, med PLCopen XML
(IEC 61131-10) som utvekslingsformat. Hver `converter` oversetter mellom ett
leverandørformat og det felles formatet, i én eller begge retninger. Da trengs
én converter per leverandør, ikke én for hvert par av leverandører.

```mermaid
flowchart LR
    CODESYS[CODESYS-prosjekt] -->|converter| P[Studio-prosjekt / PLCopen XML]
    Other[Annet leverandørformat] -->|converter| P
    P -->|compiler| PR[Procerion Runtime]
    P -->|compiler| OP[OpenPLC]
    P -->|converter| Out[Eksport til leverandørformat]
```

### Migrering mellom enheter i samme prosjekt

Et prosjekt kan ha flere enheter. Migrering mellom dem er en handling i Studio:

1. Brukeren velger kildeenhet og målenhet.
2. Programmene og deklarasjonene kopieres til målenheten. Siden begge bruker
   Studios editorer, er programkoden den samme; det som skiller, er
   plattformens støtte.
3. Studio sjekker programmet mot målets compiler og lister det som ikke
   støttes: blokker, datatyper, biblioteker, tidsoppløsning.
4. I/O og punkter kobles om fra kildens modell til målets (modul, kanal,
   adresse). Studio foreslår koblinger der kanaltype og navn stemmer, og
   brukeren bekrefter resten.
5. Resultatet er en rapport over hva som ble flyttet, hva som ble endret og hva
   som må gjøres for hånd. Ingenting skrives til noen enhet før brukeren bygger
   og laster ned som vanlig.

Leverandørspesifikke blokker uten motsvar på målet erstattes aldri i det
stille. De vises i rapporten, og der et bibliotek har en kjent erstatning, kan
Studio foreslå den.

## Lisens og opphav

Kode som bygger på analyse av en leverandørs protokoller, ligger i egen
utvidelse med egne biblioteker, ikke i Studio. Da beholder Studio og Procerion
Runtime sin egen lisens uansett hva som gjelder for den enkelte plattformen.
Leverandørens kode, headere og firmware tas aldri inn.

## CODESYS

CODESYS-importen ligger i Studio i dag (`codesys_import.rs`, se
[CODESYS-IMPORT.md](CODESYS-IMPORT.md)). Den flyttes til en `converter`-adapter
når converter-rollen er låst i plugin-API-et.

## Hjelpesider i en utvidelse

En pakke kan levere egne hjelpesider i mappen `help/` ved siden av
`package.toml`, med samme oppsett som den innebygde hjelpen i
`crates/help/content/`:

- `help/<språk>/<ID>.md` for `en`, `nb`, `de` og `fr`. Engelsk bør alltid
  finnes; et språk som mangler, faller tilbake til engelsk.
- `help/examples/<NAVN>.st` for eksempler som sidene viser med
  `{{example NAVN}}`. Et eksempel bygger som det står. `(* @insert *)` …
  `(* @end *)` markerer koden som settes inn ved markøren, `(* @declare *)` …
  `(* @end *)` deklarasjonene den trenger, og en linje `(* @fields T#5S, 12 *)`
  verdiene brukeren fyller ut etterpå: Studio velger den første, Tab hopper til
  neste.

Hver side starter med en front matter-blokk (`title`, `category`, `keys`) og
bruker samme Markdown-utvalg som de innebygde sidene. Kategorien `extensions`
samler sidene under «Utvidelser». Nøkler (`keys`) åpner siden med F1. Lenker til
innebygde sider skrives `[[ID]]`.

Studio leser sidene når pakkelisten endres og viser «Fra utvidelsen …» på dem.
En pakke kan ikke erstatte en innebygd side eller et innebygd eksempel; slike
filer hoppes over og meldes. Høyst 500 filer på inntil 256 kB leses per pakke.
Eksempel: `packages/org.procerion.runtime/help/`.
