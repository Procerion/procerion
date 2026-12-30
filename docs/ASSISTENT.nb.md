# Assistenten i Studio

English: [ASSISTENT.md](ASSISTENT.md). Den engelske siden er den oppdaterte. Fra 0.999.380 arbeider Claude på et
utkast av hele prosjektet med verktøyene fra MCP-serveren, og brukeren tar inn alt som ett forslag; det under om
`check_st`, `build_st` og `propose_st_change` gjelder lokale modeller.

Studio har et chatpanel, «Assistent», som hjelper teknikere gjennom hele prosjektet: planlegging,
enheter og I/O, ST-kode, byggefeil, opplasting og testing. Panelet åpnes med Vis → Assistent eller
Hjelp → Spør assistenten … og kan stå åpent ved siden av editoren i alle faner.

## Tjeneste og modell

- Claude fra Anthropic over Messages-API-et (`POST /v1/messages`, `anthropic-version: 2026-10-21`),
  med rå HTTP fordi det ikke finnes en offisiell Anthropic-SDK for Rust. Klienten er `reqwest`
  (blocking, rustls) i en egen tråd, så grensesnittet aldri venter på nettet.
- Modell: Claude Opus 5.5 (standard), Sonnet 5.5 eller Haiku 5.5, valgt i panelets innstillinger.
  Effort `medium`, adaptiv tenkning (alltid på for disse modellene), strømming, hurtigbuffer for
  systemtekst, verktøy og samtale (`cache_control`), og server-side reserve ved avslag
  (`fallbacks: "default"`, beta `server-side-fallback-2026-07-01`).
- Svaret strømmes (SSE) og vises mens det skrives. Tenkeblokker sendes tilbake uendret.

## Ollama (lokal modell)

Under Innstillinger i panelet velges Tjeneste → «Ollama (lokal modell)». Studio henter modellene fra
Ollama (`/api/tags`) og hvilke som støtter verktøy (`/api/show` → `capabilities`); modeller uten
verktøy vises, men kan ikke velges. Standardadressen er `http://127.0.0.1:11434`. Da forlater
ingenting maskinen, og panelet sier det. Med en annen adresse sier panelet hvor spørsmålene sendes.
Ollama trenger ingen nøkkel.

- Native `/api/chat` med verktøy, strømmet som én JSON-linje per del. Samtalen lagres som før (i
  Messages-formatet) og oversettes for hver forespørsel: systemteksten først, verktøykall som
  `tool_calls`, verktøysvar som `role: "tool"` med `tool_name` (feil som «Error: …»), tenkeblokker
  utelates. Svaret oversettes tilbake, med `tool_use` når modellen kaller verktøy (Ollama melder
  `done_reason: "stop"` også da). Verktøyløkken, forslagene, `check_st` og lagringen er de samme, og
  tjenesten kan byttes midt i en samtale.
- Kontekstvinduet settes til 16 384 tokens (`num_ctx`), fordi Ollamas standard er for liten for
  verktøyene og hjelpesidene. Store modeller kan bruke litt tid på første svar.
- Prøvd mot Ollama 0.40.16 med qwen3:14b: modellen leste Main med `read_source` og svarte riktig
  (testen `real_ollama_reads_main_with_a_tool_and_answers`, `PROCERION_OLLAMA_MODEL`). Prøven viste at
  prosjektoversikten måtte si tydelig at Main kan leses uten enhet; ellers ga modellen opp.

Valgt tjeneste, modeller, Ollama-adresse og bryteren for prosjektlesing lagres i
`.studio/assistant/settings.json` (aldri en nøkkel).

## API-nøkkel

- Leses fra miljøvariabelen `ANTHROPIC_API_KEY`, ellers fra systemets nøkkelring (tjeneste
  «Procerion», konto «assistant|anthropic»). Nøkkelen limes inn i panelets innstillinger og lagres
  bare i nøkkelringen, aldri i prosjektet eller i `.studio`.
- Nøkkelen logges aldri og vises aldri. Feilmeldinger viser bare HTTP-status og tjenestens tekst.
- Nøkkelringen leses bare når innstillingene åpnes eller en melding sendes.

## Verktøy

| Verktøy | Hva |
|---|---|
| `search_help`, `read_help_page`, `get_example`, `list_help_topics` | Hjelpen, samme kode som `procerion-mcp` |
| `get_project_overview` | Enheter (modell, lokale moduler, koblere) og objekter per enhet; GVL-er med antall globale variabler |
| `read_source` | Main eller et objekt; FBD oversatt til ST slik Studio bygger det, Ladder som JSON. For Main følger de globale variablene fra enhetens GVL-er etter kilden (uten kommentarer, høyst 400), slik at I/O-variabler fra Enhetsvisning er kjent |
| `get_messages` | Feil og advarsler fra ST-kontroll og bygg, og de siste statusmeldingene |
| `get_watch_values` | Tilkoblingen til runtimen, de siste Watch-verdiene (variablene valgt i Watch) med alder, og forcede variabler; bare lesing |
| `list_templates`, `read_template` | Malene fra startsiden og eksempelprogrammene, samme kode som `procerion-mcp` |
| `find_symbol` | Hvor et navn er deklarert og brukt på den aktive enheten (Main, ST-objekter med GVL-er, deklarasjonene i FBD/Ladder), deklarasjonen først med kommentaren som sier hvilken modul den hører til; uten treff lignende navn |
| `check_st` | Kontrollerer en kandidat for Main eller et ST-objekt på den aktive enheten: lokal strukturkontroll og Kontroller ST med de andre objektene, uten å endre prosjektet |
| `build_st` | Prøvebygg med den ekte kompilatoren og byggekjeden for kontrolleren (som Bygg: task, I/O, KNX, mål), av en kandidat eller prosjektet slik det står i Studio; ingenting beholdes eller lastes opp |
| `propose_st_change` | Ny komplett kilde for Main eller et ST-objekt, som forslag |

Prosjektverktøyene kan slås av med «La assistenten lese prosjektet og meldingene»; da ser
assistenten bare hjelpen og det brukeren skriver. Ingen verktøy leser PLS-profiler, passord eller
nøkkelringen.

## Kontroll før forslag

Systemteksten ber assistenten kjøre `check_st` med hele kilden og rette det som meldes, før den
lager et forslag. Kontrollen bygger samme pakke som Kontroller ST, med kandidaten i stedet for den
gjeldende kilden, og setter Studios tilstand tilbake med en gang. Analysen går i assistentens egen
analysetjeneste, så brukerens resultater fra Kontroller ST ikke endres. Samtalen venter på svaret
(høyst 90 s, «Stopp» avbryter); én kontroll om gangen per svar.

## Prøvebygg (0.999.67)

Etter `check_st` ber systemteksten assistenten kjøre `build_st` med samme kilde, før forslaget. Bygget
lages som Bygg ville gjort (`configured_build_source` med kandidaten midlertidig på plass, og
`RuntimePanel::trial_build` med kompilator, byggekjede, mål, task, runtime-I/O, KNX og koblere), men i
en egen tråd og egen byggemappe under `.studio/editor-builds`. Resultatet beholdes ikke: brukerens
siste bygg, Watch og opplasting er som før, og ingenting sendes til kontrolleren. Assistenten får
«succeeded» med antall variabler og kompilatorens advarsler, eller kompilatorens feil. Samtalen venter
inntil 5 minutter; én `check_st` eller `build_st` om gangen. Uten kilde bygges prosjektet slik det er,
for spørsmålet «hvorfor bygger det ikke?».

## Forslag i stedet for endringer

Et forslag vises i panelet med sammendrag og en linjevis sammenligning. «Bruk endringen» setter det
inn gjennom editoren (ett angresteg); «Avvis» forkaster det. Er kilden endret siden forslaget, settes
det ikke inn. Assistenten får vite utfallet med neste melding. Den kan ikke lagre, bygge, laste opp,
force eller starte og stoppe kontrolleren, og FBD og Ladder er bare lesing.

## Samtalen huskes

Samtalen lagres per prosjektfil i `.studio/assistant/` (filnavnet er en SHA-256 av prosjektstien),
etter hvert svar og når et forslag brukes eller avvises, aldri mens assistenten arbeider. Den lastes
når prosjektet åpnes, og panelet sier at samtalen fortsetter fra forrige økt. «Lagre som» tar
samtalen med til den nye filen; et annet prosjekt får sin egen. Et ulagret prosjekt lagres ikke.
«Ny samtale» sletter den lagrede samtalen. Filen inneholder spørsmålene, svarene og det assistenten
leste, aldri API-nøkkelen. En ødelagt eller for stor fil (over 16 MiB) leses ikke.

## Grenser

- Høyst 25 API-kall per brukermelding; da stopper panelet og ber brukeren skrive «fortsett».
- Et verktøysvar er høyst 60 000 tegn; et svar fra tjenesten høyst 8 MiB.
- «Stopp» avbryter lesingen; «Ny samtale» tømmer samtalen.

## Testet

`assistant_api`-testene (strømmeparseren med tenkning, tekst og verktøykall, ufullstendig JSON,
forespørselen og feilmeldinger) og `assistant`-testene (verktøyene mot et prosjekt, forslag satt inn
gjennom editoren, utdatert forslag, linjediff, og hele løkken mot en lokal testserver: spørsmål,
verktøykall, verktøysvar tilbake og svaret i panelet, også `check_st` som venter på kontrollen, og
`build_st` som venter på prøvebygget eller sier fra uten runtime-pakke).
`the_assistants_trial_build_uses_the_real_compiler_and_changes_nothing` (workflow_tests, ignored)
prøvebygger en mal med STruC++ og C++-kompilatoren: prosjektet bygger, et ødelagt forslag gir
kompilatorens feil, og prosjektet og brukerens bygg er uendret.
`real_check_st_finds_an_undeclared_variable_in_a_candidate` kjører den ekte Kontroller ST
(`PROCERION_TEST_ROOT`, ignored som standard). Ikke testet mot den ekte Claude-tjenesten.

## Gjenstår

Bygg som verktøy.
