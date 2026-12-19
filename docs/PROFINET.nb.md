# PROFINET i Procerion (ROADMAP F5)

English: [PROFINET.md](PROFINET.md).

Besluttet 7. desember 2026. Procerion-runtimen skal være **PROFINET IO-controller** og lese og
skrive I/O på PROFINET IO-enheter (fjern-I/O-koblere, frekvensomformere, målere), på samme måte
som den bruker Modbus-koblere og EtherCAT i dag. Første labenhet er **WAGO 750-375**
(PROFINET IO-kobler) med **750-495** (3-fase effektmåling).

Arkitekturen følger [FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md): PROFINET er en
**bussdriver** (`procerion-profinet`, egen prosess, `drivers/profinet/`), enhetene beskrives i
katalogformat 3 (`[identity.profinet]`, `[communication.profinet]`), og prosessdataene går i
det delte prosessbildet (`procerion-driver::image`) som runtimen leser i hver scan.

## Lisens og kilder

Alt er egen kode. Vi skriver protokollen selv ut fra offentlige beskrivelser (DCP, DCE/RPC,
RT-rammeformatet) og observasjoner med Wireshark i laben. Ingen kode kopieres fra andre stakker:
p-net (GPL/kommersiell), Wiresharks dissektor (GPL) og CODESYS brukes bare som kunnskapskilde,
på samme måte som wago-kbus-daemon. IEC 61158-6-10 / 61784-2 er ikke fritt tilgjengelig; der vi
mangler detaljer, merkes det i koden og verifiseres mot enheten.

## Trinn

| Trinn | Innhold | Status |
| --- | --- | --- |
| P1 | **DCP**: Identify (finne enheter), Get, Set navn og IP, Signal (blinke). Driveren svarer `bus.scan`; kommandolinjeverktøy for igangkjøring | Ferdig (driver 0.1.0, 7.12.2026) |
| P2 | **DCP fra Studio**: ny forespørsel i driverkontrakten og plugin-API-et (`bus.configure`), «Navngi enhet …»/«Sett IP …»/«Blink» i enhetsvisningen, PROFINET-linje i nettverksvisningen med skanning gjennom runtimen | Ferdig (Studio 0.999.219, runtime v0.46.0, adapter 0.9.33, driver 0.2.0, API v1.28) |
| P3 | **GSDML-import** til katalogformat 3: DAP (`vendor_id`, `device_id`), moduler og submoduler med ident-numre, I/O-lengder, parametre (`RecordDataList`) | Ferdig (driver 0.3.0, Studio 0.999.220, katalog v3.3.0 med 750-375) |
| P4 | **Oppstart (CM over DCE/RPC/UDP 34964)**: Connect (AR, IOCR-er, Expected Submodules), Write Record (parametre), PrmEnd, ApplicationReady fra enheten, Release | Ferdig mot simulert enhet (driver 0.4.0, katalog v3.3.1, Studio 0.999.221); labtest gjenstår |
| P5 | **Syklisk RT-data (klasse 1)**: rammer med FrameID per IOCR, send-syklus (1–512 ms, start 4–32 ms), IOPS/IOCS per submodul, DataStatus, vakthund (enheten svarer ikke innen n sykluser → `lost`) | Ferdig mot simulerte enheter (driver 0.5.0, runtime v0.47.0); labtest gjenstår |
| P6 | **Alarmer og diagnose**: Alarm-CR (RTA), prosess- og diagnosealarmer i status og scope-merker, Read Record for diagnose, modulavvik (Expected vs. Real) | Ferdig mot simulert enhet (driver 0.6.0, runtime v0.48.0); labtest gjenstår |
| P7 | **Studio**: adresser i enhetsvisningen etter driverens bilde, PROFINET-busser i `fieldbus.json`, stasjonsnavn fra prosjektet; senere «Les gjennom runtimen» (Real Identification), valg av submodul og parametre per modul | Første del ferdig (Studio 0.999.222, driver 0.7.0, runtime v0.49.0, katalog v3.3.2), «Les gjennom runtimen» ferdig (Studio 0.999.223, driver 0.8.0, runtime v0.50.0), valg av submodul ferdig (Studio 0.999.224), parametre per modul ferdig (Studio 0.999.226, driver 0.9.0, katalog v3.4.0); labtest gjenstår |

Ikke planlagt nå: IRT (krever maskinvare), MRP/redundans, Shared Device, PROFINET IO-device-rollen
(Procerion som enhet under en annen controller) og PROFIsafe.

## P1: DCP (ferdig)

DCP går rett på Ethernet (EtherType 0x8892), uten IP, og det er slik en ny enhet uten navn og
adresse finnes og navngis.

- `drivers/profinet/src/dcp.rs`: rammer og blokker (Identify mot multicast `01:0e:cf:00:00:00`
  med FrameID 0xFEFE/0xFEFF, Get/Set unicast med 0xFEFD), tolking av svar til `Identity` (navn,
  leverandørtekst, VendorID/DeviceID, rolle, IP/maske/gateway med BlockInfo), kontroll av
  stasjonsnavn (1–240 tegn, deler på 1–63 av a–z, 0–9 og `-`, ikke `port-nnn`, ikke som en
  IP-adresse) og IP-innstilling, svarkoder fra Control/Response.
- `controller.rs`: `identify` (alle eller etter navn; svarene sorteres med navngitte først),
  `find` (MAC-adresse eller nåværende navn), `read`, `set_name`, `set_ip`, `signal`; Get/Set
  prøves tre ganger med 1 s venting og nytt Xid.
- `link.rs`: rå socket (`AF_PACKET`, EtherType 0x8892, multicast-medlemskap) på Linux, krever
  CAP_NET_RAW (root). På andre systemer, og i tester, brukes nettverket `simulated` (`sim.rs`),
  med en fabrikkny 750-375 og en navngitt enhet. Device-ID-ene i simuleringen er oppdiktet;
  de ekte kommer fra GSDML-filene.
- Driverkontrakten: `scan` gir `ScanResult` med identitetsnøklene `vendor_id`, `device_id`,
  `name_of_station`, `mac`, `role`, `ip`, `mask`, `gateway` (disse blir `[identity.profinet]`
  i katalogen) og `label` = leverandørteksten. `start` svarer foreløpig med feilstatus.

Kommandolinjen (som root på PLS-en; `--temporary` gir navn/adresse som varer til strømmen går):

```text
procerion-profinet identify --interface br0
procerion-profinet set-name 00:30:de:xx:xx:xx ahu-1 --interface br0
procerion-profinet set-ip ahu-1 192.168.10.60 255.255.255.0 --interface br0
procerion-profinet signal ahu-1 --interface br0
procerion-profinet read ahu-1 --interface br0
```

På PFC200 er X1 og X2 som standard i broen `br0`; DCP på `br0` går ut på begge portene.
Labskriptet installerer driveren i `drivers/profinet/` ved siden av EtherCAT-driveren.

## P2: DCP fra Studio (ferdig)

- Plugin-API v1.28: `bus.configure` (`ConfigureRequest {protocol, interface, device, action}`,
  `action` = `name {name, permanent}`, `ip {ip, mask, gateway, permanent}` eller `signal`;
  svar `{protocol, message, device}` der `device` er enheten lest på nytt), evnen
  `capabilities.configure` (protokollene). Bare en brukers pålogging, ikke HMI-gatewayens.
- Driverkontrakten: forespørselen `configure` → hendelsen `configured`; manifestet sier det med
  `actions = ["configure"]`. Runtimen avviser, som ved skanning, mens bussen kjører med programmet,
  og logger hvem som endret hva.
- Studio: nettverksvisningen får PROFINET-linjen når runtimen har driveren, og knappen
  «PROFINET: finn og navngi enheter …» åpner vinduet `bus_devices.rs`: nettverkskort (standard
  `br0`), skanning, tabell (navn, IP, enhet, leverandør/enhets-ID, MAC), og for valgt enhet
  «Sett navn», «Sett IP» (med maske og gateway), «Behold etter strømbrudd» og «Blink». Navn eller
  adresse som en annen enhet på nettet allerede har, sperres.

## P3: GSDML-import (ferdig)

- `drivers/profinet/src/gsdml.rs` leser GSDML V2.x (quick-xml, egen kode etter skjemaets
  elementnavn): `DeviceIdentity` (VendorID, DeviceID), `DeviceAccessPointItem` (ident,
  `PhysicalSlots`, `MinDeviceInterval`, `IOConfigData`, `SendClock`/`ReductionRatio` fra
  grensesnittet, egne submoduler inkl. grensesnitt 0x8000 og porter, `UseableModules`),
  `ModuleItem` med `VirtualSubmoduleList` eller `UseableSubmodules` → `SubmoduleList`
  (GSDML 2.3+), `IOData` (byte per datatype; ukjent type gir feil med navnet), og
  `ParameterRecordDataItem` med standardbytene regnet fra `Const` og `Ref` (`DefaultValue`,
  big-endian, `Bit`/`BitArea`). Tekster fra `PrimaryLanguage` (engelsk `Language` under).
  Filene kan være ISO-8859-1 (WAGOs er det) eller UTF-8.
- `UseableSubmodules`: `FixedInSubslots` = alltid med, `UsedInSubslots` = forhåndsvalget
  (`use = "default"`), resten er alternativer for samme subslot (`use = "alternative"`), f.eks.
  750-430 som 1, 2 eller 4 byte eller uten data. P4/P7 velger én per subslot.
- `procerion-profinet gsdml FIL` gir et sammendrag; `--dap ID|bestillingsnummer --catalog` skriver
  `[identity.profinet]` og `[communication.profinet]` for katalogformat 3 (beskrevet i
  procerion-devices/FORMAT.md). Dette er det P4 bruker til Expected Submodules og Write Record.
- Studio: `Catalog::by_identity` godtar `device_id` (som EtherCATs `product_code`), så en
  PROFINET-skanning finner katalogoppføringen; vinduet «finn og navngi enheter» viser den.
- Testene bruker en syntetisk GSDML (`drivers/profinet/tests/synthetic-gsdml.xml`) med oppdiktede
  numre. WAGOs filer ligger i `3rd-party/WAGO-Device-Description-PROFINET/` (ikke i git); alle sju
  (750/753 GSDML 2.32/2.33/2.43, 765 2.35/2.43, switchene 852 2.33/2.44) leses helt, med katalog for
  hvert tilgangspunkt (`a_makers_file_is_read_whole`, ignorert, `PROCERION_GSDML`=filen).
- Katalog v3.3.0 (procerion-devices): `buses/profinet.toml` (controller → device), 750-8212 har porten
  `profinet`/`controller`, og `750-375.toml` har tabellene fra GSDML-V2.43 (VendorID 0x011D,
  DeviceID 0x02EE, tilgangspunkt DIM 41 = firmware 11/V02.08, ident 0x0B000177, 369 moduler, 434 KB;
  Studio tåler nå 1 MiB per katalogfil). Hele 750/753-familien har samme DeviceID; firmware skiller
  tilgangspunktene (DIM 1–48: FW 06–11, 750-375/377, /025-000, PE-DAP). P4 må lese enhetens faktiske
  tilgangspunkt (Real Identification) og velge riktig DIM; labenhetens firmware er ukjent.
  Bestillingsnumrene i filen er `75x-NNN` (gjelder 750- og 753-modulene), 750-495 heter `75x-495`.
- Fra katalog v3.7.0 (Studio 0.999.258) publiserer katalogen bare egne data: `750-375.toml` beholder
  portene og `[identity.profinet]`, så skanningen kjenner igjen kobleren, og tabellene over kommer fra
  brukerens egen GSDML-fil: Modulkatalog → «Importer GSDML-fil …», velg tilgangspunktet, «Legg til i
  egne enheter». Studio skriver katalogens oppføring med filens tabeller som egen enhet. Uten den
  stopper planleggingen med en melding om hvor filen importeres.
- En PROFINET-kobler med adresseområde stopper bygget med forklaring til P4–P5 finnes.

## P4: oppstart av AR (ferdig mot simulert enhet)

- `rpc.rs`: DCE/RPC uten forbindelse over UDP 34964 (80 byte hode, `drep` lest begge veier, sendt
  little-endian), PNIO-grensesnittene (enhet DEA00001-…, kontroller DEA00002-…), objekt-UUID
  DEA00000-6C97-11D1-8271-<instans><DeviceID><VendorID>, NDR-argumentene rundt blokkene, PNIO-status
  i klartekst (`status_text`). Fragmenter sendes uten FACK og settes sammen ved mottak.
- `cm.rs`: `Plan` (identitet, instans, stasjonsnavn, kontrollerens navn/MAC, send clock ×
  reduction ratio, vakthund, moduler med submoduler og parametre), `layout` (inndata-rammen:
  data + IOPS for submoduler med inndata eller uten data, så IOCS for utdata; utdata-rammen
  motsatt; minst 40 byte), Connect-blokkene (ARBlockReq, to IOCRBlockReq, AlarmCRBlockReq,
  én ExpectedSubmoduleBlockReq per modul), svaret (`Connected`: AR, rammenumre, `ModuleDiff` i
  klartekst), Write-hode (64 byte), PrmEnd/ApplicationReady/Release, I&M0 og RealIdentificationData.
- `ar.rs`: `Rpc` (én UDP-socket for egne kall og enhetens tilbakekall, port 34964 på PLS-en; gjentak
  hvert sekund, fire forsøk), `Ar::establish` (Connect → parametre etter TransferSequence →
  PrmEnd → venter opptil 20 s på ApplicationReady og svarer Done), `release`, `read_implicit`.
- `plan.rs`: `plan(identity, communication, plasseringer, innstillinger)` fra katalogens tabeller
  (samme JSON som fieldbus.json): modul etter GSDML-ID, bestillingsnummer eller artikkel
  (`750-430` finner `75x-430`), submodul etter navn eller ident der modulen har alternativer, ellers
  forhåndsvalget; plass sjekkes mot `slots`; syklus = minste send clock × reduction ratio ≥ ønsket.
- `sim_device.rs`: simulert enhet på UDP (Connect med modulavvik, Write, PrmEnd og så
  ApplicationReady til kontrolleren, Release, I&M0, RealIdentificationData).
- Kommandolinjen: `modules <navn|mac> [--gsdml FIL]` leser I&M0 (firmware) og de faktiske modulene
  uten AR og navngir tilgangspunkt (DIM) og moduler fra GSDML; `connect <navn|mac> --gsdml FIL
  [--dap DIM] --module 1=750-430 … [--cycle-ms 4] [--hold s]` kjører en hel oppstart og Release (uten
  `--dap` leses tilgangspunktet fra enheten først). `--interface simulated` kjører begge mot den
  simulerte enheten.
- Uten syklisk data (P5) slipper en ekte enhet AR-en når vakthunden går ut, så `connect` prøver bare
  oppstarten.

Valgt uten standarden, sjekkes i laben: `AR_PROPERTIES` 0x00000011 (aktiv, parameterserver =
CM-initiator, legacy oppstart), `RT_CLASS_1` (IOCRProperties 1, rammenumre 0xC000-området), alarm-CR
med RTA-tidsavbrudd 100 ms og 3 forsøk, kontrollerens objekt-UUID (instans 1, enhet 1, leverandør 0;
Procerion har ingen PROFINET-leverandør-ID), enhetens instans fra `ObjectUUID_LocalIndex` (WAGO: 0).

## P5: syklisk RT-data (ferdig mot simulerte enheter)

- `rt.rs`: RT-rammen (klasse 1): VLAN-merke prioritet 6 (som `IOCR_TAG` i Connect), EtherType
  0x8892, FrameID, data fylt til minst 40 byte, syklusteller (steg = send clock × reduction ratio,
  i 31,25 µs), DataStatus (primær, gyldig, RUN, ingen stasjonsfeil = 0x35) og TransferStatus.
  Mottak tar rammer med og uten VLAN-merke. `status_text` forklarer en DataStatus.
- `cyclic.rs`: én tråd sender hver AR sin utgangsramme hver syklus og tar imot enhetens
  inngangsramme (etter FrameID og avsenderens MAC). Rammene går fra Connect (ellers slipper enheten
  AR-en under parametreringen); IOPS/IOCS er «bad» til ApplicationReady og «good» etter.
  `Peer::inputs`/`set_outputs`: alle submodulers data etter hverandre i slot-rekkefølge (fra P7 på sin bredde, tall snudd), uten
  statusbyte. Vakthund: ingen inngangsramme på vakthundtiden (minst 100 ms; 3 s for første ramme
  etter ApplicationReady) gir `lost`. Submoduler med IOPS «bad» og en DataStatus med feil står i
  statusteksten.
- `bus.rs`: driverkontraktens `start`. Hver enhet i `fieldbus.json`-bussen har `address`
  (stasjonsnavnet; ellers enhetens navn), `identity` og `communication` (katalogens
  `[identity.profinet]`/`[communication.profinet]`) og `modules` (nytt felt i runtime v0.47.0:
  `[{"slot": 1, "module": "75x-430", "submodule": …}]`). Inngangene ligger fra `input_offset` og
  utgangene fra `output_offset` i prosessbildet (uten forskyvning: etter forrige enhet); overlapp,
  to like stasjonsnavn eller for lite bilde stopper bussen med forklaring. DCP finner enheten etter
  navnet (sjekker leverandør- og enhets-ID, krever IP), så oppstart som i P4. En enhet som er tapt
  eller ikke kommer opp, prøves igjen (5 s; 1 s etter tap), én per bussyklus, mens de andre fortsetter.
  Status `online` når alle er i datautveksling uten feil, `lost` når noen er det, ellers `error`;
  meldingen er «N of M devices in data exchange: …». Ved stopp sendes Release til hver enhet.
- Linux: raw-socketen for 0x8892 får en søster for 0x8100, fordi et VLAN-merke kjernen ikke
  fjerner gjør at rammen ikke når en socket bundet til 0x8892.
- Vakthunden i Connect er 10 sykluser (40 ms ved 4 ms): rammene kommer fra en vanlig tråd.
- Kommandolinjen: `connect … [--outputs HEX] [--hold s]` holder AR-en med syklisk data (minst 1 s),
  utgangene er alle submodulers byte i slot-rekkefølge, og viser rammer ut/inn og inngangene til slutt.
- Den simulerte enheten (`--interface simulated`, og `interface: "simulated"` på bussen) sender
  inngangsrammer fra Connect, gir utgangene tilbake som innganger (alle utgangsbyte inn i
  inngangsbytene, slot-rekkefølge) og slipper AR-en når utgangsrammene uteblir.
- Studio lager PROFINET-busser i `fieldbus.json` fra P7.

## P6: alarmer og diagnose (ferdig mot simulert enhet)

- `alarm.rs`: RTA over lag 2 (FrameID 0xFC01 høy prioritet / 0xFE01 lav, VLAN-merke 0xC000/0xA000
  som i AlarmCRBlockReq): DATA/ACK/NACK/ERR med alarmendepunkter og sekvensnumre (15 bit, første
  sendt 0, «ingen sendt» 0xFFFF, «ingen mottatt» 0xFFFE; egen teller per prioritet, `Transport`).
  AlarmNotification (type, API, slot, subslot, identer, AlarmSpecifier, kanaldiagnose 0x8000/0x8002/
  0x8003 eller produsentdata) og AlarmAck (0x8001/0x8002, samme felt + PNIO-status). DiagnosisData
  (0x0010, versjon 1.0 og 1.1) fra Read Record. Tekster for alarmtyper og kanalfeil (kortslutning,
  brudd, over-/underspenning …), retning, vedlikehold og kommer/går.
- `cyclic.rs`: alarmrammer behandles i den sykliske tråden: transport-ACK straks, alarmen legges
  til `Peer::alarms`, AlarmAck sendes som DATA og gjentas hvert 100 ms (RTA-tidsavbrudd, 3 forsøk) til
  enheten kvitterer. En ERR-PDU (enheten avbryter AR-en) gir `lost` med PNIO-statusen i teksten.
- `Ar::read` (Read, opnum 2, i AR-en) og `Ar::diagnosis` (indeks 0xE00A, hele AR-en, kanalkoding).
- `bus.rs`: hver alarm går til runtimen som driverhendelsen `alarm`; etter diagnose-, trekk-,
  plugg- og «diagnose borte»-alarmer leses diagnosen på nytt. Statusteksten viser modulavvik fra
  Connect og gjeldende diagnose; bussen er `online` så lenge alle enheter er i datautveksling.
- Runtimen (v0.48.0): `IoAdapter::take_events`, `DriverIo` samler alarmhendelsene (maks 64), og
  skannesløyfen setter dem som alarmmerker (A) i skopet og den svarte boksen.
- `connect` viser alarmer som kommer mens AR-en holdes, og diagnosen til slutt.
- Den simulerte enheten sender alarmer en test legger i kø, kvitterer AlarmAck og svarer på 0xE00A.

Valgt uten standarden, sjekkes i laben: sekvensnummerreglene over, at prosessalarmer kommer på høy
prioritet (AlarmCRProperties 0), og at 0xE00A godtas med slot 0/subslot 1 i lesehodet.

## P7: Studio, første del (ferdig mot simulerte enheter)

- **Byte-rekkefølge og plass i bildet** (driver 0.7.0): PROFINET sender tall med høy byte først
  (WAGOs DIM 41 er fast «Big Endian (MOTOROLA)»). Katalogen (v3.3.2) har nå `input_types`/
  `output_types` per submodul der et dataelement er et tall på mer enn én byte (GSDML-typen per
  element, `OctetString[n]` med lengde). Driveren snur slike tall til runtimens rekkefølge
  (little-endian) i prosessbildet og legger submodulens data på et multiplum av det bredeste tallet
  (høyst 4), så `%IW`/`%ID` treffer. Uten typer står bytene som de er. `Plan::image` gir plassene,
  `Peer::inputs`/`set_outputs` bruker dem. En enhet uten forskyvning i `fieldbus.json` starter på
  det multiplumet den trenger; en forskyvning som ikke passer, stopper bussen med forklaring.
- **Adresser i enhetsvisningen**: `io_addresses::profinet_layout` regner som driveren: submodulene
  i slot-rekkefølge (hodets egne først), per subslot den faste, ellers forvalgt (`use = "default"`),
  ellers første. Digitale moduler gir kanalene som bit fra modulens første byte (750-430: én byte, ikke
  pakket sammen med naboene som på Modbus-kobleren), analoge moduler med bare 16-bits tall én INT per
  kanal på `%IW`, andre moduler sine byte (`In`/`Out`). En modul katalogen ikke har (uten oppgitt
  størrelse) gjør adressene etter den ukjente. `device_view::packing`/`station_layout`/
  `items_at_packed` brukes av stasjonsvisningen, angre/flytt, områdesjekken, flytting av
  deklarasjoner og modulportene i FBD.
- **`fieldbus.json`**: en PROFINET-kobler med eget adresseområde går til driveren med `address` =
  stasjonsnavnet, `identity`/`communication` fra katalogen, `modules` = `[{slot, module}]` med
  katalogens modul-ID (Studio finner modulen etter ID, hele modellen eller artikkelnummeret;
  `75x-NNN` gjelder 750/753, og varianter i parentes som `75x-455(/0..-000)` regnes bort, også i
  driveren) og `interface` fra koblerens nettverkskort. Bygget
  stopper når katalogen mangler PROFINET-tabellene, en modul ikke finnes i dem, to koblere får samme
  stasjonsnavn eller området ikke starter på et multiplum av 4 (feltet runder ned til 4).
- **Stasjonsnavnet** er koblerens navn i prosjektet med små bokstaver (`io_topology::station_name`:
  «Tilluft Øst» → `tilluft-ost`, æøå omskrevet, andre tegn til bindestrek, «port-xxx» og IP-lignende
  navn får `io-` foran, høyst 63 tegn). Det står i enhetsvisningen. Finn-og-navngi-vinduet viser
  hvilken kobler en enhet tilhører, tilbyr prosjektets navn under «Fra prosjektet», og sier hvilke
  koblere som ikke er funnet på nettverket.
- **«Les gjennom runtimen»** (driver 0.8.0): `bus.scan` med stasjonsnavnet i `address` finner
  enheten med DCP og leser I&M0 og RealIdentificationData (0xF000) uten AR (`identify.rs`).
  Modulene navngis fra `communication`: etter modulens ident, datastørrelsen etter submodulenes
  identer. Svaret er én enhet med `name_of_station`, `order`, `serial`, `hardware`, `firmware`,
  `access_point` og `access_point_matches` i identiteten, og modulene med `position` = slot og
  `label` = katalogens modul-ID (identen i hex når katalogen ikke har den). Uten `address` er
  skanningen som før (DCP Identify av nettet). Studio (`profinet_reading`, `profinet_compare`,
  `model_from_order`) viser en linje om enheten, avvik per plass, og «Bruk kobleren sin
  modulliste» (en prosjektmodul som er samme katalogmodul beholdes, så 753 forblir 753). Som andre
  skanninger avvises den mens programmets PROFINET-buss kjører.
- **Valg av submodul** (Studio 0.999.224): der en modul har flere submoduler for samme subslot
  (`use = "alternative"`, f.eks. 750-430 som «8DI», «8DI (+ 8 BIT I)» eller «8DI (+24 BIT I)»), viser
  enhetsvisningen «Submodul» ved modulknappene for valgt modul. Valget lagres på modulen i prosjektet
  (`submodule` = identen fra katalogen, tomt = forvalgt), følger modulen når den flyttes, kan angres,
  og går til driveren som `submodule` i `fieldbus.json` (driveren tok det allerede, se `plan.rs`).
  Adressene regnes med det valgte: en digital modul med mer data enn kanalene får bytene etter
  kanalene som raden `In`/`Out`, og modulene etter flytter seg. En submodul modulen ikke har,
  stopper bygget. Kontrollert med WAGOs GSDML: `connect … --module 1=750-430:0x45000003 --module
  2=750-455` gir 12 inngangsbyte, som Studio.
- **Parametre per modul** (Studio 0.999.226, driver 0.9.0, katalog v3.4.0): GSDML-leseren tar med innstillingene i
  hver parameterpost (`Ref` som er synlige og kan endres, av typene Bit, BitArea, Unsigned8/16/32 og Integer8/16/32):
  navn, menyen de står i (`MenuList`, f.eks. en kanal), byte, bit, bitbredde, standardverdi, `AllowedValues` og
  verdinavnene (`ValueList`). Katalogen har dem i `[communication.profinet.fields]`, hver liste én gang (posten
  viser til den med `fields`), og verdinavnene i `[communication.profinet.values]`; 750-375-filen er 1,2 MB
  (Studio tåler nå 4 MiB per katalogfil). Andre innstillinger beholder standardbytene.
- Enhetsvisningen: «Parametre …» for valgt modul og «Koblerparametre …» for kobleren selv (f.eks. «Response to
  PROFINET IO failure», webserver av/på). Vinduet viser innstillingene per post og meny, nedtrekk der GSDML navngir
  verdiene, avkrysning for bit, tallfelt med tillatt område ellers; endrede står i fet skrift med ↺ tilbake til
  standard, og en meny med endringer åpner seg selv. Bare endringer fra standard lagres i prosjektet
  (`parameters` på modulen og på kobleren: subslot, post, byte, bit, verdi). Modulenes endringer kan angres
  (én angring per serie i samme modul). Bytte av submodul beholder innstillingene den nye har.
- Bygget fyller endringene inn i standardbytene og sender postene i `fieldbus.json` som `records`
  (`[{"subslot", "index", "data"}]`) på modulen, kobleren som plass 0 (`{"slot": 0, "records": […]}`). En innstilling
  katalogen ikke har, eller en verdi den ikke tillater, stopper bygget med navnet. Driveren (`plan.rs`,
  `RecordData`) skriver de bytene i stedet for katalogens og sjekker post og lengde. Kommunikasjonstabellene i
  `fieldbus.json` har nå bare modulene kobleren bruker og ikke tekstene (`profinet_parameters::for_driver`).
- Studio deler kommunikasjonstabellene mellom kallene (`Rc` per katalog og enhet) i stedet for å kopiere dem
  flere ganger per bilde.
- Driveren 0.9.0 kommer med runtimepakken; runtimen er uendret (v0.51.0). En PFC med runtime v0.51.0 får tilbud om
  «Nye bussdrivere tilgjengelig: profinet 0.8.0 → 0.9.0».

## Labtest P7 (når 750-375 er montert)

1. Installer runtimepakken (v0.49.0, driver 0.7.0) med labskriptet, eller oppdater fra Studio.
2. Hent katalog v3.7.0 i enhetsvisningen (Modulkatalog), og importer WAGOs GSDML-fil der
   («Importer GSDML-fil …», tilgangspunktet for koblerens fastvare, «Legg til i egne enheter»).
3. Legg til 750-375 i nettverksvisningen («+ Enhet …» på PROFINET-linjen), gi den navnet
   «Lab 375» og eget adresseområde, og legg inn modulene slik de står i racket.
4. Sjekk at stasjonsnavnet er `lab-375`. Åpne «PROFINET: finn og navngi enheter …», velg
   kobleren, velg `lab-375` under «Fra prosjektet», Sett navn, og gi den IP-adresse.
5. «Sett inn i Main» for kanalene, bygg og last opp. Statusen skal vise «1 of 1 devices in data
   exchange». Digitale innganger og utganger på adressene i enhetsvisningen.
6. En analog inngang (f.eks. 750-455 4–20 mA): verdien i Watch skal være riktig (ikke byte-byttet,
   12 mA ≈ 16383 hos WAGO), og ligge på `%IW` som enhetsvisningen viser.
7. Stopp programmet og trykk «Les gjennom runtimen» på kobleren: linjen viser 750-375 med serie og
   fastvare, og modullisten stemmer med racket (eller viser avvikene; prøv «Bruk kobleren sin
   modulliste» med en modul byttet).
8. Endre navnet på kobleren i Studio uten å navngi enheten på nytt: bygget går, men statusen sier
   at stasjonsnavnet ikke finnes; finn-og-navngi-vinduet melder kobleren som ikke funnet.
9. Velg «Submodul» «8DI (+ 8 BIT I)» på en 750-430, bygg og last opp: statusen skal fortsatt vise data
   exchange, modulene etter 750-430 flytter seg én byte, og verdiene i Watch stemmer (Studio
   0.999.224). Wireshark: inngangsrammen er én byte lengre.
10. Parametre (Studio 0.999.226, driver 0.9.0): slå på «Channel diagnosis» for kanal 1 på en 750-455 under
    «Parametre …», bygg og last opp, og trekk ut 4–20 mA-signalet: en diagnosealarm (A i skopet) og diagnosen i
    statusen. I «Koblerparametre …»: sett «Response to PROFINET IO failure» til en annen verdi og trekk nettverkskabelen
    – utgangene skal oppføre seg som valgt. Wireshark: Write-postene (indeks 16384) har de endrede bitene.

## 750-495-verdiene i programmet (Studio 0.999.227)

Biblioteket `libraries/wago-power/0.1.0` (MIT, i Studios bibliotekkatalog) har `FB_POWER_495`, skrevet fra
prosessbildet i den offentlige modulmanualen (750-495/040-00x, versjon 1.2.0): modulen sender fire 32-bits verdier
om gangen (minst signifikante byte først), valgt med samling 10 og fire måleverdi-ID-er i utgangsbyte 3–7.
Blokken spør etter seks grupper etter tur og tar en gruppe når modulen speiler samling og ID-er (inngangsbyte 3–7).
Den gir spenning L-N og L-L, strøm (også N), aktiv/reaktiv/tilsynelatende effekt per fase og sum, frekvens og
cos φ i SI-enheter (`Variant` 0 = 1 A, 1 = 5 A), statusbitene for faser og modul, og per steg statusen for L1, L2,
L3 og modulen (under-/overspenning, overstrøm, dreieretning). `FB_POWER_495_VALUES` gir fire valgfrie ID-er som
rå 32-bits ord (energi, maks/min, fasevinkel, overharmoniske). Bak 750-375 er modulens 24 byte en port: velg
modulen under «Module» på blokken i FBD, eller «Blokk» i enhetsoversikten. Studio kjenner 750-495 også uten
katalog (K-bus), og katalog v3.4.1 har den med blokken. Testet mot en simulert modul i
`crates/procerion-runtime/tests/wago_power.rs`; ikke mot ekte modul ennå. Registerkommunikasjon (COM = 1) og
Rogowski-varianten (/000-002) er ikke med.

Labtest: Main med `FB_POWER_495` på modulens adresse (enhetsvisningen viser den), bygg og last opp. `Power.Valid`
blir TRUE innen et sekund; `Voltage[1..3]` ≈ nettspenningen, og en kjent last (f.eks. 1 kW varmeovn på L1 med
strømtrafo) gir `ActivePower[1]` ≈ 1000 og `CosPhi[1]` ≈ 1. Bytt fase på strømtrafoen: effekten blir negativ.
Trekk L2: `ErrorL2` og `Undervoltage[2]`.

## Labtest P6 (når 750-375 er montert)

1. `procerion-profinet connect lab-375 … --hold 60` med en analog inngangsmodul som melder brudd
   (f.eks. 4–20 mA uten signal) eller en modul med diagnose slått på i parametrene: forventet
   «Alarm: slot N …: diagnosis: channel M: line break — appears» og «Diagnosis: …» til slutt.
2. Koble signalet til under `--hold`: alarmen med «— gone».
3. Trekk en modul fra K-bus-en på 750-375 under `--hold` (hvis kobleren tåler det): «submodule pulled»
   (eller «module pulled») og så «submodule plugged» når den settes inn.
4. Med bussen fra `fieldbus.json`: alarmen står som A-merke i skopet, og statusen i Studio viser
   diagnosen.
5. Wireshark (`pn_rt || pn_io`): se at enheten ikke gjentar alarmen (vår ACK og AlarmAck godtas).

## Labtest P5 (når 750-375 er montert)

1. Installer runtimepakken (v0.47.0, driver 0.5.0) med labskriptet.
2. `procerion-profinet connect lab-375 --gsdml GSDML-….xml --interface br0 --module 1=… --module 2=750-495
   --hold 30` (som root): forventet «Cyclic data every 4 ms …», LED-ene på kobleren går til
   datautveksling (BF slukker), og til slutt «N frames out, N in; inputs …» uten «lost».
3. Med en digital utgangsmodul i racket: `--outputs 01` (eller byten på riktig plass) tenner
   første utgang mens AR-en holdes.
4. Trekk nettverkskabelen under `--hold`: driveren skal melde vakthund/lost, og kobleren slår
   utgangene av (substitutt).
5. Se i Wireshark (filter `pn_rt || pn_io`) at rammene har VLAN-merke prioritet 6 og at
   syklustelleren går jevnt; noter jitter ved 4 ms og 1 ms.
6. Med en håndskrevet `fieldbus.json` (protokoll `profinet`, enheten med `modules`) i programpakken:
   statusen i Studio skal vise «1 of 1 devices in data exchange», og 750-495-verdiene ligger fra
   `input_offset`.

## Labtest P4 (når 750-375 er montert)

1. Kopier GSDML-filen til PFC-en (`scp …/GSDML-V2.43-wago-series750_753-20261101.xml admin@PFC:`),
   og installer runtimepakken med labskriptet (driver 0.4.0 i `drivers/profinet/`).
2. `procerion-profinet modules lab-375 --gsdml GSDML-….xml --interface br0` (som root): I&M0 viser
   firmware, slot 0 skal vise hvilken DIM enheten er, og hver plass modulen (`75x-430` osv.).
3. `procerion-profinet connect lab-375 --gsdml GSDML-….xml --interface br0 --module 1=… --module 2=750-495`
   med modulene i den rekkefølgen racket har dem. Forventet: «Connected», «… parameter records
   written», «PrmEnd done», «ApplicationReady», så Release (eller at enheten allerede har sluppet AR-en).
4. Ta opp med Wireshark (filter `pn_io || pn_dcp || dcerpc`) og send meg opptaket ved feil;
   PNIO-statusen i meldingen (f.eks. «Connect error DB 81 …») sier hvilket felt enheten ikke likte.
5. Med én modul feil plassert skal meldingen si «Not as expected: slot N: wrong module …».

## Labtest P1–P2 (når 750-375 er montert)

1. Koble 750-375 til samme nett som PFC-en (X1 eller X2), med 750-495 og endemodul.
2. `su -c "cd ~/procerion && drivers/profinet/procerion-profinet identify --interface br0"`:
   kobleren skal stå med MAC-adresse, leverandørtekst og WAGOs VendorID (0x011D ventes), uten
   navn (eller med navnet fra DIP-bryteren, se manualen) og uten IP.
3. `signal <mac>`: lysdiodene på kobleren blinker.
4. `set-name <mac> lab-375` og `set-ip lab-375 192.168.10.61 255.255.255.0`, deretter
   `identify` igjen: navn og adresse står; etter strømbrudd er de der fortsatt (permanent).
5. Ta opp trafikken med Wireshark (filter `pn_dcp`) og legg fangsten i
   `integrations/wago-750-375/` (committes ikke), så P2–P5 kan sjekkes mot ekte svar.
6. Fra Studio (runtime v0.46.0 på PFC-en, oppdater fra Studio): Enhetsvisning → nettverksvisning →
   «PROFINET: finn og navngi enheter …» → Skann, velg kobleren, Blink, Sett navn, Sett IP.
7. Noter DeviceID og leverandørteksten: de trengs i katalogbeskrivelsen sammen med GSDML-filen
   fra WAGO (lastes ned fra wago.com, legges i `3rd-party/`, committes ikke).

## Opprinnelig skisse for P4–P5

- Driveren får `fieldbus.json`-bussen med enhetene (navn, IP, DAP og moduler fra katalogen),
  sjekker med DCP at hver enhet har riktig navn og IP (setter IP hvis prosjektet sier det),
  og starter AR-en med Connect.
- Etter ApplicationReady sendes utgangsrammer og leses inngangsrammer i bussyklusen; hver
  enhets I/O ligger i sitt område av prosessbildet, med IOPS «good» bare når runtimen kjører
  og «bad» ved stopp/nødstopp (utganger av, som for K-bus og Modbus).
- Mister enheten sin AR (ingen rammer innen vakthundtiden), blir status `lost`, inngangene
  beholder siste verdi, og driveren kobler til på nytt.
