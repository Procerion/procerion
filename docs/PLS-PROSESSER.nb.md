# Prosesser på PLS-en · målarkitektur og signalbuss

English: [PLS-PROSESSER.md](PLS-PROSESSER.md).

Status: ikke implementert. Første utkast 16.11.2026, revidert 17.11.2026 etter Roys
avklaringer (se «Beslutninger»). Dokumentet beskriver hvordan PLS-en deles i separate prosesser,
og hvordan de utveksler data uten at noe kan forsinke realtime-runtimen. Punktene under «Åpne
spørsmål» må avklares før de berørte delene implementeres.

Relaterte dokumenter: [ARKITEKTUR.md](ARKITEKTUR.md) (IDE-siden),
[PLUGIN-API.md](PLUGIN-API.md) (kontrakten mellom Studio og en runtime),
[HMI-KOMMUNIKASJON.md](HMI-KOMMUNIKASJON.md) (gatewayen og protokollen mot HMI-ene),
[PLATTFORMER.md](PLATTFORMER.md) (målplattformer).

## Egen runtime, OpenPLC som alternativ

Procerion skal ha en **egen runtime skrevet i Rust**, som kjører på WAGO, Phoenix Contact og
lignende Linux-baserte PLS-er. Første mål er **WAGO PFC200**. Grunnen er å slippe
begrensningene i OpenPLC, og å kunne bygge et friere økosystem av prosesser, biblioteker og
plugins rundt vår egen runtime.

**OpenPLC er en alternativ runtime** og endres ikke. Den støttes som i dag gjennom
`plugins/openplc`: bygg, deploy, Watch, abonnement og HMI-gatewayen. Signalbussen og de andre
prosessene i dette dokumentet er laget for egen runtime. Om OpenPLC senere skal få tilgang til
bussen, må det skje gjennom en ekstern bro uten endringer i OpenPLC. Det er utsatt.

## Hvorfor egne prosesser

En PLS-runtime må holde syklustiden uansett hva som skjer rundt den. Arbeid som venter på nett,
disk, brukere eller tolkede språk hører ikke hjemme i scan-tråden. Det hører heller ikke hjemme i
en ekstern tjeneste på en annen maskin. Prisprofilen i Studio (fjernet i 0.979.0) viste at en
Node-tjeneste med Modbus-bro utenfor PLS-en blir skjør, vanskelig å drifte og må konfigureres
på flere steder.

Svaret er en PLS med flere prosesser, der hver har ett ansvar:

1. **PLS-runtime**: realtime, eier prosessbildet og scan.
2. **Script-motor**: Python, for eksempel strømpriser, vær og temperaturer.
3. **CNC/motion-motor**: baneplanlegging og styring av spindler, servoer og roboter.
4. **Visu-gateway**: operatørpaneler for CNC, HMI for VVS, lysstyring og andre anlegg.
5. **Edge-gateway** (valgfri): TCP/UDP-tjenester og VPN mot andre nett og protokoller.

## Prinsipper

- **Runtimen venter aldri.** Den leser og skriver bare minne den selv har reservert, og aldri
  over nett, disk eller en lås en annen prosess kan holde.
- **Én eier per signalgruppe.** Signaler samles i grupper. Hver gruppe har nøyaktig én prosess
  som skriver den. Alle andre kan bare lese den. Konflikter oppdages når prosjektet bygges,
  ikke i drift.
- **Alt har kvalitet og alder.** En gruppe fra en annen prosess har alltid kvalitet og et
  tidsstempel. ST-programmet bestemmer selv hva som skjer når dataene er for gamle, for
  eksempel å bruke siste gyldige verdi eller gå i sikker tilstand.
- **En prosess kan krasje uten å ta med seg de andre.** Faller script-motoren ut, blir
  gruppene dens `stale` innen en fast tid. Runtimen fortsetter å kjøre.
- **Avgrenset i alle ledd.** Køer, meldinger, minne og CPU-tid har faste grenser. En treg
  forbruker kobles fra eller mister data. Den får ikke bygge opp en kø mot runtimen.
- **Arkitekturen avhenger ikke av antall kjerner.** Prosessgrensene er de samme på én og på
  flere kjerner. Fordelingen på kjerner og prioriteter ligger i enhetsprofilen, ikke i koden.
- **Ingen hardkodede leverandører.** Runtimen, motion-motoren og I/O-systemene kobles til
  gjennom plugins med annonserte capabilities, slik som i dag.
- **Samme prosjekt, ett sted.** Studio-prosjektet beskriver alle prosessene, signalene og
  konfigurasjonen. Det følger med i prosjektpakken (`.procerionpkg`). Hemmeligheter som
  VPN-nøkler og API-nøkler gjør det ikke.

## Oversikt

```mermaid
flowchart LR
    subgraph PLS[PLS-maskin]
        SUP[Supervisor]
        RT[Procerion-runtime<br/>Rust, realtime]
        MO[CNC/motion-motor<br/>realtime]
        SC[Script-motor<br/>Python]
        GW[Visu-gateway]
        EG[Edge-gateway<br/>TCP/UDP, VPN]
        BUS[(Signalbuss<br/>delt minne)]
        RT <--> BUS
        MO <--> BUS
        SC <--> BUS
        EG <--> BUS
        BUS --> GW
        SUP -. starter og overvåker .-> RT & MO & SC & GW & EG
    end
    IO[Lokal I/O<br/>WAGO K-bus] <--> RT
    Studio[Logic Studio] -- plugin-API: deploy, status --> SUP
    Panel[Operatørpaneler] -- WebSocket --> GW
    Fjern[Andre nett og protokoller] <-- VPN / TCP / UDP --> EG
    Nett[Internett-API-er] <--> SC
```

## Prosessene

| Prosess | Sanntid | Eier | Finnes i dag |
|---|---|---|---|
| Procerion-runtime | Hard, fast syklustid | Prosessbildet, lokal I/O, scan, programmets egne signaler | Ingen. OpenPLC v4 er alternativ runtime via `plugins/openplc`. |
| CNC/motion-motor | Hard, ofte kortere syklus enn runtimen | Baner, akseposisjoner, spindel, jobbstatus | Bygget (`procerion-cnc-engine`, `cnc/engine`, pakken `org.procerion.cnc`): startes av runtimen som tjeneste, med akselerasjon og forutseende planlegging, Enable, Feed hold og overstyring fra programmet, tilstand, linje og posisjon tilbake. Aksene er simulert til drivene kommer (EtherCAT CSP). |
| Script-motor | Nei | Gruppene skriptene produserer | Ingen. Erstatter prisprofilen. |
| Visu-gateway | Nei | Alarmtilstand og alarmjournal | `procerion-hmi-gateway`, kun lesende. |
| Edge-gateway | Nei | Socket-tjenester og VPN-tunneler | Ingen. |

### 1. Procerion-runtime

- Kjører IEC 61131-3-programmet. Den eneste prosessen som kan styre lokal I/O direkte.
- Kopierer signalbussen inn i prosessbildet ved starten av hvert scan og publiserer egne
  grupper ved slutten. Ett scan ser et konsistent bilde, selv om en annen prosess skriver midt i.
- Implementerer plugin-API-et (`runtime.read`, `runtime.subscribe`, `runtime.write`, deploy) og
  betjener det fra et øyeblikksbilde mellom to scan. Studio og gatewayen behandler den da på
  samme måte som OpenPLC.
- Lokal I/O kobles til gjennom en I/O-adapter per plattform: K-bus på WAGO, Axioline på
  PLCnext. Se «Tilgang til I/O på målplattformene».

### 2. Script-motor (Python)

- Kjører brukerskrevne Python-skript: hente strømpriser og værmeldinger, beregne prognoser,
  snakke med skytjenester.
- **Én Python-prosess for alle skript** i et prosjekt. Hvert skript får sin egen tråd eller
  oppgave med maks kjøretid. Én tolk sparer minne. På PFC200 er det 512 MB RAM til alt.
- Hvert skript erklærer i prosjektet hvilke grupper det leser og skriver, hvor ofte det kjører
  (intervall eller hendelse) og maks kjøretid. Skriptet får bare tilgang til disse gruppene,
  gjennom et lite Procerion-bibliotek (`procerion.bus`).
- Lengre data som en prisserie for neste døgn publiseres som en **tabell** med fast antall
  rader, der hver rad har gyldig fra/til og verdi. Dette erstatter de elleve DINT-ene i den
  gamle PRC1-rammen.
- Kjører uten sanntidsprioritet (`SCHED_OTHER`, lav prioritet) og med grense for minne og CPU
  (cgroup). Henger et skript, stoppes det, og gruppene det eier blir `stale`. De andre skriptene
  fortsetter. Krasjer hele tolken, starter supervisoren den på nytt.
- Python-miljøet og skriptenes avhengigheter leveres som en låst pakke. Om det skal være en
  Docker-container (PFC200 har «Docker-Ready»-firmware) eller en egen installasjon, avgjøres
  etter måling av minne og oppstartstid på labenheten.
- Hemmeligheter som API-nøkler hentes fra PLS-ens nøkkellager eller miljøvariabler. De ligger
  aldri i prosjektfilen, skriptkilden, Git eller loggen.

### 3. CNC/motion-motor

- Tolker G-kode, planlegger baner (akselerasjon, look-ahead) og sender settpunkter til drivene.
- Er en egen prosess med sanntidsprioritet. Den ligger ikke inne i runtimen. Da kan den ha sin
  egen syklus, og en krasj i baneplanleggingen stopper ikke resten av maskinstyringen.
- Runtimen beholder sikkerhetslogikken: frigivelse, nødstopp-kjede, dører og endebrytere. Den
  gir motion-motoren tillatelse gjennom signaler (`Enable`, `FeedHold`, `Override`) og leser
  status tilbake (`InPosition`, `Fault`, aktiv linje). Ekte sikkerhetsfunksjoner krever fortsatt
  godkjent sikkerhetsutstyr. Dette er ikke en sikkerhets-PLS.
- Jobber (G-kode-program med revisjon) lastes inn som meldinger, ikke som signaler: panelet legger
  dem på motorens jobbport (bare loopback; SSH-tunnel fra en annen maskin).
- **Bygget (steg 2 av CNC-planen):** `procerion-cnc-engine` i `cnc/engine`. Runtimen starter den fra
  programpakken (`services.json`, utvidelsen `org.procerion.cnc`, satt opp fra PLS-ens utvidelsesrad i
  Studio). Planen gir hver bevegelse en trapesformet hastighetsprofil og tar hjørner etter hjørneavviket;
  overstyringen endrer farten langs banen, aldri banen, og halve akselerasjonen holdes av til den, så en
  hold stopper innenfor aksenes akselerasjon. Feed hold fortsetter av seg selv når den slippes; Enable
  borte (eller kontakten med PLS-en tapt) stopper langs banen og krever fortsett. Bevegelsestråden leser
  tillatelsene fra lenkens siste verdier og venter aldri på nettverket; en egen tråd skriver statusen.
  Panelets egen simulering kjører den samme motoren uten PLS.
- **Jogging og håndhjulet (steg 3):** motoren jogger én akse en avstand (`cnc.jog`) når ingen jobb kjører,
  med Enable og kontakt; aksen følger målet med sin akselerasjon og jog-fart, aldri mer enn et halvt sekund
  foran og aldri utenfor vandringen (myke grenser i motorens oppsett). Panelets egen overstyring
  (`cnc.override`) ganges med programmets. `procerion-cnc-panel` leser et XHC HB04-håndhjul på USB (Windows
  HID, Linux hidraw): hjulet jogger i MPG-modus eller endrer overstyringen, knappene starter, pauser og
  nullstiller jobben, og håndhjulets skjerm viser posisjon, fart og overstyring. Jogging og håndhjulet går rett
  til motoren, ikke gjennom HMI-gatewayen. Håndhjulet er aldri sikkerhetsutstyr.
- **Kjerner og prioritet, se «Kjerner og prioriteter».** På PFC200 G2 deler den kjerne med
  runtimen. Der passer motion-motoren best til drev som lukker posisjonssløyfen selv, der
  motoren sender settpunkter med en syklus på millisekunder. Step/dir-pulser med høy frekvens
  direkte fra CPU-en er ikke realistisk der.

### 4. Visu-gateway

- Uendret rolle: egen prosess, bare lesende, eier alarmtilstanden. Se
  [HMI-KOMMUNIKASJON.md](HMI-KOMMUNIKASJON.md).
- Mot egen runtime leser gatewayen direkte fra signalbussen. Den ser da også gruppene fra
  motion-motoren, script-motoren og edge-gatewayen. Mot OpenPLC fortsetter den å lese gjennom
  runtime-pluginen, som i dag.
- Kvittering sendes som en melding til eieren (for eksempel til runtimen for
  `FB_ALARM.Acknowledge`), aldri som direkte skriving på bussen.

### 5. Edge-gateway

Edge-gatewayen implementerer ikke feltbussprotokoller. Den gir PLS-programmet og skriptene
**enkle TCP/UDP-tjenester**, og den kan fungere som **VPN-gateway**, slik at andre protokoller kan
nås uten at gatewayen må forstå dem.

- **TCP/UDP-tjenester.** ST-blokker (for eksempel `FB_TCP_CLIENT`, `FB_UDP_SEND`) og skript ber
  edge-gatewayen åpne, sende og lukke forbindelser. Forespørslene går som meldinger, og mottatte
  data kommer tilbake som meldinger eller grupper. All nettverksventing skjer i edge-gatewayen,
  aldri i scan. Grenser: maks antall forbindelser, maks meldingsstørrelse og timeout per
  forbindelse, satt i prosjektet.
- **VPN-gateway.** PLS-en kobler seg til et fjernt nett gjennom en tunnel. Utstyr på den andre
  siden (en BACnet-ruter, en KNX/IP-gateway, en annen PLS) nås da med sin egen protokoll,
  for eksempel fra en Procerion-plugin eller et skript, uten at edge-gatewayen implementerer
  protokollen. Tunnelen kan også gi serviceteknikere fjerntilgang til PLS-en.
- **Brannmur som standard.** Ingen trafikk mellom tunnelen og PLS-ens andre nett uten eksplisitte
  regler i prosjektet (adresse, port, retning). Konfigurasjonen vises i Studio før deploy.
- VPN-nøkler og -sertifikater ligger i PLS-ens nøkkellager. Prosjektet refererer bare til dem
  med navn, så de følger ikke med i prosjektpakken.
- Om vi bruker VPN-funksjonen i WAGO-firmwaren eller vår egen (for eksempel WireGuard), avgjøres
  etter hva som finnes på labenheten. Se «Åpne spørsmål».

## Signalbussen

Bussen har tre deler med ulike krav:

| Del | Brukes til | Transport | Hvem blokkerer |
|---|---|---|---|
| **Syklisk data** | Verdier som oppdateres hele tiden: målinger, settpunkter, status | Delt minne på PLS-en | Ingen |
| **Meldinger** | Hendelser som ikke må gå tapt: kvittering, CNC-jobb, TCP/UDP-forespørsler | Avgrensede køer, lokal socket | Bare avsenderen, og den får feil når køen er full |
| **Styring** | Start, stopp, deploy, status, helse | Plugin-API (JSON-RPC over stdio) via supervisoren | Ikke sanntid |

### Signalgrupper

En **gruppe** er et sett signaler som har samme eier og oppdateres samlet. For eksempel er
`Prices` alt prisskriptet publiserer, og `Axis1` er status for én akse. Gruppen er enheten for
eierskap, konsistens, kvalitet og alder:

- Eieren skriver alltid hele gruppen på én gang. En leser ser aldri halvparten gammel og
  halvparten ny.
- Gruppen har én kvalitet og ett tidsstempel. Det holder i praksis, fordi signalene i en gruppe
  kommer fra samme kilde på samme tid. Trenger to signaler ulik kvalitet, hører de til hver sin
  gruppe.
- Hver gruppe har en forventet oppdateringstid og en grense for når den blir `stale`.

### Syklisk data

- Hver gruppe har **sitt eget minneområde** med ett sekvensnummer. Det finnes ingen felles lås.
- Området har tre slots, hver med sitt sekvensnummer (seqlock). Skriveren fyller en ledig slot og
  peker så leserne til den. En leser som ser at sekvensnummeret endret seg underveis, prøver
  igjen eller bruker forrige kopi. Leseren venter aldri på skriveren. Det låste byte-formatet står
  i [SIGNALBUSS.md](SIGNALBUSS.md).
- Typene er de samme IEC-typene som plugin-API-et bruker (`BOOL`, `INT`, `DINT`, `REAL`,
  `LREAL`, `STRING` med fast maks lengde, osv.), pluss **tabeller** med fast antall rader.
- Studio bygger layouten (hvilken gruppe og hvilket signal ligger hvor) sammen med programmet og
  gir den en identitet (hash), som symboltabellen i dag. En prosess som har en annen layout enn
  bussen, nekter å koble seg til og melder fra til supervisoren.

### Kvalitet og alder

| Kvalitet | Betyr |
|---|---|
| `good` | Eieren lever og har oppdatert gruppen innen grensen. |
| `stale` | Eieren har ikke oppdatert gruppen innen grensen, eller har stoppet. Verdiene er de siste gyldige. |
| `bad` | Eieren melder selv at verdiene er feil, for eksempel fordi et API svarte med feil eller en sensor er ødelagt. |
| `init` | Gruppen har aldri blitt skrevet siden regionen ble laget. Verdiene er nuller (0, FALSE, tom streng). |

Alder er tiden siden siste oppdatering, i millisekunder, målt med PLS-ens monotone klokke.
Innholdets egen gyldighet er noe annet. En pristabell kan være `good` (skriptet lever) og likevel
bare ha priser til midnatt. Det uttrykkes med gyldig fra/til i radene, ikke med kvalitet.

**Grense for `stale`** (besluttet 17.11.2026): grensen settes per gruppe, med en standard ut fra
forventet oppdateringstid:

> grense = 3 × forventet oppdateringstid, men aldri kortere enn 3 runtime-sykluser

Tre perioder tåler at én eller to oppdateringer kommer sent uten at dataene merkes som gamle.
Studio fyller inn standarden og lar brukeren endre den. Utgangspunkt per type kilde:

| Kilde | Typisk oppdatering | Standardgrense | Hva ST bør gjøre ved `stale` |
|---|---|---|---|
| Motion-motor ↔ runtime | 1–4 ms | 3 sykluser | Feil: stopp aksene kontrollert. Gjelder også motsatt vei. |
| Edge-gateway (TCP/UDP-data) | 100 ms – 1 s | 3 × intervall | Siste verdi eller standardverdi, med varsel. |
| Måling fra annet anlegg via VPN | 1–10 s | 3 × intervall | Siste verdi en stund, deretter reserveverdi. |
| Script: vær, temperaturprognose | 5–15 min | 3 × intervall | Siste verdi. Varsel etter grensen. |
| Script: strømpris (tabell) | 15–60 min | 3 × intervall | Bruk tabellen så lenge radene er gyldige. Gå til reserveplan når de er brukt opp. |

Grensen kan bare settes mellom 3 runtime-sykluser og 24 timer. Studio advarer når en gruppe som
styrer bevegelse, har en grense over 100 ms.

### Signaler i ST

Besluttet 17.11.2026: PLS-programmereren deklarerer grupper i en egen **Signaler**-side i Studio (navn, eier,
signaler, typer, oppdateringstid og grense), ikke med ny syntaks i ST. Studio genererer en vanlig
GVL per gruppe. Den kan leses som alle andre variabler:

```iecst
(* Generert av Studio fra gruppen Prices. Ikke rediger. *)
VAR_GLOBAL
    Prices : BUS_PRICES;          (* SpotPriceNow : REAL; Table : ARRAY[0..47] OF PRICE_ROW; *)
    Prices_Status : BUS_STATUS;   (* Quality, AgeMs, Sequence *)
END_VAR
```

```iecst
IF Prices_Status.Quality = BUS_GOOD THEN
    UsePrice := Prices.SpotPriceNow;
ELSE
    UsePrice := FALLBACK_PRICE;
END_IF;
```

Hvorfor:

- **Vanlig ST.** Ingen pragmaer eller nye adresser, så det fungerer med hvilken som helst
  compiler og overlever PLCopen-eksport.
- **Studio har allerede verktøyene:** GVL-er, typer, Watch og byggesjekker.
- **Eierskap håndheves av Studio og runtimen, ikke av syntaksen.** Bygget stopper hvis
  programmet skriver til en gruppe det ikke eier. Runtimen ignorerer skriving til andres grupper
  og logger det.
- Grupper runtimen selv eier (for eksempel `HeatingDemand` til skriptene) deklareres på samme
  måte, med runtimen som eier.

Alternativene var pragmaer på variabler (`{bus: owner := ...}`) eller egne adresseområder. Begge
krever støtte i compileren og blir ikke med i PLCopen-eksport. De kan legges til senere som en
snarvei som Studio oversetter til samme grupper.

### Meldinger

- Har en fast meldingstype, avsender, mottaker og korrelasjons-ID. Mottakeren svarer
  `accepted` eller `rejected` med en grunn.
- Køene har fast lengde. Er køen full, får avsenderen feil med en gang i stedet for å vente.
- Runtimen behandler innkomne meldinger mellom to scan, med et fast maks antall per scan.

### Styring og supervisor

- En **supervisor** starter prosessene i riktig rekkefølge, overvåker hjerteslag og starter en
  prosess på nytt etter en regel som er satt i prosjektet. Supervisoren starter aldri runtimen
  på nytt i det stille. Det skal være synlig og logget.
- Supervisoren gir hver prosess egen bruker, prioritet og eventuelt kjerne ut fra
  enhetsprofilen (se under).
- Studio snakker bare med supervisoren for deploy og status, gjennom plugin-API-et. Deploy
  sender én versjon av hele prosjektet: program, buss-layout, skript, motion-oppsett, visu og
  edge-oppsett. Supervisoren bytter alle delene samlet, eller ingen.

## Kjerner og prioriteter

Prosessene og bussen er like uansett maskinvare. Det som varierer, er hvordan supervisoren
fordeler dem. Det står i enhetsprofilen for hver modell.

**Regel:** Prosessen med kortest syklus får høyest prioritet (rate-monotonic). Sanntidsprosessene
bruker `SCHED_FIFO`. Alle andre bruker `SCHED_OTHER` med cgroup-grenser.

| Maskinvare | Fordeling |
|---|---|
| **Én kjerne** (PFC200 G2: Cortex-A8 1 GHz, 512 MB RAM, RT-Preempt-Linux) | Runtime og motion deler kjernen med `SCHED_FIFO`. Den med kortest syklus får høyest prioritet. Script-motor, gatewayene og supervisoren får det som er igjen. Studio viser beregnet CPU-last per prosess og advarer når sanntidsdelen bruker mer enn rundt 60 % av hver syklus. |
| **To kjerner** | Kjerne 1 isoleres for sanntid (runtime og motion). Kjerne 0 tar resten. |
| **Fire eller flere** | Runtime og motion på hver sin isolerte kjerne. Resten deler de øvrige. |

Når runtime og motion har hver sin kjerne, synkroniseres syklusene gjennom bussen. Motion skriver
sin gruppe hver motion-syklus, og runtimen leser det siste bildet ved starten av sitt scan. Ingen
av dem venter på den andre.

## Tilgang til I/O på målplattformene

Gjennomgått 17.11.2026 i leverandørenes egne GitHub-repoer. Begge leverandørene dokumenterer
at en annen runtime enn deres egen kan styre lokal I/O, men på to ulike måter. Runtimen må derfor
ha et I/O-grensesnitt som passer begge modellene.

### WAGO PFC200: vi blir K-bus-master selv

- **ADI/DAL** (Application Device Interface / Device Abstraction Layer) er WAGOs C-grensesnitt
  for K-bus. Eksempelet `HowTo_ADI-MyKBusApplikation` i
  [WAGO/pfc-howtos](https://github.com/WAGO/pfc-howtos) viser en egen applikasjon som styrer
  K-bus og leser og skriver prosessdata. PFC200 G2 (750-8212 til 750-8216) står som kompatibel.
- **Bare én master.** WAGO skriver: «The ADI/DAL could only be used by one master, it could be
  the CoDeSys-Runtime or your own application.» CODESYS stoppes med
  `/etc/init.d/runtime stop`, og varig ved å fjerne oppstartslenken `S98_runtime`. Det er
  meningen: Procerion erstatter CODESYS på PFC-en. Studio skal likevel vise hva som skjer, og
  hvordan CODESYS settes tilbake, før første deploy til en enhet.
- **Syklusen styres av oss.** I modusen «running» utveksles data bare når applikasjonen kaller
  `libpackbus_Push()`. Eksempelet kjører med sanntidsprioritet (`KBUS_MAINPRIO`). Utgangsmoduler
  slår av utgangene hvis det går mer enn 50 ms uten K-bus-syklus. Det gir en innebygd
  vakthund-funksjon: stopper runtimen, går utgangene til av.
- **Rust er prøvd av WAGO.** `HowTo_BuildRustExecutables` krysskompilerer med målet
  `armv7-unknown-linux-gnueabihf` og linkeren fra SDK-ets verktøykjede. Bindinger mot ADI/DAL
  er ikke med, så de må vi lage selv (C-FFI, for eksempel med bindgen).
- **Firmware-SDK.** [WAGO/pfc-firmware-sdk-G2](https://github.com/WAGO/pfc-firmware-sdk-G2)
  (MPL-2.0) bygger firmware og `.ipk`-pakker med PTXdist i en Docker-bygger. Verktøykjeden er
  `LINARO.Toolchain-2022.08-wago.1`. Runtimen og de andre prosessene kan leveres som
  `.ipk`-pakker eller Docker-containere.
- **Forbehold:** ADI-eksempelet er skrevet for FW 03.00.35 (2019). Nyere eksempler i samme repo
  gjelder FW 20.1. Fra FW 23 støtter WAGO bare CODESYS 3. At ADI/DAL fungerer på den
  firmwareversjonen vi skal bruke, må verifiseres på labenheten. Lisensen for ADI-headerne må
  også sjekkes før vi distribuerer bindinger (se «Lisenser»).
- **Nyttige forbilder:** `pfc-modbus-server` (K-bus som Modbus-server i en Docker-container) og
  `HowTo_AccessRetainVariables` (retain-minne fra C).
- **Node-RED og K-bus over MQTT.** WAGOs Node-RED-noder
  [`@wago/node-red-io-api`](https://flows.nodered.org/node/@wago/node-red-io-api) (MIT) krever
  et åpent K-bus-API på PFC-en. Det er en daemon som leser og skriver K-bus og publiserer
  prosessdata som JSON over MQTT (`/kbus/status`, `/kbus/event`, utganger via `state.desired`),
  for firmware 18 og nyere. Installasjon:
  [pfc-kbus-api](https://github.com/jessejamescox/pfc-kbus-api) og
  [kbus-daemon-installer](https://github.com/jessejamescox/kbus-daemon-installer) (MIT).
  Kildekoden til selve daemonen,
  [wago-kbus-daemon](https://github.com/jessejamescox/wago-kbus-daemon), er C og **GPL-3.0**.
  Den viser at K-bus kan drives fra en egen Linux-prosess på nyere firmware, og hvordan
  moduler, kanaler og diagnose kan beskrives. Vi kan lese den for å forstå, men ikke kopiere
  kode fra den inn i våre MIT-bibliotek. Et MQTT-grensesnitt er også en mulig ekstra utgang fra
  edge-gatewayen senere.

### Phoenix Contact PLCnext: vi blir en app i deres runtime-system

- [PLCnext/SampleRuntime](https://github.com/PLCnext/SampleRuntime) (MIT, firmware og SDK
  2026.0, AXC F 2152) er Phoenix Contacts eget eksempel på å integrere en annen runtime. En slik
  runtime erstatter sanntidsdelene i PLCnext (ESM og eCLR), slik CODESYS gjør.
- **Egen prosess, startet av PLCnext.** Runtimen startes av PLCnext-firmwaren, initialiserer
  komponentrammeverket med `ArpSystemModule_Load` og bruker komponentene `Arp.Plc.AnsiC` og
  `Arp.Plc.DomainProxy`. Firmwaren (ARP) fortsetter å kjøre under oss.
- **Axioline I/O gjennom Global Data Space.** Bufferen for en I/O-port hentes med
  `ArpPlcIo_GetBufferPtrByPortName`. Inngangene leses mellom `ArpPlcGds_BeginRead` og
  `ArpPlcGds_EndRead`, og utgangene skrives mellom `ArpPlcGds_BeginWrite` og
  `ArpPlcGds_EndWrite`. Tilstandsendringer (start, stopp) kommer via `ArpPlcDomain_SetHandler`.
- **Sanntid.** Eksempelet kjører I/O-syklusen i en `SCHED_FIFO`-tråd med prioritet 80, innenfor
  67–82 som også ESM-oppgavene bruker. Programfilen trenger `setcap` etter hver deploy.
  Phoenix Contact anbefaler å utveksle data med Axioline-bufferen høyst én gang per millisekund.
  Logging og fil- eller RSC-kall hører ikke hjemme i sanntidstråden.
- **Rust:** [PLCnext/rust-sample-runtime](https://github.com/PLCnext/rust-sample-runtime) fra
  2019 bruker `plcnext`-crates, men er merket som tidlig og «should not be used for production
  applications». Vi lager egne bindinger mot ANSI-C-biblioteket.
- **Distribusjon** kan skje som PLCnext-app. Se
  [PLCnextAppExamples](https://github.com/PLCnext/PLCnextAppExamples) og
  [App-Info-Schema](https://github.com/PLCnext/App-Info-Schema).

### Hva det betyr for runtimen

| | WAGO PFC200 | Phoenix PLCnext |
|---|---|---|
| Hvem styrer bussen | Procerion (K-bus-master) | PLCnext-firmwaren; vi leser og skriver bufferne |
| Leverandørens runtime | Må stoppes (CODESYS) | ESM/eCLR erstattes, ARP kjører videre |
| Hvem starter oss | Supervisor (init/systemd) | PLCnext-firmwaren starter runtime-prosessen |
| Syklus | Vi kaller `libpackbus_Push()` | Vi kopierer GDS-buffere, høyst 1 gang per ms |
| Vakthund | Utganger av etter 50 ms uten K-bus-syklus | Via PLCnext-tilstandene (verifiseres) |
| Rust | Egne FFI-bindinger mot ADI/DAL | Egne FFI-bindinger mot `Arp.Plc.AnsiC` |

Runtimen får derfor et **I/O-adapter-trekk** med to tilnærminger bak seg: «bussmaster» (WAGO), der
adapteren driver syklusen, og «vertsbuffer» (PLCnext), der adapteren kopierer inn og ut av en
buffer som noen andre driver. Scan-løkken, bussen og plugin-API-et er like på begge. Også
supervisoren må kunne startes på to måter: selvstendig (WAGO) eller av vertsfirmwaren (PLCnext).

### Andre risikoer på PFC200

Disse punktene må verifiseres på labenhetene (750-8212 og 750-8214, begge PFC200 G2) før egen
runtime lover noe på PFC200. Firmwareversjonen er ikke kjent ennå. Den leses av ved første
oppstart og noteres her.

- **ADI/DAL på aktuell firmware** og at CODESYS kan stoppes varig uten å bryte resten av
  firmwaren (webgrensesnitt, oppdateringer).
- **Minne.** 512 MB deles mellom Linux, runtime, Python, gatewayene og eventuelt Docker. Python
  med typiske HTTP- og JSON-biblioteker må måles.
- **Sanntid.** Jitter med RT-Preempt-kjernen må måles med last fra Python og nettverk samtidig.
- **Firmware og rettigheter.** Hvilke firmwareversjoner som tillater egne prosesser med
  sanntidsprioritet, og hva som skjer ved firmwareoppdatering.
- **Varianter.** Minne og ytelse varierer mellom varenumre. Ett forhandlerdatablad oppgir 128 MB
  datalager for BACnet-varianten 750-8212/000-100. Det eksakte varenummeret må sjekkes.

Kilder: [WAGO PFC200 G2](https://www.wago.com/us/io-systems/pfc200),
[PFC200 Docker-Ready](https://www.wago.com/us/products/automation-technology/wireless-ethernet-gateway/pfc200-docker),
[datablad 750-8212](https://www1.futureelectronics.com/doc/WAGO/750-8212-040-000-WGO.pdf).

## Lisenser

Procerion-runtimen og Studio er under Sustainable Use License 1.0; ST-bibliotekene, programgrensesnittet
i `abi/`, plugin-API-et, driverkontrakten, signalbussformatet og `crates/wago-dal` er MIT. Hele modellen
står i [LICENSING.md](../LICENSING.md) (besluttet 9.12.2026, erstatter MIT for alt). Leverandørenes plattformer har egne
lisenser, og dem tilpasser vi oss der det er nødvendig.

- **Leverandørkode holdes i egne bibliotek.** Alt som binder oss til en plattforms SDK (FFI mot
  WAGO ADI/DAL, PLCnext `Arp.Plc.AnsiC`), ligger i egne crates per plattform, for eksempel
  `procerion-io-wago` og `procerion-io-plcnext`. Kjernen (runtime, buss, script-motor) avhenger
  bare av vårt eget I/O-grensesnitt og kan bygges uten noe leverandør-SDK.
- **ST-bibliotekene og plattformbindingene er MIT,** så langt leverandørens lisens tillater
  det. Bindingene genereres ved bygging fra headerne i leverandørens SDK. Leverandørens headere,
  biblioteker og verktøykjede legges ikke inn i vårt repo, med mindre lisensen deres tillater det.
- **Konflikt mellom lisenser løses med egne bibliotek.** Kan noe ikke kombineres med våre lisenser,
  skriver vi en egen implementasjon av det vi trenger, i stedet for å trekke fremmed lisens inn i
  vår kode. GPL-kode (for eksempel `wago-kbus-daemon`) brukes bare som kunnskapskilde, aldri
  kopiert.
- **Lenking mot leverandørens bibliotek** (for eksempel ADI/DAL på WAGO) skjer på målplattformen
  ved bygging eller kjøring. Hva lisensen deres krever av oss ved distribusjon av ferdige
  binærfiler, sjekkes per plattform før første utgivelse.
- **Python-pakker og andre avhengigheter** i script-motoren listes med lisens i den låste
  pakken, slik at prosjektet vet hva det distribuerer.

## Sikkerhet

- Bussen er **lokal**: delt minne og Unix-socketer på PLS-en, ingen TCP-port. Tilgangen styres
  med filrettigheter per prosessbruker.
- Bare script-motoren og edge-gatewayen får nettverkstilgang utover det visu-gatewayen og
  supervisoren trenger. Brannmuren på PLS-en settes opp etter dette.
- Edge-gatewayen er den mest utsatte prosessen. Den kjører som egen bruker uten tilgang til
  bussens skriveområder for runtime og motion, og en tunnel slipper ikke gjennom noe som ikke
  er tillatt i prosjektet.
- Script-motoren kjører skript med begrenset tilgang til filsystem og nett. Hvilke verter et
  skript kan nå, kan avgrenses per skript i prosjektet.
- Passord, tokener og VPN-nøkler følger samme regel som i dag: miljøvariabel eller nøkkellager,
  aldri i argumenter, filer i prosjektet eller logg.

## Rekkefølge

1. ✅ **Lås bussens dataformat** (grupper, typer, kvalitet, meldinger) i et skjema med
   kontrakttester, samme metode som plugin-API-et. Ferdig 17.11.2026:
   [SIGNALBUSS.md](SIGNALBUSS.md) og [`bus/v1/`](bus/v1/).
2. ✅ **Bussbibliotek i Rust** (`crates/bus`): oppsett, delt minne, seqlock-slots, kvalitet,
   hjerteslag. Testet med flere prosesser og en skriver som krasjer midt i en oppdatering.
   Ferdig 17.11.2026 på Windows; Linux-kjøring gjenstår (PFC200 eller Linux-maskin).
   Meldingstransporten kommer når første prosess trenger den.
3. **Procerion-runtime, første versjon på PC** (`crates/procerion-runtime`): scan-løkke,
   bussen, simulert I/O og plugin-API-et (connect, status, read, subscribe, deploy). Studio
   kobler til den som til OpenPLC. Se [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md).
   - ✅ 3a (17.11.2026): programgrensesnitt (`abi/procerion_program.h`), STruC++ → native
     bibliotek, scan-løkke, prosessbilde, simulert I/O og bussbindinger. Et ST-program kjører.
   - ✅ 3b (17.11.2026): kontrollport i runtimen (TLS, innlogging fra miljøet, lesing fra
     øyeblikksbilde mellom to scan, abonnement, start/stopp) og adapteren `plugins/procerion`
     (pakke `org.procerion.runtime`), slik at Studio kobler til som til OpenPLC.
   - ✅ 3c (17.11.2026): bygg og deploy fra Studio. Adapteren har compiler-rollen
     (`procerion-strucpp`: STruC++ + Visual C++/g++ → programpakke `.prcpkg` med symboltabell)
     og laster opp i biter over kontrollporten. Runtimen bytter program mellom to scan, beholder
     det gamle hvis det nye ikke passer, starter tom uten program og laster siste program etter
     omstart.
4. **Signaler-siden i Studio**: grupper, eiere, grenser, generert GVL, byggesjekker og visning
   av kvalitet og alder i Watch.
5. **Script-motor, første versjon**: Python, intervallstyrte skript, grupper og tabeller.
   Første eksempel er strømpris.
6. **Labtest på PFC200**: påbegynt 17.11.2026. Runtimen og programmene krysskompileres på
   Windows med Zig (`linux-arm`, glibc 2.28). Studio bygger for plattformen til runtimen den er
   koblet til (plugin-API v1.7). Runtimen lager TLS-sertifikatet sitt selv, og
   `scripts/procerion-pfc200-lab.ps1` installerer og starter den over SSH. Se
   [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md#wago-pfc200-steg-6-påbegynt-17112026).
   Gjenstår: Rust-bindinger mot ADI/DAL, en minimal K-bus-syklus fra Rust med
   CODESYS stoppet, minne og jitter. Avgjør om Python går i Docker eller direkte. Første
   I/O-adapter av typen «bussmaster».
7. **Supervisor og samlet deploy** fra Studio.
8. **Visu-gatewayen leser fra bussen** når kilden er egen runtime.
9. **Edge-gateway**: TCP/UDP-tjenester først, deretter VPN.
10. **CNC/motion-motor** på bussen, med simulatoren som første kilde.
11. **PLCnext**: I/O-adapter av typen «vertsbuffer» mot `Arp.Plc.AnsiC`, med SampleRuntime som
    forbilde, og levering som PLCnext-app.

## Åpne spørsmål

| # | Spørsmål | Status |
|---|---|---|
| 2 | Python i Docker eller installert direkte på PFC200? | Avgjøres etter måling i steg 6. |
| 3 | VPN: WAGO-firmwarens egen VPN-støtte eller vår egen (for eksempel WireGuard)? | Avgjøres etter hva som finnes på labenheten. |
| 4 | Hvilken firmware har labenhetene 750-8212 og 750-8214? | **Besvart 17.11.:** 750-8212 har FW26 (04.04.03), kjerne 5.15 PREEMPT_RT og glibc 2.35. 750-8214 er ikke lest av ennå (fikk ingen IP-adresse). |
| 5 | Hva krever lisensene for WAGOs ADI/DAL-headere og PLCnext ANSI-C-biblioteket når vi publiserer MIT-bindinger og ferdige binærfiler? | Sjekkes etter policyen under «Lisenser» før første publisering. |

## Beslutninger

| Dato | Beslutning |
|---|---|
| 20.11.2026 | KNX går over **KNXnet/IP** med egen gateway-prosess (`procerion-knx-gateway`) på signalbussen, eier `edge.knx` (eierlisten i bussformat v1 er låst). Direkte bruk av WAGO 753-646/1646 («Mailbox 2.0», ikke offentlig) kartlegges senere. Se [KNX.md](KNX.md). |
| 17.11.2026 | Kjøremotor: **STruC++ nå, egen ST-compiler i Rust senere**, begge mot samme programgrensesnitt (`abi/procerion_program.h`). Se [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md). |
| 17.11.2026 | Signalgrupper deklareres på en **Signaler-side i Studio**, som genererer **én GVL per gruppe**. Ingen ny ST-syntaks. |
| 17.11.2026 | Grensen for `stale` er **3 × forventet oppdateringstid, minst 3 runtime-sykluser**, per gruppe og mulig å endre. |
| 17.11.2026 | (Erstattet 9.12.2026 av lisensmodellen i LICENSING.md.) Runtimen er **åpen kildekode (MIT)** og forblir det. Plattformbindinger ligger i egne bibliotek, og lisenskonflikter løses med egne MIT-bibliotek (se «Lisenser»). |
| 17.11.2026 | Lab: **WAGO 750-8212 og 750-8214**. For PLCnext brukes **AXC F 2152** som utgangspunkt (ikke kjøpt inn). |
| 17.11.2026 | Procerion erstatter leverandørens runtime (CODESYS på WAGO, ESM/eCLR på PLCnext). Det er hensikten. |
| 17.11.2026 | Procerion skriver **egen runtime i Rust** for WAGO, Phoenix Contact og lignende. OpenPLC er alternativ runtime og endres ikke. |
| 17.11.2026 | Første målplattform for egen runtime er **WAGO PFC200**. |
| 17.11.2026 | Script-motoren bruker **Python**. |
| 17.11.2026 | Tilgang til signalbussen for OpenPLC (bro) er **utsatt**. |
| 17.11.2026 | Fordeling på kjerner følger arkitekturen: like prosesser overalt, egne kjerner til sanntid der maskinvaren har dem. PFC200 G2 har én kjerne, så der deler runtime og motion etter prioritet. |
| 17.11.2026 | Edge-gatewayen gir i første omgang **enkle TCP/UDP-tjenester**, og skal kunne være **VPN-gateway** slik at andre protokoller nås uten å implementeres i gatewayen. |
| 16.11.2026 | PLS-en skal kjøre runtime, script-motor, CNC/motion-motor, visu-gateway og eventuelt edge-gateway som separate prosesser. Prisprofilen i Studio er fjernet (0.979.0). Eksterne data skal hentes av script-motoren. |
| 15.11.2026 | Visu-gatewayen er alltid en egen prosess og bare lesende ([HMI-KOMMUNIKASJON.md](HMI-KOMMUNIKASJON.md)). |
