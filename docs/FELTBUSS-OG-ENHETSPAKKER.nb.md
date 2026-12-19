# Feltbuss og enhetspakker

English: [FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md).

Plan vedtatt 26.11.2026. Målet er at Procerion skal kunne bruke I/O og feltenheter fra mange
produsenter og over mange protokoller (Modbus TCP/RTU, EtherCAT, EtherNet/IP, BACnet, senere
PROFINET, IO-Link og andre), valgt fra en katalog, skannet og sammenlignet med prosjektet slik
WAGO 750-362 og K-bus fungerer i dag. Fundamentet legges først; protokollene kommer etter.

Dokumentet bygger på [INTEGRASJONER.md](INTEGRASJONER.md) (ingen leverandørkode i Studio),
[ENHETSKATALOG.md](ENHETSKATALOG.md) (katalogformat 2: busser, porter, roller),
[SIGNALBUSS.md](SIGNALBUSS.md), [PLS-PROSESSER.md](PLS-PROSESSER.md) og
[PLUGIN-API.md](PLUGIN-API.md).

## Utgangspunkt

Det som fungerer godt med WAGO, og som skal gjelde for alle:

1. Enheten velges fra katalogen og legges i enhetsvisningen med moduler i spor.
2. Runtimen skanner bussen (K-bus, 750-362s modulliste) og Studio sammenligner med prosjektet.
3. Kanalene får PLS-adresser og variabler i en GVL; Watch, force og HMI bruker dem.
4. Runtimen eier bussen: syklisk utveksling, watchdog, utganger av når noe stopper, status.

I dag ligger punkt 2 og 4 som WAGO-kode i runtimen (`kbus.rs`, `modbus_io.rs`) og deler av punkt
1 og 3 som WAGO-tabeller i Studio (`io_addresses`, `Coupler::wago()`). Katalogen (format 2) kjenner
allerede busser som EtherCAT, Modbus TCP, Weidmüller u-remote og Phoenix Inline, men den
beskriver bare hvordan enheter henger sammen, ikke hvordan man snakker med dem.

## Tre byggesteiner

| Byggestein | Hva den er | Kode? | Eksempel |
|---|---|---|---|
| **Enhetsbeskrivelse** | Data om én enhet: identitet, porter, prosessbilde, moduler, parametre, diagnose, hvordan den kjennes igjen ved skanning | Nei | Beckhoff EK1100, Omron NX-ECC203, WAGO 750-362, Nibe S1255 |
| **Bussdriver** | Programmet på PLS-en som snakker protokollen: skanner, utveksler data syklisk eller etter punkt, rapporterer status | Ja (egen prosess) | `procerion-ethercat`, `procerion-modbus`, `procerion-bacnet` |
| **Enhetspakke** | Det som installeres: beskrivelser for en produsent eller produktfamilie, eventuelt en bussdriver og hjelpesider | Kan inneholde driver | `org.procerion.ethercat` (driver + generelle beskrivelser), `com.beckhoff.io` (bare data) |

En enhetspakke er en vanlig pakke ([PAKKER-OG-APP-STORE.md](PAKKER-OG-APP-STORE.md)) med
`kind = "device"`. Beskrivelser er alltid data og kjøres aldri. Drivere er egne programmer som
runtimen starter, slik den starter KNX-gatewayen i dag (`services.rs`).

## Enhetsbeskrivelsen (katalogformat 3)

Format 3 utvider format 2. Alt som finnes i dag (porter, roller, tegning, beskrivelse, blokker)
blir stående. Nytt er en seksjon per protokoll enheten snakker:

```toml
article = "EK1100"
name = "EtherCAT Coupler"
category = "coupler"

[[port]]
bus = "ethercat"
role = "slave"
[[port]]
bus = "beckhoff-ebus"
role = "head"

[identity.ethercat]            # hvordan skanningen kjenner den igjen
vendor_id = 0x00000002
product_code = 0x044c2c52
revision = "any"

[process]                      # hvor dataene ligger
layout = "modules"             # modulene i spor bestemmer bildet (EtherCAT: PDO-er per terminal)

[diagnostics]
state = "ethercat-al"          # INIT/PREOP/SAFEOP/OP blir kvalitet og status
```

En modul (en EL-terminal, en 750-modul, en u-remote-modul) beskriver sine kanaler:

```toml
article = "EL1008"
category = "module"
[[port]]
bus = "beckhoff-ebus"
role = "module"

[identity.ethercat]
vendor_id = 0x00000002
product_code = 0x03f03052

[[channel]]                    # samme kanalmodell for alle produsenter
name = "DI{n}"
count = 8
direction = "input"
type = "BOOL"
[channel.ethercat]
pdo = 0x1a00
entry = "0x6000:{n}"
```

En feltenhet med registerliste (varmepumpe, ventilasjonsaggregat, energimåler) beskriver
punkter i stedet for moduler:

```toml
article = "S1255"
name = "Nibe S1255 bergvarmepumpe"
category = "field-device"
[[port]]
bus = "modbus-tcp"
role = "server"

[identity.modbus]
probe = { function = "input", address = 0, expect = "…" }   # valgfritt fingeravtrykk

[[point]]
name = "TurvannTemp"
description = "Turvannstemperatur BT2"
direction = "input"
type = "REAL"
unit = "°C"
[point.modbus]
function = "input"            # coil, discrete, input, holding
address = 5
format = "int16"              # int16, uint16, int32, uint32, float32
word_order = "big"
scale = 0.1
```

Felles for alle protokoller:

- **Kanalmodellen** (navn, retning, IEC-type, enhet, skalering, lese/skrive) er den samme. Studio
  lager adresser, GVL-variabler, Watch og HMI ut fra den uten å kjenne protokollen.
- **Identitet** er det skanningen sammenligner med. Hver protokoll har sin egen nøkkel:
  EtherCAT `vendor_id`/`product_code`/`revision`, EtherNet/IP `vendor_id`/`device_type`/
  `product_code`, BACnet `vendor_id`/`model_name`, Modbus et valgfritt fingeravtrykk eller
  produsentens modulliste (750-362: 0x2030).
- **Protokollseksjonen** (`[channel.ethercat]`, `[point.modbus]`, `[point.bacnet]`) er det eneste
  bussdriveren trenger utover kanalmodellen. Studio sender den videre uten å tolke den.

## Import fra produsentenes standardfiler

Produsentene beskriver enhetene sine i standardiserte formater. Studio får en importør per
format som lager format 3-beskrivelser, i en lokal katalog brukeren selv eier. Filene leses som
data og kjøres aldri; de distribueres ikke videre uten at lisensen tillater det.

| Protokoll | Standardfil | Innhold vi bruker |
|---|---|---|
| EtherCAT | ESI (XML, ETG.2000) | Identitet, PDO-er og oppstartsparametre (CoE init commands) |
| EtherNet/IP | EDS (ODVA) | Identitet, assemblies (inn/ut/konfig), tilkoblinger |
| PROFINET | GSDML (XML) | Identitet, moduler og submoduler (senere; plan i [PROFINET.md](PROFINET.md)) |
| BACnet | EDE (CSV-regneark) | Objekter, typer, enheter |
| IO-Link | IODD (XML) | Prosessdata, parametre (senere) |
| Modbus | Produsentens registerliste (CSV-mal fra Studio) | Punkter |

## Bussdriverne

Hver protokoll får én driver som runtimen starter når programpakken trenger den:

| Driver | Modus | Data til programmet | Merknad |
|---|---|---|---|
| Modbus (`procerion-modbus`) | Klient, syklisk eller per punkt | Koblere: prosessbilde. Feltenheter: signalbussen | 750-362 blir en koblerprofil, ikke spesialkode |
| EtherCAT (`procerion-ethercat`) | Master, syklisk med fast takt | Prosessbilde i delt minne | Egen nettverksport, rå Ethernet (CAP_NET_RAW). Egen master i Rust (`drivers/ethercat`), uten avhengigheter utover libc |
| EtherNet/IP (`procerion-eip`) | Scanner, implisitt I/O (klasse 1) og eksplisitte meldinger | Prosessbilde | ListIdentity for skanning. Egen implementasjon eller MIT-crate |
| BACnet/IP (`procerion-bacnet`) | Klient: Who-Is, ReadPropertyMultiple, WriteProperty, COV | Signalbussen | Egen implementasjon i Rust |
| K-bus (i runtimen) | Plattformens egen buss | Prosessbilde | Blir værende i runtimen for PFC200 |

Felles kontrakt mellom runtimen og en driver:

1. **Oppsett** kommer fra programpakken (`fieldbus.json`, erstatter dagens `io.json`): bussene,
   enhetene med beskrivelsene de bruker, og hvor dataene skal ligge (bildeforskyvning eller
   signalgruppe).
2. **Syklisk data** går gjennom en region i delt minne med samme format som signalbussen
   (`crates/bus`); scan-løkken kopierer den inn før tasken og ut etter, slik den gjør med K-bus.
3. **Punktdata** (BACnet, Modbus-feltenheter) går på signalbussen, med kvalitet og alder per
   signal, som KNX.
4. **Skanning**: driveren svarer på «hva henger på bussen?» med identiteter.
5. **Status og diagnose** per enhet (tilkoblet, tilstand, feil) meldes til runtimen og videre i
   `Snapshot.io` (Plugin-API, generalisert fra dagens `IoBus`).
6. **Sikkerhet**: når driveren mister kontakt eller runtimen stopper, settes utganger av der
   protokollen har en mekanisme for det (watchdog, EtherCAT SAFEOP, EtherNet/IP-tilkobling).

Lisens: driverne er egen kode i Rust under Sustainable Use License som runtimen; driverkontrakten
(`crates/driver`) er MIT ([LICENSING.md](../LICENSING.md)). GPL-stakker (for eksempel SOEM) brukes bare som
kunnskapskilde, aldri som kode.

### Driverkontrakten (`crates/driver`, `procerion-driver`, runtime v0.12.0)

- **Installasjon**: `<drivers>/<navn>/driver.toml` (`name`, `version`, `contract = 1`, `executable`,
  `protocols`) ved siden av programfilen. `drivers_dir` i runtime-konfigurasjonen, standard `drivers`
  ved siden av konfigurasjonen. Runtimen melder driverens protokoller i `capabilities.fieldbus`.
- **Meldinger**: én JSON-linje per melding. Runtimen skriver `scan`, `start` og `stop` på driverens
  stdin; driveren svarer `hello` (først), `scanned`, `status` og `error` på stdout. Stderr er driverens
  logg og går til runtimens logg. Siden runtime v0.48.0 kan en kjørende buss også sende
  `{"op":"alarm","device":…,"text":…,"raised":…}` (PROFINET-alarmer); runtimen logger den og setter et
  alarmmerke i skopet («gone: …» når noe forsvinner). Eldre runtimer logger bare at linjen var ukjent.
- **Prosessbilde**: en minnekartlagt fil per buss (`procerion_driver::image::SharedImage`) med inn- og
  utområde, hver med sekvenslås og atomiske 32-bits ord (samme mønster som signalbussen). Driveren
  skriver innganger og teller sykluser med tilstand; runtimen skriver utganger.
- **Miljø**: driveren får et rent miljø, bare `PATH`, det Windows trenger, og sine egne
  `PROCERION_<NAVN>_*`-variabler. Runtimens passord og nøkler følger aldri med.

## Skanning og sammenligning

Skanning gjøres der bussen er, altså på PLS-en, gjennom runtimen:

- Plugin-API v1.14 (planlagt): `bus.scan { bus }` gir en liste med identiteter og posisjon
  (EtherCAT: rekkefølge på linjen; EtherNet/IP og BACnet: adresse; Modbus: adresse og unit).
- Studio slår identitetene opp i katalogen og viser resultatet som i dag for WAGO:
  «finnes i prosjektet», «mangler i prosjektet», «annen modell», med «Legg til i prosjektet».
- Ukjente enheter vises med sin identitet, så brukeren kan importere beskrivelsen (ESI, EDS …).

## I Studio

- **Enhetsvisningen** blir generisk: «+ Enhet …» viser det katalogen tilbyr for bussen som er
  valgt (EtherCAT-master: EtherCAT-slaver; Modbus TCP-klient: Modbus-servere osv.), ikke en
  WAGO-knapp.
- **Kanaler og punkter** vises likt for alle protokoller, med adresse, type, enhet og variabel.
  «Sett inn i GVL» lager variablene, og kvalitet per enhet blir egne variabler.
- **Bussoppsett** (takt, nettverksport, adresse, unit, watchdog) kommer fra beskrivelsen og
  bussens egne felt, ikke fra kode i Studio.

## Faser

| Fase | Innhold | Bevis |
|---|---|---|
| **F0 Fundament** | Katalogformat 3 (identitet, kanalmodell, protokollseksjoner, punkter), `fieldbus.json` i programpakken, drivkontrakten i runtimen (start, delt minne, status), Plugin-API v1.14 `bus.scan` og generalisert `Snapshot.io`, generisk «+ Enhet …» i Studio. WAGO 750-362 og K-bus uttrykt som beskrivelser og profil, uten endret oppførsel | Alle dagens tester og laben går som før |
| **F1 Modbus** | `procerion-modbus` med koblerprofiler (750-362, Weidmüller UR20-FBC-MOD-TCP) og feltenheter med punktkart; CSV-import av registerlister | Test mot Modbus-simulator; en varmepumpe eller et aggregat |
| **F2 EtherCAT** | `procerion-ethercat` (master på Linux, egen port), ESI-import, skanning, PDO-er og oppstartsparametre | Beckhoff EK1100 med EL-terminaler og Omron-kobler i laben |
| **F3 EtherNet/IP** | Scanner med implisitt I/O, EDS-import, ListIdentity-skanning | En EtherNet/IP-kobler |
| **F4 BACnet/IP** | Klient med Who-Is, ReadPropertyMultiple, WriteProperty og COV, EDE-import, punkter på signalbussen | En BACnet-enhet eller simulator |
| Senere | PROFINET (GSDML), IO-Link (IODD), OPC UA, MQTT | – |

F0 er forutsetningen for resten og gjøres først.

### Status F0

| Steg | Innhold | Status |
|---|---|---|
| 1 | Katalogformat 3 i Studio (`device_catalog.rs`: `identity`, `communication`, `Channel`, `diagnostics`) og i `procerion-devices` v3.0.0 (`FORMAT.md`); 750-362 med registrene runtimen bruker som data; Beckhoff med E-bus, K-bus og EK1100 | Ferdig (Studio 0.999.77) |
| 2 | `fieldbus.json` i programpakken (runtime v0.10.0, `fieldbus.rs`): busser og enheter med produsent, artikkel og `communication` fra beskrivelsen; `io.json` leses fortsatt, en pakke har én av dem. Modbus-koblere kjøres med profilen fra beskrivelsen (`modbus_io::Profile`, 750-362 som standard); en protokoll eller enhetstype uten driver avvises ved opplasting med grunn. Oppstart av eksterne drivere og delt minne for syklisk data kommer med den første eksterne driveren (F1/F2) | Ferdig (runtime v0.10.0) |
| 3 | Plugin-API v1.14 (`crates/runtime/src/bus.rs`): `bus.scan` med `ScanRequest` (protokoll, adresse, unit, grensesnitt, `communication` fra beskrivelsen) og `ScanResult` (enheter med posisjon, adresse, identitet og moduler); evnene `fieldbus` og `scan`; `IoBus.name/state/message`. Runtimen skanner en Modbus-kobler (modullisten etter profilen) og melder `fieldbus: ["modbus"]`; adapteren videresender kallet | Ferdig (runtime v0.11.0) |
| 4a | «+ Enhet …» i enhetsvisningen med koblerne i katalogen, etter produsent (750-362 alene uten katalog). En kobler i prosjektet navngir beskrivelsen sin (`definition` = `org.procerion.<produsent>.<artikkel>`; 750-362 beholder `org.procerion.wago-750-362`), med nettverket og modulbussen fra portene. Studio lager `fieldbus.json` (produsent, artikkel, `communication` fra katalogen) og sender den til en runtime som melder `capabilities.fieldbus`, og alltid når en kobler `io.json` ikke kan navngi er med; ellers `io.json` som før. Enhetsvisningen varsler når den tilkoblede runtimen mangler driver for en protokoll. «Les gjennom runtimen» bruker `bus.scan` når runtimen kan (modullisten og bildestørrelsene, `identity.sizes`), ellers statusen | Ferdig (Studio 0.999.78) |
| 4b | Den direkte lesingen («Les fra kobleren») leser registrene enhetsbeskrivelsen oppgir (`io_addresses::CouplerRegisters` fra `[communication.modbus]`: størrelsesregistre og modulliste), så enhver Modbus-kobler med prosessbilde i katalogen kan leses; 750-362s registre uten beskrivelse. Modulstørrelsene kom allerede fra katalogen først; den innebygde WAGO-tabellen er reserve uten katalog | Ferdig (Studio 0.999.79) | F1–F4 kan deretter tas i den rekkefølgen
maskinvaren i laben tilsier.

### Status F1

Avvik fra planen: runtimen kjører Modbus-feltenhetene selv (i prosessen, som koblerne), og punktene
ligger i enhetens adresseområde i prosessbildet, ikke på signalbussen. Det gir faste adresser i
programmet, Watch, force og skop uten en egen prosess; en egen `procerion-modbus` kan komme senere
hvis mange enheter eller RTU-linjer krever det.

| Steg | Innhold | Status |
|---|---|---|
| 1 | Feltenheter med punkter: en katalogoppføring med `[[point]]` og en `modbus-tcp`-port kan legges til med «+ Enhet …». Studio legger punktene i enhetens område (hver verdi på et multiplum av sin størrelse, BOOL som bit i egne byte, `inout` = inngang og utgang med samme navn; STRING/ARRAY/TIME utelates med varsel), viser dem som rader med adresser (%IX/%IB/%IW/%ID/%IL) i enhetsvisningen, og sender dem med plass, skala og `[point.modbus]` i `fieldbus.json`. Området må starte på et multiplum av 8. Runtimen (`modbus_points.rs`, kilde `modbus_points`) leser inngangene i blokker per funksjon (`max_registers` ≤ 120, `max_gap`), skriver utganger bare når de avviker fra det enheten har (lest tilbake ved hver tilkobling; ingen periodisk skriving av hensyn til EEPROM), holder utgangene ved stopp, og melder online/lost/error i statusen. Formater bool, int16, uint16, int32, uint32, float32, ordrekkefølge big/little, bit i register | Ferdig (runtime v0.52.0, Studio 0.999.228) |
| 2 | Egen registerliste: «Generisk → Modbus TCP-enhet (egen registerliste)» under «+ Enhet …» (uten katalog), og «Importer registerliste (CSV) …» i enhetsvisningen (`field_list.rs`). Importen kjenner vanlige kolonnenavn (norsk og engelsk) og verdier (holding/4x/HR/FC 3, S16/U32 CDAB, R/W, skala som 0,1 eller 1/10), Modicon-adresser (40001 = holding 0) og lister som teller fra 1, gir IEC-navn og sjekker punktene med runtimens regler (linjenummer ved feil). Listen og leseinnstillingene (største lesing, hull, ordrekkefølge, FC16) lagres på enheten i prosjektet; eksport som CSV og som katalogens `[[point]]`-tabeller; en katalogenhet kan kopieres til egen liste | Ferdig (Studio 0.999.229) |
| 3 | Modbus RTU-feltenheter: «Generisk → Modbus RTU-enhet (egen registerliste)» med seriell port, unit, baud, paritet og stoppbit i enhetsvisningen (`SerialLine` på kobleren; endrede linjeinnstillinger følger de andre enhetene på porten). `fieldbus.json` får en buss `modbus-rtu` med `address` = porten og `line`; Studio avviser ulike innstillinger eller lik unit på én port. Runtimen (`modbus_points::Rtu`, `SharedLine`, `shared_line`): enhetene på én port deler én åpen port og tar én forespørsel om gangen; en stille enhet blir `lost` uten å lukke porten, en portfeil åpner den på nytt; en port kan ikke både være en RTU-linje i PLS-tjenestene og ha feltenheter. `capabilities.fieldbus` har `modbus-rtu` | Ferdig (runtime v0.53.0, Studio 0.999.230) |
| 4 | Weidmüller UR20-FBC-MOD-TCP (og -V2) som koblerprofil, fra manualen u-remote 1432790000/33. Katalogen v3.5.0 har kobleren og 81 moduler (`[process]` etter tabellen «Coupler-dependent data width» og `[identity.modbus] module_id` fra vedleggets ID-liste; for 4DI-N, 8DI-N-3W, 16DI-N og 16DI-N-PLC-INT gir tabellen størrelser som ikke stemmer med ID-ene, ID-ene er fulgt). `[communication.modbus]` har nye nøkler: `packing = "slot-order"`, `image_sizes = { out_bits, in_bits }`, `watchdog = { kind = "timer", … }`, `module_list = { kind = "identifiers", … }`. Studio legger modulene i slotrekkefølge, byte for byte, en modul på to byte eller mer på et helt register (`io_addresses::slot_layout`), og «Les fra kobleren»/«Les gjennom runtimen» sammenligner modul-ID-ene og forskyvningene kobleren melder (0x2A00, 0x2B00) med prosjektet. Runtimen (`modbus_io`): utganger fra 0x0800, bildelengder i bit fra 0x1010/0x1011, vakthunden 0x1120 (10 ms) holdes i live med en stigende flank på bit 0 i 0x1121 annenhver utveksling, en utløpt vakthund startes med bit 8 (0x1030 = 0, sjekket hvert sekund og når en skriving avvises), og 0x1120 = 0 ved stopp; statusen har hver moduls ID og plass. Antatt: hva en utløpt vakthund svarer på en skriving, og at en 1-byte-modul kan ta en ledig byte etter en modul med oddetall byte | Ferdig, ikke labverifisert (runtime v0.54.0, Studio 0.999.231) |

### Status F2

| Steg | Innhold | Status |
|---|---|---|
| 1 | Driverkontrakten (`procerion-driver`) og `procerion-ethercat` med skanning: egen EtherCAT-master (rammer og datagrammer, rå socket på Linux, simulert linje `simulated`) som teller slavene, gir dem stasjonsadresser og leser produsent, produktkode, revisjon, serienummer og AL-tilstand fra SII-EEPROM. Runtimen finner driverne, melder protokollene og sender `bus.scan` videre; Studio viser hva skanningen fant med navn fra katalogen (`Catalog::by_identity`) | Ferdig (runtime v0.12.0, Studio 0.999.86) |
| 2 | Kortlisten bak BK1120: mailbox (SM0/SM1 fra SII) og CoE SDO-opplasting (ekspedert og normal) av 0xF050 i PREOP; terminalene meldes som moduler (`DI 4 (0x8401)`, `KL3062`) | Ferdig (runtime v0.12.0, driver 0.1.0) |
| 3 | Syklisk prosessdata: driveren sjekker linjen mot prosjektet (produsent og produktkode fra katalogen, i rekkefølge), leser PDO-tildelingen over CoE (0x1C12/0x1C13; SII-lengdene uten CoE), setter SM2/SM3 og FMMU-er, tar slavene INIT→PREOP→SAFEOP→OP med gyldige utganger før OP, og kjører én LRW per syklus mellom det logiske bildet og det delte prosessbildet. Arbeidstelleren avgjør `online`/`lost`; en linje som er borte i 2 s settes opp på nytt. Runtimen starter driveren for en EtherCAT-buss i `fieldbus.json` som én I/O-kilde ved bussens første enhets adresseområde, og avviser skanning mens bussen kjører. Studio sender identiteten og nettverksgrensesnittet (feltet «Nettverksgrensesnitt» på EtherCAT-kobleren) | Ferdig (runtime v0.12.0, Studio 0.999.87) |
| 4 | Adresser bak BK1120 i Studio (layout `beckhoff-bk`), etter at laben har vist rekkefølgen i BK1120s prosessbilde. Beckhoffs MDP-ESI viser rekkefølgen (koblerens CouplerState/CouplerCtrl på 16 bit, så komplekse klemmer i slotrekkefølge med status-/kontrollbyte, fyllbyte og data, så digitale biter pakket), men ikke justeringen mellom gruppene (0xF00E/0xF00F uten standardverdi i filen); den må laben vise | Venter på lab |
| 5 | ESI-import og EL-klemmer bak EK1100: Studio leser ESI-filer (ETG.2000, `esi.rs`: enheter med identitet, nyeste revisjon per artikkel, standard-PDO-ene = de med `Sm` og oppføringene i rekkefølge) og lagrer valgte enheter som katalogoppføringer («Importer ESI-fil …» på en EtherCAT-kobler). EK1100 har `packing = "line-order"`: klemmene i slotrekkefølge, hver fra neste multiplum av sin justering (største 16/32/64-bits oppføring på byte), én rad per PDO-oppføring (BOOL som bit, felt på flere bit som én BOOL per bit, ord på helt ord som `%IW` med IEC-typen) (`io_addresses::ethercat_layout`); `fieldbus.json` får klemmene med identitet, byte og justering. Driveren 0.2.0 sjekker klemmene bak hver enhet, legger hver klemme på justeringen og tar prosessdata fra SyncM-typen i SII (klemmer uten mailbox har dem på SM0/SM1, ikke SM2/SM3). En EK1100 med klemmer må foreløpig være alene på linjen. Katalogen v3.6.0: EL1004, EL1008, EL1809, EL2004, EL2008, EL2809, EL3062, EL3064, EL4002, EL4004. Testet mot simulerte klemmer; oppstartsparametre (InitCmd) leses ikke ennå | Ferdig (Studio 0.999.245, runtime v0.62.0 med driver 0.2.0). Ikke labverifisert |

### Labtest F2 (BK1120 med KL-klemmer)

1. **PFC-en:** X2 må være et eget nettverkskort (separat modus i WBM, ikke bro med X1); EtherCAT-
   linjen kobles til X2. `.\scripts\procerion-pfc200-deploy.ps1 -Address 192.168.10.90 -Kbus`
   installerer runtime v0.12.0 og driveren i `/home/procerion/drivers/ethercat/` og viser
   nettverkskortene og broene (navnet på X2 er typisk `ethX2`).
2. **Loggen** skal vise `drivers: ethercat 0.1.0 for ethercat`.
3. **Skanning:** BK1120-kobleren i Studio, «Nettverksgrensesnitt» = navnet på X2, «Les gjennom
   runtimen». Forventet: BK1120 (0x04602c22) i INIT med KL-klemmene fra 0xF050.
4. **Syklisk:** et program med BK1120 i eget adresseområde (for eksempel %IB2000/%QB2000), lastet
   opp. Loggen viser `driver ethercat: online: … slaves in OP, N bytes in, M bytes out`. Les
   %IB2000… i Watch og sett utganger; noter rekkefølgen i BK1120s bilde (statusord, komplekse
   klemmer, digitale) for steg 4.
5. **Brudd:** trekk kabelen: `lost` i status, innganger beholder siste verdi; tilbake: `online`
   igjen innen få sekunder.

Laben har Beckhoff BK1120 (EtherCAT-kobler for KL-klemmer på K-bus) med KL-klemmer, EK1100 og Omron
NX-ECC20x, så F2 (EtherCAT) kommer før F1. Katalogen v3.1.1 har BK1120 og KL-klemmene i laben (KL1114, KL2022, KL2114, KL2134, KL3062, KL4032, KL4004);
BK1120s produktkode tas fra Beckhoffs ESI-fil, og K-bus-layouten bak den (`beckhoff-bk`: status-/kontrollord,
komplekse klemmer med kontroll-/statusbyte, så digitale biter) beregnes når EtherCAT-driveren kommer.

### Status F3

Som i F1 og F4 kjører runtimen adapterne selv, og assemblyene ligger i enhetens område i prosessbildet.

| Steg | Innhold | Status |
|---|---|---|
| 1 | EtherNet/IP-scanner i runtimen (`eip.rs`): RegisterSession, Forward_Open/Forward_Close, klasse 1-data over UDP 2222 med run/idle-hode, tidsavbrudd etter RPI × (4 << faktor) og ny tilkobling, elektronisk nøkkel, CIP-statuser i klartekst, ListIdentity i `bus.scan`. Studio: Generisk → EtherNet/IP-enhet med assembly-instanser og -størrelser, RPI, tidsavbrudd, run/idle, prioritet og nøkkel; radene In/Out som ARRAY OF BYTE; ListIdentity gjennom runtimen med «Bruk» og «Nøkkel». Testet mot en simulert adapter | Ferdig (runtime v0.57.0, Studio 0.999.235). Ikke labverifisert |
| 2 | EDS-import (`eds.rs`, skrevet etter EDS-kapitlets tekstformat): identiteten i `[Device]` og forbindelsene i `[Connection Manager]` med instanser fra stien (også symbolske `AssemN`/`ParamN`), størrelser fra tall, parametere eller formatassemblyens medlemmer, konfigurasjonsdata fra stiens datasegment eller konfigurasjonsassemblyens parametere med standardverdier, run/idle (formatbitene 8–10/12–14 = 4), prioritet og RPI. Forbindelser runtimen ikke kan åpne (multicast-T→O, ikke klasse 1), er merket. «Bruk» fyller inn innstillingene med produktet som elektronisk nøkkel; eksport til katalogen (`[identity.ethernetip]`, `[communication.ethernetip]`). Runtimen: konfigurasjonsinstans 0 = ingen konfigurasjonssegment (Input Only). Testet mot en oppdiktet EDS-fil og lokalt mot CODESYS/WAGO-filene i `3rd-party/` | Ferdig (Studio 0.999.237, runtime v0.58.0). Ikke labverifisert |
| 3 | Katalogenheter med `[identity.ethernetip]` kjennes igjen i ListIdentity-svaret (kolonnen «Enhetskatalogen»: prosjektets enhet eller ikke, med hva som avviker; for en generisk enhet «Bruk katalogenheten», kan angres). En katalogenhet med `ethernet-ip`-port som `adapter` og `[communication.ethernetip]` står under «+ Enhet …» og kommer med katalogens forbindelse og identiteten som nøkkel uten revisjon. Ingen ekte adapter er beskrevet i katalogen ennå | Ferdig (Studio 0.999.238). Ikke labverifisert |

### Status F4

Som i F1 kjører runtimen BACnet-enhetene selv, og punktene ligger i enhetens område i
prosessbildet (faste adresser, Watch, force og skop), ikke på signalbussen.

| Steg | Innhold | Status |
|---|---|---|
| 1 | BACnet/IP-klient i runtimen (`bacnet.rs`): BVLC/NPDU/APDU etter ASHRAE 135, ReadPropertyMultiple med ReadProperty som reserve og halvering ved for lange svar, WriteProperty med prioritet (standard 16), hold eller relinquish ved stopp, rutede enheter (nettverk og MAC), Who-Is/I-Am i `bus.scan` med navn, produsent og modell. Studio: Generisk → BACnet/IP-enhet, EDE-import og -eksport, eksport til katalogen (`[point.bacnet]`), innstillinger og Who-Is gjennom runtimen. Testet mot en simulert enhet over UDP | Ferdig (runtime v0.55.0, Studio 0.999.232). Ikke labverifisert |
| 2 | COV-abonnement: SubscribeCOV med ubekreftede varsler, levetid (standard 300 s) og fornyelse ved halv tid, varsler rett inn i inngangene også mellom syklusene, full lesing hvert 10. s, objekter uten COV leses hver syklus, abonnementene tas på nytt etter tapt forbindelse og sies opp ved stopp. Statusflagg som BYTE (alarm/feil/overstyrt/ute av drift); feil eller ute av drift gir tilstanden `error`. Studio: «Verdier ved endring (COV)» med levetid, «Legg til statusflagg». Varslene går til runtimens egen port (den forespørselen gikk fra), ikke 47808 | Ferdig (runtime v0.56.0, Studio 0.999.233). Ikke labverifisert |
| 3 | Katalogenheter med `[point.bacnet]` og `[identity.bacnet]` (`vendor_id` og `model_name`; produsent-ID alene kjenner ikke igjen en enhet). Who-Is-tabellen viser katalogenheten som svarte, «Ta punktene» gir en generisk enhet katalogens objektliste (kan angres), og for en katalogenhet sies det fra når enheten som svarte, har en annen produsent-ID eller modell. Bussen `bacnet-ip` i katalogen. Testet mot en oppdiktet katalogenhet; ingen ekte BACnet-enhet er beskrevet ennå (venter på enheter og EDE-filer fra laben eller brukeren) | Ferdig (Studio 0.999.234, runtime uendret v0.56.0) |

## Åpne spørsmål

- Hvilke Beckhoff- og Omron-koblere og -moduler er i laben (artikkelnummer)? De blir de første
  EtherCAT-beskrivelsene.
- EtherCAT trenger en egen nettverksport. PFC200 750-8212 har to porter (X1/X2), som kan stå i
  bryter- eller separat modus; den ene må være EtherCAT-porten. På Windows har driveren bare den
  simulerte linjen (`simulated`); ekte EtherCAT på Windows ville trenge Npcap.
- Hvor skal produsentbeskrivelser ligge: i den åpne katalogen (`procerion-devices`) der lisensen
  tillater det, ellers i brukerens lokale katalog etter import.
