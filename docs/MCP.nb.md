# MCP-servere

English: [MCP.md](MCP.md).

Det er to, med samme hjelp og maler:

| Server | Leser | Skriver |
|---|---|---|
| `procerion-cli mcp <prosjekt>` | hjelpen, malene og ett prosjekt | det prosjektet, med Studios egen kode |
| `procerion-mcp` | hjelpen og malene, og et lagret prosjekt med `--project` | ingenting |

## Serveren som kan skrive

Med `procerion-cli mcp` (fra Studio 0.999.377) kan en assistent lage et helt prosjekt: programmer i ST, FBD,
Ladder og SFC, tasks, biblioteker, alarmer, HMI, oppskrifter, datakilder, traces, skopvisninger og tester, og så
sjekke, bygge og teste det. Prosjektfila trenger ikke finnes fra før.

    { "mcpServers": { "procerion": { "command": "C:\\Procerion\\procerion-cli.exe",
        "args": ["mcp", "C:\\Prosjekter\\Anlegg.procerion"] } } }

For Claude Code: `claude mcp add procerion -- C:\Procerion\procerion-cli.exe mcp C:\Prosjekter\Anlegg.procerion`.

Fra 0.999.378 kan assistenten også kjøre hele programmet på PC-en med `simulate`: timer med prosess tar sekunder, verdier
skrives på gitte tidspunkter, og opptaket leses tilbake, også gjennom skopets egne analyser av strøm, regulering og
ventilasjon. Du åpner det samme opptaket i skopet.

Verktøyene står i [MCP.md](MCP.md). Hva serveren får gjøre:

- Den endrer bare prosjektfila den ble startet med (forrige versjon beholdes som `.bak`), og skriver ellers bare i
  mappene `exports` og `diagrams` ved siden av.
- Den snakker ikke med en PLS: tilkobling, opplasting, start og force gjør du i Studio.
- Den har ingen passord, token eller nøkler. Et oppsett kan navngi en hemmelighet, og du skriver den inn i Studio.
- C++ i programmet (`{external …}`) avvises, fordi `run_tests` og `simulate` kjører programmet på denne PC-en.
- I/O-moduler, koblere og KNX leses, men skrives ikke.

Er prosjektet åpent i Studio, merker Studio at fila er endret og spør om den skal lastes, eller om du beholder din
egen. Lagre en versjon i Studio før assistenten begynner, så kan hele arbeidet sammenlignes og tas tilbake.

## `procerion-mcp`, som bare leser

`procerion-mcp` er Procerions server for Model Context Protocol (MCP), egen prosess.
Den lar en KI-assistent forklare med samme tekst og eksempler som hjelpen i Studio.

## Første del: hjelpen

Uten valg leser serveren bare den innebygde hjelpen (`procerion-help`): ingen prosjektfil, ingen
nettverk og ingen passord eller token. Den kan ikke endre noe.

Verktøy:

- `search_help` (`query`, `language`): sider der tittel, nøkler eller tekst inneholder alle ordene.
- `read_help_page` (`id`, `language`): hele siden som Markdown. Tar side-id (`TIMERS`) eller et
  nøkkelord siden forklarer (`TON`, `FUNCTION_BLOCK`, `INT_TO_REAL`). Lenker blir «tittel (page ID)»,
  og eksemplene står som komplette programmer.
- `get_example` (`name`): hele programmet, koden Studio setter inn ved markøren, deklarasjonene den
  trenger og feltene som skal fylles ut.
- `list_help_topics` (`language`): alle sider per kategori og navnene på eksemplene.

`language` er `en` (standard), `nb`, `de` eller `fr`. Ressurser: `procerion-help://<språk>/<ID>`
(Markdown) og `procerion-help://examples/<NAVN>` (ST). Verktøyene er merket `readOnlyHint`.

## Malene og eksempelprogrammene (0.3.0)

Malene fra startsiden (`templates/*`: `template.toml`, README og ST-kildene) og eksempelprogrammene
(`examples/st/*.st` og Blink) er bygd inn i serveren, uten filer ved siden av programmet. Alltid
tilgjengelig, også uten prosjekt:

- `list_templates`: malene i startsidens rekkefølge med navn, id, kategori, hva de er til og hvilke
  kontrollere de tilbyr, og eksempelprogrammene med første kommentarlinje.
- `read_template` (`name`): én mal (navn, id eller mappe, for eksempel `HVAC`,
  `org.procerion.hvac-starter`, `04-hvac`) med valg (kontrollere, biblioteker), README og alle
  ST-kildene, Main først; eller ett eksempelprogram. Kildene bygger med Studios kompilator.

Assistenten i Studio får de samme verktøyene (`help_tools`/`call_help_tool`).

## Andre del: prosjektet (0.2.0)

Med `--project <fil>` leser serveren også en Procerion-prosjektfil (`.procerion`). Filen leses på
nytt ved hvert kall, så assistenten ser det Studio sist lagret; endringer som ikke er lagret, er ikke
med. Filen leses som TOML, ikke gjennom Studios modell, og alle skjemaversjoner godtas. Serveren
skriver aldri til filen.

Verktøy (bare når et prosjekt er gitt):

- `project_overview`: navn, kunde, revisjon, enheter (modell, task-intervall, koblere og moduler,
  lokal K-bus, KNX), alle objekter med type, språk og enhet, og visualiseringene.
- `read_object` (`name`, valgfri `device`): ST-kilden som skrevet, eller for FBD og Ladder
  deklarasjonene og nettverkene/trinnene som JSON. Finnes navnet på flere enheter (for eksempel Main),
  må enheten oppgis.
- `list_io`: koblere og moduler per spor, lokal K-bus, KNX-oppsett og runtime-I/O per enhet, og alle
  variabler med adresse (`AT %I…`, `%Q…`, `%M…`) med objektet de står i.
- `find_symbol` (`name`): hver linje der navnet står som helt ord (uavhengig av store og små
  bokstaver), som objekt:linje, og FBD- og Ladder-objektene som nevner det.

**Hemmeligheter:** tilkoblingsprofilene (`connection`: endpoint, brukernavn, sertifikat) leses aldri
ut, og nøkler som ser ut som hemmeligheter (passord, token, secret, credential, pem, private, `*_key`,
user) fjernes fra alt som vises. Er filen ugyldig, sier feilen bare linjenummeret, ikke innholdet.
Svar over 200 KiB kuttes; filer over 64 MiB avvises.

## Protokoll

JSON-RPC 2.0 over stdin/stdout, én melding per linje (MCP stdio). Protokollversjon 2025-06-18,
2025-03-26 eller 2024-11-05 etter hva klienten ber om. En linje over 1 MiB avvises med en feil og
hoppes over uten å bli lest inn i minnet.

## Oppsett i en assistent

```json
{ "mcpServers": { "procerion": { "command": "C:\\Procerion\\procerion-mcp.exe",
    "args": ["--project", "C:\\Prosjekter\\Anlegg.procerion"] } } }
```

Uten `args` får assistenten bare hjelpen.

## Testet

`crates/mcp/tests/protocol.rs`: initialisering og versjonsvalg, verktøyene og ressursene mot det
faktiske hjelpeinnholdet, feil (ukjent metode, ukjent verktøy, ugyldig JSON, ukjent språk, URI-er
utenfor hjelpen) og programmet over stdio. Prosjektet: et testprosjekt med to enheter, GVL med
adresser, FBD-program og tilkoblinger fulle av hemmeligheter; alle fire verktøyene, at ingen
hemmelighet havner i svarene, at filen leses på nytt, ugyldig og manglende fil, og `--project` over
stdio.

## Neste deler (ROADMAP)

Byggeloggen og det ulagrede innholdet i Studio, sjekk og bygg av ST, og Watch-verdier fra simulator
eller runtime. Bilder av HMI-et og diagrammene, og skriving av I/O-moduler, koblere og KNX. Skriving til en ekte PLS holdes utenfor.
