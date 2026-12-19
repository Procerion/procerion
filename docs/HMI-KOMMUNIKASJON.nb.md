# Kommunikasjon mellom PLS og HMI · beslutning og protokoll v1

English: [HMI-KOMMUNIKASJON.md](HMI-KOMMUNIKASJON.md).

Status: besluttet 15.11.2026. Første prototype finnes i GUI v0.962.0. Fra v0.963.0 leser gatewayen gjennom det generiske plugin-API-et (`runtime.read`, se `PLUGIN-API.md`). Fra v0.970.0 abonnerer gatewayen med `runtime.subscribe` når runtimen støtter det. Fra v0.974.0 kan én gateway servere alle visualiseringene i et prosjekt, og ett HMI per instans av en sone-mal (`--project`). Fra v0.975.0 kan gatewayen også levere designet, slik at et native panel bare trenger adressen.

Procerion skal kunne kjøre samme Visu-design som native visu (egui), web visu (nettleser) og Android-visu. Dette dokumentet beskriver hvordan alle tre snakker med PLS-en, hvem som eier alarmtilstanden, og hva som gjenstår før løsningen kan brukes i drift.

## Beslutninger

| Spørsmål | Beslutning |
|---|---|
| Protokoll mellom HMI og PLS-side | Egen **Procerion HMI-gateway** med WebSocket og JSON. OPC UA og Modbus-server kan legges til senere som ekstra utganger fra gatewayen, for tredjeparts SCADA. |
| Eier av alarmtilstanden | **PLS-en eier logikken** (`Foundation.FB_ALARM`, med kvittering som inngang). **Gatewayen** setter tidsstempler, fører alarmjournal og deler én felles tilstand med alle HMI-er. |
| Android | Web-visuen pakkes som app (PWA eller WebView), slik at web og Android har én felles kodebase. |
| Hvor gatewayen kjører | **Alltid som egen prosess**, også når Procerion får egen runtime. HMI-trafikk, mange klienter eller en klient som henger, skal aldri kunne låse eller forsinke runtimen. Gatewayen skal også snakke med CNC-motoren, så den hører ikke hjemme inne i én av dem. |
| Hvordan gatewayen leser PLS-en | Gjennom en **runtime-plugin** med plugin-API v1.1 (`runtime.read`), ikke med leverandørspesifikke kall. OpenPLC er første plugin; egen runtime og andre PLS-er kobles til med sin egen plugin uten endringer i gatewayen. |

### Hvorfor egen prosess

- **Runtimen er sanntid, HMI er det ikke.** Runtimen må holde syklustiden uansett hvor mange paneler som er tilkoblet. I egen prosess kan gatewayen få lavere prioritet, egne minnegrenser og krasje uten å påvirke styringen.
- **Flere kilder.** Gatewayen skal samle verdier fra PLS-runtime, CNC-motor og asynkrone tjenester på PLS-en. Hver kilde er en egen plugin-prosess som gatewayen leser fra.
- **Kostnaden er lav.** Lesing går over lokal stdio eller loopback. Gatewayen abonnerer på verdiene med fast samplingsintervall (standard 500 ms), eller poller med samme intervall når runtimen ikke støtter abonnement. Runtimen svarer på korte, avgrensede kall og venter aldri på en HMI.
- **Lesing må ikke blokkere scan.** En egen runtime skal betjene `runtime.read` fra et øyeblikksbilde som tas mellom to scan, ikke ved å låse prosessbildet mens svaret sendes.

### Hvorfor ikke OPC UA, MQTT eller Modbus direkte

- **OPC UA:** Nettlesere kan ikke snakke OPC UA, så web og Android ville uansett trengt en gateway. Rust-støtten for Alarms & Conditions er umoden.
- **MQTT:** Krever en egen broker. Skriving og kvittering passer dårlig med publish/subscribe.
- **Modbus TCP:** Har ikke tekst, tidsstempler eller hendelser. Det er bare aktuelt som utgang mot andre leverandørers HMI-er.
- **WebSocket:** Fungerer likt i nettleser, Android og Rust. Gatewayen bruker Procerions runtime-plugins. Klientene trenger ikke vite hvilken PLS som står bak.

## Arkitektur

```
 PLS-runtime                 Runtime-plugin        PLS-maskin                     Operatørpaneler
┌──────────────────┐ leverandør- ┌────────────┐ stdio ┌────────────────────────┐ WS ┌─────────────────┐
│ OpenPLC v4 /     │ protokoll   │ procerion- │ JSON- │ procerion-hmi-gateway  │◄──►│ procerion-visu  │
│ egen runtime     │◄───────────►│ openplc …  │ RPC   │  · poller kildene      │    │ (native)        │
│ FB_ALARM ...     │             └────────────┘◄─────►│  · sender endringer    │◄──►│ Web-visu (HTML) │
└──────────────────┘                                  │  · eier alarmtilstand  │    │                 │
 CNC-motor (planlagt) ◄──── egen plugin ─────────────►│  · alarmjournal (JSONL)│◄──►│ Android (PWA)   │
                                                      └────────────────────────┘    └─────────────────┘
```

- **Kilde.** Gatewayen starter runtime-pluginen som egen prosess. Melder runtimen `variables.subscribe` og symbolene er innenfor `max_symbols`, abonnerer gatewayen med `runtime.subscribe`. Hver oppdatering vekker gatewayen med en gang, så endringer når HMI-ene uten å vente på neste intervall. Ellers leser gatewayen med `runtime.read` hvert intervall. Avsluttes abonnementet med feil, for eksempel fordi et annet program er lastet opp, viser gatewayen feilen og prøver igjen etter tidligst ett sekund. Pluginen velges ut fra symboltabellen (se under). For OpenPLC leser `procerion-openplc` debug-protokollen over WSS, 64 variabler per debug-forespørsel. Når det skal testes uten PLS, kan gatewayen lese en øyeblikksbildefil med signalverdier i samme format som Visu-spilleren bruker.
- **Hvilke signaler som publiseres.** Bare stier som designet binder til, altså widget-bindinger og tabell- og alarmrader. Alle andre signaler i PLS-en holdes utenfor.
- **Flere HMI-er.** Med `--project` leser gatewayen prosjektfilen fra Logic Studio. Hver visualisering blir ett HMI, og en sone-mal blir ett HMI per instans med `{parameter}` erstattet. HMI-ene identifiseres med HMI-id-en fra Studio, for eksempel `resepsjon` eller `sone-2`. Gatewayen leser unionen av alle signalene én gang (ett abonnement mot runtimen). Hver klient får bare verdiene og alarmene til sitt eget HMI. En alarm som vises på flere HMI-er, for eksempel både i resepsjonen og i sonen, har én felles tilstand. Kvittering gjelder alarmene i HMI-et som kvitterer. Opptil 64 klienter samtidig.
- **Symboltabell.** Studio eksporterer symbolene for et bygg med **Watch → Export symbol table …** (`symbols.json`: runtime-ID, programidentitet og symboler med opake adresser, se `PLUGIN-API.md`). Tabellen må eksporteres på nytt etter hver endring i programmet. Pluginen avviser lesing hvis programidentiteten ikke samsvarer.

## Protokoll v1

Rammen er JSON-tekstmeldinger over WebSocket, med maks 256 KiB per melding. Hver melding har feltet `type`. Ukjente felter og meldingstyper avvises. Standardporten er 8790.

### Klient til gateway

| Melding | Betydning |
|---|---|
| `{"type":"hello","protocol":1,"client":"procerion-visu 0.962.0","token":"…","hmi":"sone-2","design":true}` | Må være første melding og komme innen 5 s. `token` kreves når gatewayen er satt opp med en token. `hmi` (fra v0.974.0) velger HMI-et. Klientene tar id-en fra stien i adressen, `ws://plc:8790/sone-2`. Feltet kan utelates når gatewayen bare serverer ett HMI. Ellers, eller ved ukjent id, svarer gatewayen med `error` og en liste over HMI-ene. `design:true` (fra v0.975.0) ber gatewayen sende HMI-ets design etter `welcome`. Eldre gatewayer avviser feltet. |
| `{"type":"acknowledge"}` | Kvitterer alle ukvitterte alarmer i klientens HMI. PLS-ens egne alarmer (rader merket `plc`) kvitteres ved at gatewayen skriver TRUE til `_Ack`; kan den ikke det (gatewayen bare leser, PLS-en er ikke nådd, eller runtimen avviser skrivingen), får klienten `command_result` med `id` 0, `ok:false` og årsaken (fra 0.999.203). Lykkes skrivingen, kommer ikke noe svar: alarmlisten viser PLS-ens tilstand. |
| `{"type":"history","after":12}` | PLS-ens alarmhistorikk (fra 0.999.199) for alarmene HMI-et viser (rader merket `plc` i alarmlistene). `after` er siste `seq` klienten har, 0 gir det gatewayen har (høyst 500). Svaret er `history`, og etter det får klienten hver nye hendelse. En eldre gateway lukker forbindelsen ved en ukjent melding, så klientene sender den bare når versjonen i `welcome.server` er 0.999.199 eller nyere. |
| `{"type":"life"}` | Livstegn for kanten rundt HMI-et (LifeEdge, fra 0.999.248). Etter denne meldingen sender gatewayen `life` til klienten hvert 250. ms. Klientene sender den bare når `welcome.server` er 0.999.248 eller nyere, for en eldre gateway lukker forbindelsen ved en ukjent melding. |
| `{"type":"login","name":"ola","password":"…"}` | Logger en operatør inn på denne forbindelsen med en bruker i runtimen (fra 0.999.273, bare når designet har `login`). Gatewayen sjekker navn og passord hos runtimen (`runtime.users.verify`) og svarer med `session`. Fem feil på rad gjør at forbindelsen venter 30 s, og etter 20 feil på ett minutt venter hele gatewayen. Klientene sender den bare når `welcome.server` er 0.999.273 eller nyere. |
| `{"type":"logout"}` | Logger operatøren ut; svaret er `session` uten bruker. |
| `{"type":"pin","pin":"…"}` | Logger inn en operatør med bare PIN-kode (fra 0.999.274, bare når designets `login` har `pin`). Gatewayen sjekker den med runtimen (`runtime.users.verify` med `pin`, runtime v0.76.0) og svarer med `session` som for `login`. En feil PIN-kode teller som en feil pålogging. |
| `{"type":"active"}` | Operatøren rørte panelet: påloggingen varer fra nå (fra 0.999.274). Klientene sender den høyst hvert 20. sekund mens noen er logget inn. Ingen svar. |
| `{"type":"command","id":7,"path":"Main.Pump","action":"toggle"}` | Kommandoknapp (fra 0.999.41). `action` er `set`, `reset`, `toggle`, `press`, `release`, `value` (da med `"value":"21.5"`) eller `input` (fra 0.999.42: en verdi operatøren skrev for en Numeric med operatørinndata, godtatt bare som tall innenfor designets min/maks og, fra 0.999.52, med designets tillatte tegn). En inndata merket som passord/PIN publiseres aldri i `values`, og journalen og svaret viser `****` i stedet for verdien. Gatewayen skriver bare det HMI-ets design erklærer for stien: samme type, og for `value` samme verdi som i designet. `toggle` skriver det motsatte av siste leste verdi. Svaret er `command_result` med samme `id`. |

### Gateway til klient

| Melding | Betydning |
|---|---|
| `{"type":"welcome","protocol":1,"server":"…","source":"org.procerion.openplc https://…","writes":true}` | Svar på `hello`. Når gatewayen serverer flere HMI-er, slutter `source` med ` · <HMI-navn>`. `writes:true` (fra 0.999.41, bare når gatewayen kjører med `--allow-writes`) betyr at kommandoknappene skriver. |
| `{"type":"command_result","id":7,"ok":true,"message":"Main.Pump := TRUE"}` | Utfallet av en `command`. Ved `ok:false` forklarer `message` hvorfor (skrivebeskyttet gateway, ikke erklært i designet, PLS utilgjengelig, feil fra runtimen). `id` 0 er en kvittering av PLS-alarmer som ikke gikk gjennom (fra 0.999.203); eldre klienter viser den som en mislykket kommando. |
| `{"type":"status","online":true,"message":"Connected"}` | Om gatewayen når PLS-kilden. Sendes når tilstanden eller teksten endrer seg. Ved abonnement er teksten `Connected (subscription, 500 ms)`, og `Connected (subscription, 500 ms; 3 samples missed)` når runtimen ikke rakk alle samplingene, slik at korte pulser kan mangle. Teksten er beregnet på visning, ikke tolkning. |
| `{"type":"values","full":true,"values":{"Tank.Level":"63.0","PV.History":[1,3,2]}}` | `full:true` er hele bildet. Deretter kommer `full:false` med bare endringer. `null` betyr at signalet ikke lenger er tilgjengelig. |
| `{"type":"alarms","alarms":[{"binding":"Tank.High","label":"Tank high","severity":"high","since":"14:27:18","status":"active"}]}` | Hele alarmlisten. Sendes ved hver endring. |
| `{"type":"design","index":0,"count":3,"text":"{\"canvas\":…"}` | Bare til en klient som sendte `design:true`, rett etter `welcome`. Designet er JSON-tekst delt i deler på høyst 64 KiB, slik at hver melding holder seg under 256 KiB. Delene kommer i rekkefølge, og samlet er de designet med `{parameter}` allerede erstattet. Maks 16 MiB. |
| `{"type":"history","available":true,"full":true,"events":[{"seq":3,"time_ms":1765101600000,"binding":"Main.Alarm_TankHigh_Active","alarm":"TankHigh","event":"raised","severity":"high","message":"Tank high"}]}` | Bare til en klient som har sendt `history`. Eldst først; `full:true` erstatter det klienten har, ellers kommer hendelsene i tillegg. `binding` er alarmradens `_Active`-sti, så klienten viser radens melding på sitt språk; `suppressed` (endringer utelatt fordi det var for mange i minuttet) har ingen. `available:false` med `message` når det ikke finnes historikk (runtime eldre enn v0.43.0, ikke tilkoblet, HMI-et har ingen PLS-alarmer). Gatewayen spør runtimen (`runtime.alarms.history`) hvert 5. s mens en klient viser historikken, og like etter en alarmendring. |
| `{"type":"life","seq":42,"scans":183402,"age_ms":120,"limit_ms":2000}` | Sendes bare til en klient som har sendt `life`. `seq` begynner på 1 og øker med én for hver melding til denne klienten. `scans` er syklustelleren runtimen meldte sist (plugin-API v1.34, `runtime.subscribe` med `heartbeat`). `age_ms` er tiden siden telleren sist endret seg, og `limit_ms` er fristen: 3 × leseintervallet, minst 2000. Når gatewayen ikke har noen teller, mangler `scans`, og `message` forklarer hvorfor: snapshot-kilde, runtime eldre enn v0.64.0, ingen forbindelse eller avsluttet abonnement. Klienten bedømmer selv, med sin egen klokke. Kanten puster så lenge meldingene kommer i rekkefølge og telleren er yngre enn fristen. Når fristen går ut, blir kanten stille og grå. Det skjer også når gatewayen fryser eller forbindelsen blir borte. |
| `{"type":"session","user":"ola","role":"operator"}` | Hvem som er logget inn på forbindelsen: etter `login` og `logout`, og når gatewayen logger operatøren ut selv etter designets tid uten skriving eller kvittering. Uten `user` er ingen logget inn, og `message` sier hvorfor (feil navn eller passord, for mange forsøk, logget ut etter 5 min uten bruk). |

På et HMI der designet gir noen sider en rolle (`login.pages`, fra 0.999.274), får en klient verdiene og alarmene på de sidene bare mens den er logget inn med den rollen eller høyere. Etter `session` sender gatewayen `values` og `alarms` på nytt (begge `full`), og alarmhistorikken når klienten har bedt om den, så en utlogging tar verdiene bort igjen. En verdi som også vises på en side for alle eller i et element på alle sider, er åpen.
| `{"type":"error","message":"…"}` | Fatal feil, for eksempel feil protokoll, avvist token eller for mange klienter. Forbindelsen lukkes etterpå. |

Verdier er tekst eller tallserier, på samme form som signalfilene Visu-spilleren leser i dag. Dermed fungerer eksisterende bindinger uendret.

## Alarmmodell

En alarm identifiseres av signalstien og meldingsteksten fra alarmlistens rader i designet.

| Status | Når |
|---|---|
| `active` | Signalet er på og ikke kvittert. |
| `cleared` | Signalet er av igjen, men alarmen er ikke kvittert. |
| `acknowledged` | Kvittert mens signalet fortsatt er på. |
| (fjernet) | Signalet er av og alarmen er kvittert. |

Hvis en alarm som står som `cleared` blir aktiv igjen, får den ny tid. Kvittering gjelder alle HMI-er, fordi gatewayen eier tilstanden. Når gatewayen er utilgjengelig, sporer hver HMI alarmene lokalt som en reserveløsning.

Overgangene skrives til journalen (`--journal alarms.jsonl`), én JSON-linje per hendelse. Journalen roteres ved 10 MiB.

```json
{"time":"2026-11-15 22:08:24","event":"acknowledged","binding":"Pump","label":"Pump fault","severity":"medium","by":"procerion-web-visu (127.0.0.1:57402)"}
```

### Kobling til `FB_ALARM` (neste steg)

`Foundation.FB_ALARM` har allerede det modellen trenger:

- `Active` sammen med `Unacknowledged` gir statusene direkte:
  - `Active` og `Unacknowledged` gir `active`.
  - Bare `Unacknowledged` gir `cleared`.
  - Bare `Active` gir `acknowledged`.
- `Acknowledge` er flanketrigget, så gatewayen kan kvittere ved å pulse den.

Når gatewayen kan skrive til PLS-en, skal en alarmrad kunne peke på en FB-instans i stedet for et rått signal. Kvitteringen havner da i PLS-en, og står seg også ved restart av HMI eller gateway. OpenPLC sin debug-socket kan i dag bare lese. Skrivevei må verifiseres mot OpenPLC v4, og innebygd Modbus-slave er en kandidat.

## Sikkerhet

- **Hvor gatewayen lytter.** Som standard bare på `127.0.0.1`. Andre adresser krever `--token-file` med minst 16 tegn.
- **Kryptering.** Protokoll v1 er **ukryptert** (`ws://`). Over nettverk skal den bare brukes på et betrodd nett eller gjennom en TLS-proxy eller SSH-tunnel. Gatewayen skriver en advarsel ved oppstart.
- **Hva HMI-ene kan gjøre.** Kvittere alarmer, og fra 0.999.41 kjøre kommandoknapper. Skriving er av som standard: gatewayen må startes med `--allow-writes`, som krever `--token-file`. Bare skrivinger designet erklærer (sti, type og verdi) godtas; HMI-et kan ikke sende vilkårlige verdier. Hver kommando logges i journalen (`"event":"command"`, hvem, sti, verdi og utfall). Runtimen skriver én gang (`write`, ikke `force`), så programmet eier variabelen igjen i neste syklus.
- **Grenser.** Maks 16 samtidige HMI-er. En klient som henger etter, kobles fra i stedet for å bygge kø.
- **Runtime-passord.** Leses fra miljøvariabelen `PROCERION_RUNTIME_PASSWORD`, aldri fra argumenter eller filer. Med passord må endepunktet bruke `https://`. En enhetsplugin uten innlogging (Plugin-API v1.12, for eksempel EAGLE-adapteren) får verken passord eller brukernavn, og da kan endepunktet være enhetens adresse. `--username` er valgfritt.

- **Operatørpålogging** (fra 0.999.273). Et design med `login` (Visu Designer: hengelåsen i verktøylinjen) lar operatører logge inn på panelet som brukere i runtimen. En skriving krever rollen knappen, verdien eller raden oppgir, ellers designets rolle (standard operatør), og kvittering krever designets rolle hvis ikke det er slått av. Gatewayen sjekker dette ved hver skriving; panelene ber bare om pålogging først. Operatøren logges ut etter designets tid uten skriving eller kvittering (standard 5 min, 0 = aldri). Journalen har brukeren med hver skriving (`"by":"ola · panel (adresse)"`) og logger `login`, `login_failed` og `logout` med bare navnet, aldri passordet. På PLS-en sjekker gatewayen pålogginger som HMI-tjenesten (runtime v0.75.0 eller nyere); en gateway på en PC må logge inn i runtimen som administrator. Pålogging kommer i tillegg til tilgangsnøkkelen, aldri i stedet for den.
- **Sider, PIN-koder og aktivitet** (fra 0.999.274). En side med rolle holder verdiene sine borte fra alle klienter som ikke er logget inn med den rollen, og skriving til en slik verdi krever også rollen; panelene viser en hengelås i stedet for siden. En PIN-kode har 4 til 8 sifre, er unik per bruker og lagres av runtimen bare som HMAC med en egen nøkkel; etter ti feil PIN-koder på et minutt tar runtimen ingen PIN-kode på et minutt, i tillegg til gatewayens grenser. En berøring av panelet holder påloggingen i live (`active`), så en operatør som bare ser på, ikke logges ut.

## Bruk

```
# Alle visualiseringene i et prosjekt, med en signalfil som kilde
procerion-hmi-gateway --project anlegg.procerion --snapshot signals.json --journal alarms.jsonl
#   ws://127.0.0.1:8790/resepsjon   Resepsjon
#   ws://127.0.0.1:8790/sone-1      Sone 1  …

# Uten PLS, med en signalfil som kilde
procerion-hmi-gateway --design visu.json --snapshot signals.json --journal alarms.jsonl

# Mot en runtime, her OpenPLC
set PROCERION_RUNTIME_PASSWORD=…
procerion-hmi-gateway --design visu.json --symbols symbols.json ^
    --endpoint https://plc:8443 --username operator --ca ca.pem ^
    --adapter procerion-openplc.exe ^
    --listen 0.0.0.0:8790 --token-file token.txt --journal alarms.jsonl
```

Uten `--adapter` henter gatewayen pluginen fra `packages/<runtime-ID>/package.toml`, enten i mappen `--packages` peker på eller i `packages` ved siden av gatewayen. Pluginen må melde `variables.read` for den tilkoblede runtimen; ellers starter ikke lesingen.

`--project` og `--design` kan brukes med begge kildene. Ved oppstart skriver gatewayen ut adressen til hvert HMI. Designet (`visu.json`) er Native Rust-eksporten fra Visu Designer. Det serveres som HMI-et `visu`. Gatewayen bruker den til å vite hvilke signaler som skal publiseres og hvilke alarmer som finnes.

Slik kobler klientene seg til:

- **Native:** `procerion-visu visu.json ws://plc:8790` (eller `ws://plc:8790/sone-2` når gatewayen serverer flere HMI-er), med `PROCERION_HMI_TOKEN` satt ved behov, eller **Connect to gateway…** i verktøylinjen. Uten designfil, `procerion-visu ws://plc:8790/sone-2`, henter visuen designet fra gatewayen. Det samme gjør **Load the design from the gateway** i Connect-dialogen.
- **Web:** Feltet **Connect to gateway** i toppen av den eksporterte HTML-siden. Web-visuen bruker designet den ble eksportert med, også med `/sone-2` i adressen.

## Gjenstår

1. Kvittering mot PLS-en via `FB_ALARM`. Kommandoknapper skriver fra 0.999.41 (Procerion Runtime); settpunkt og andre inndata gjenstår.
2. WSS i gatewayen og `wss://` i klientene. En web-visu som serveres over HTTPS, kan ikke åpne `ws://`.
3. Brukere og roller i gatewayen.
4. Kvittering av enkeltalarmer (`"alarms":[…]` i `acknowledge`).
5. Lagre alarmtilstanden ved omstart av gatewayen, inntil den hentes fra `FB_ALARM`.
6. Flytte gatewayen til en egen crate uten eframe, for hodeløs drift på PLS-maskinen, og la den lese fra flere kilder samtidig (PLS-runtime, CNC-motor, asynkrone tjenester).
7. Android: pakke web-visuen som PWA eller WebView-app.
8. Valgfrie utganger: OPC UA-server og Modbus-slave for tredjeparts SCADA.
