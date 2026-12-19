---
title: Datakilder
category: studio
keys: UTC_SECONDS
---
Med datakilder henter PLS-en verdier fra webtjenester: strømpriser, værmeldinger, settpunkt fra et byggsystem. PLS-en henter hver adresse med HTTP GET, leser svaret som JSON og skriver verdiene du velger inn i programvariabler. Det krever Procerion Runtime (v0.65.0 eller nyere).

## Oppsett

- Legg til objekt → Data Sources … på en PLS. Datakildene vises i prosjekttreet under PLS-en.
- Gi hver kilde et navn, adressen (http:// eller https://) og hvor ofte den hentes (10 s til 24 t).
- Under Verdier velger du hver verdi med en JSON-peker: `/price` er feltet price, `/data/0/value` feltet value i første element av tabellen data. En tom peker tar hele svaret.
- Velg variabelen den går til med «…» etter et bygg, eller skriv navnet. Et navn uten punktum er en variabel i programmet; `GVL.Price` er en global variabel.
- Med Elementer over 0 fyller en tabell i svaret en tabellvariabel: element i går til indeks Første + i, Felt velger en verdi inne i hvert element, og Lengde til får antallet elementer svaret hadde. Manglende elementer blir 0.

## I programmet

For hver kilde deklarerer Studio tre variabler i programmet (det første en task kaller, eller det du velger):

- `Data_<Navn>_Status : INT`: 0 OK, 1 venter på første henting, −1 ingen forbindelse, −2 serveren svarte med en feil, −3 svaret var for stort, −4 ikke JSON, −5 en verdi manglet eller passet ikke, −6 en hemmelighet mangler på PLS-en, −7 en variabel kunne ikke skrives.
- `Data_<Navn>_Age : DINT`: sekunder siden siste vellykkede henting, −1 før den. Bruk den til å falle tilbake på en trygg verdi når dataene blir gamle.
- `Data_<Navn>_Fetch : BOOL`: sett den til TRUE for å hente nå; runtimen setter den tilbake til FALSE.

En mislykket henting beholder de gamle verdiene. Runtimen henter i en egen tråd, aldri i en scan, så en treg server forsinker aldri programmet.

```
IF Data_Prices_Status <> 0 OR Data_Prices_Age > 7200 THEN
    Price := 1.0; (* ingen fersk pris: anta en dyr time *)
END_IF
```

## MQTT-meglere

Med runtime v0.66.0 eller nyere kan PLS-en også ta verdier fra en MQTT-megler (MQTT 3.1.1), for eksempel fra sensorer, et annet system eller en server for hjemmeautomasjon.

- Under MQTT-meglere legger du til en megler med adressen: `mqtt://megler:1883`, eller `mqtts://megler:8883` med TLS. Brukernavn og navnet på en hemmelighet med passordet er valgfritt; passordet lagres som hemmelighet på PLS-en, aldri i prosjektet.
- Legg til emnene det skal abonneres på. `+` står for ett nivå i emnet og `#` (sist) for resten: `anlegg/+/temperatur`, `anlegg/#`. Med QoS 1 sender megleren hver melding til PLS-en har tatt den.
- Hvert emne har sine verdier, valgt med JSON-pekere som over. En melding som ikke er JSON, tas som tekst: med tom peker fyller den en STRING, eller et tall eller TRUE/FALSE skrevet som tekst.
- PLS-en holder forbindelsen, abonnerer på nytt etter hver ny tilkobling og prøver igjen etter 1 s, så etter opptil 30 s når megleren er borte.

For hver megler deklarerer Studio `Mqtt_<Navn>_Status : INT` (0 tilkoblet og abonnert, −1 ingen forbindelse, −8 megleren avviste forbindelsen eller et emne, de andre kodene som for webkilder) og `Mqtt_<Navn>_Age : DINT` (sekunder siden siste melding, −1 før den). «Alder inn i» på et emne gir en egen DINT sekundene siden emnets siste melding. Verdiene fra siste gode melding blir stående når forbindelsen blir borte.

### Publisering

Med runtime v0.67.0 eller nyere kan en megler også publisere programvariabler. Under «Publiser (MQTT)» gir du hver et emne uten jokertegn og variabelen. PLS-en publiserer verdien som tekst (et tall, `true`/`false` eller selve STRING-en) når den endres, høyst én gang per «Høyst hvert», og igjen etter «Igjen hvert» når det ikke er 0. Etter hver ny tilkobling publiseres alle verdiene én gang. «Behold (retain)» gjør at megleren tar vare på siste verdi for dem som abonnerer senere. Et statusemne får `online` (beholdt) mens PLS-en er tilkoblet, og megleren setter `offline` der når forbindelsen blir borte. En megler kan bare publisere og være uten emner å abonnere på. Når PLS-en har en symbolkonfigurasjon, kan MQTT bare publisere variabler som står i den (lesing er nok): bygget stopper til de står der («Legg til det MQTT publiserer»), og runtime v0.77.0 eller nyere avviser en pakke som publiserer andre.

## Home Assistant

**Legg til objekt → Utvidelse på PLS-en … → Home Assistant** setter opp Home Assistant i sitt eget
vindu (treraden «Home Assistant» under PLS-en åpner det igjen). Sett meglerens adresse til
MQTT-megleren Home Assistant bruker (ofte Mosquitto-tillegget). Det du endrer i vinduet, kommer inn i
prosjektet med en gang; entitetene dukker opp av seg selv under MQTT-integrasjonen, som én enhet,
etter neste opplasting. **Fjern Home Assistant fra denne PLS-en …** i vinduet tar det ut av prosjektet.

**Finn på nettverket** (og et nytt oppsett av seg selv) spør det lokale nettverket med multicast
DNS, slik en skriver blir funnet: en megler som melder seg selv, og Home Assistant, der maskinen
foreslås når en megler svarer på port 1883 (Mosquitto-tillegget melder seg ikke selv). **Bruk** tar
IP-adressen, siden PLS-en ikke alltid finner `.local`-navn; gi den maskinen en fast adresse i
ruteren. Søket går ikke gjennom rutere.

Høyreklikk en variabel i ST-editoren, symbolpanelet eller Watch og velg **Vis i Home Assistant**:
vinduet åpnes med variabelen som ny entitet (navngitt fra kommentaren), eller viser entiteten som
allerede har den.

- **+ Fra programmet …** foreslår en entitet for hver av programmets egne og de globale variablene
  etter et bygg; **Legg til alle** tar alle. Kommentaren gir navnet og enheten:
  `Temp : REAL; (* Stue [°C] *)` blir sensoren «Stue» i °C med klassen temperature.
- **Art**: sensor og binær sensor viser bare; bryter, tall, valgliste og knapp kan settes fra
  Home Assistant. En knapp skriver TRUE; programmet setter den tilbake til FALSE.
- **+ Termostat** er et rom: temperaturen, settpunktet Home Assistant setter (innenfor min–maks),
  og eventuelt varme (vist som varmer/hviler) og av/på.
- Det Home Assistant setter, sjekkes mot typen og grensene før programmet får det, og hver kommando
  blir en linje i PLS-ens logg.
- Statusemnet er enhetens tilgjengelighet: når PLS-en er borte, viser entitetene *utilgjengelig*.
- Med symbolkonfigurasjon må det Home Assistant viser være lesbart og det den setter skrivbart.
- Home Assistant er en utvidelse som kjører på PLS-en ved siden av runtimen (runtime v0.79.0 eller
  nyere). Studio installerer den på PLS-en ved opplasting, første gang og når pakken er nyere.

## Apple Hjem

**Legg til objekt → Utvidelse på PLS-en … → Apple Hjem** gjør PLS-en til en HomeKit-bro, satt opp i
et eget vindu (treraden under PLS-en åpner det igjen). Etter neste opplasting finner Hjem-appen på en
iPhone, iPad eller Mac på samme nett broen selv: **+ → Legg til tilbehør → Flere valg …**, velg broen
og tast **oppsettkoden** vinduet viser. Hjem-appen sier at tilbehøret ikke er sertifisert (broen er
ikke en del av Apples MFi-program); legg det til likevel.

- **Art**: en bryter, stikkontakt, lys (med lysstyrke) eller vifte settes fra Hjem-appen; en
  temperatur-, fukt-, lys-, kontakt-, bevegelses- eller lekkasjeføler bare viser. **+ Termostat** er
  et rom: temperaturen, settpunktet Hjem-appen setter (innenfor området), og eventuelt varme og
  av/på. En persienne har stillingen og ønsket stilling.
- **+ Fra programmet …** og **Vis i Apple Hjem** på en variabel virker som for Home Assistant: en
  BOOL blir en bryter, et tall en føler med art etter enheten i kommentaren (`[°C]`, `[%]`,
  `[lx]`).
- Det Hjem-appen setter, sjekkes mot typen og området før programmet får det. **Id-en** navngir
  tilbehøret i Hjem-appen; behold den, ellers kommer tilbehøret igjen som et nytt.
- **Ny kode** gir en ny oppsettkode for å pare på nytt; en paret Hjem-app virker videre.
  **Glem alle paringer …** får PLS-en til å glemme alle Hjem-apper ved neste opplasting.
- Broen lytter på port 51826 (TCP) og melder seg med multicast DNS (UDP 5353); en brannmur på
  PLS-en må slippe begge gjennom. Den går ikke over rutere.
- Med symbolkonfigurasjon må det Hjem-appen viser være lesbart og det den setter skrivbart.
- Apple Hjem er en utvidelse som kjører på PLS-en ved siden av runtimen (runtime v0.79.0 eller
  nyere).

## Elbilladere (OCPP)

**Legg til objekt → Utvidelse på PLS-en … → OCPP-sentralsystem** gjør PLS-en til et OCPP
1.6-sentralsystem for elbilladere, satt opp i et eget vindu. Hver ladestasjon har en **id**
(ladepunkt-id-en den kaller seg) og variabler i programmet: det programmet setter (**strømgrensen**
i A, **Start** og **Stopp** som stigende flanker) og det ladestasjonen gir (tilkoblet, status, bil
tilkoblet, lader nå, effekt, måler, økt, strøm, spenning, transaksjon, id-brikke, feilkode, om
grensen ble tatt imot). **Standardnavn** gir dem navnene `Ev1_LimitA`, `Ev1_Status` …, og
**Kopier deklarasjonene** gir dem som ST å lime inn i programmet.

- I ladestasjonens OCPP-innstillinger (for en Vestel EVC04 i webkonfigurasjonen) er
  sentralsystemets adresse `ws://<PLS-ens IP-adresse>:8887/ocpp`, og ladepunkt-id-en den i
  oppsettet; noen ladestasjoner vil ha id-en sist i adressen.
- Grensen går til ladestasjonen som en ladeprofil i ampere når den endres og etter hver
  tilkobling; under 6 A blir den 0, en pause. **Status** er 0 ledig, 1 klargjør, 2 lader, 3 stoppet
  av laderen, 4 stoppet av bilen, 5 avslutter, 7 utilgjengelig, 8 feil, og −1 når ladestasjonen ikke
  er tilkoblet.
- **Hvem kan lade**: alle brikker og apper, eller bare id-brikkene i listen; en start fra
  programmet kan alltid.
- Et passord (OCPP sikkerhetsprofil 1) er en hemmelighet på PLS-en: oppgi navnet i oppsettet og
  lagre den under **Hemmeligheter på PLS-en**; det samme passordet legges inn i ladestasjonen. Uten
  passord kan alle på nettet som kjenner id-en til en ladestasjon, opptre som den.
- Sentralsystemet lytter på port 8887 (TCP) uten TLS; hold ladestasjonene på et eget nett. Med en
  symbolkonfigurasjon må grensen, Start og Stopp kunne leses og resten skrives.
- OCPP er en utvidelse som kjører på PLS-en ved siden av runtimen (runtime v0.79.0 eller nyere).
  Fordeling av effekt mellom flere ladere og huset gjøres i programmet, for eksempel med
  `FB_EV_POWER_ALLOCATION` fra biblioteket Energy EV.

## Prisserier

Med runtime v0.68.0 eller nyere blir en tid i svaret, som `2026-12-09T13:00:00+01:00` eller `2026-12-09T12:00:00Z`, til sekunder siden 1970-01-01 i UTC når variabelen er et heltall (LINT, eller DINT). `UTC_SECONDS()` gir PLS-ens klokke på samme form, som LINT. En tid uten forskyvning regnes som UTC.

Biblioteket Energy Prices har `FB_PRICE_SERIES` (opptil 192 perioder med start, slutt og pris) og `FB_PRICE_OPTIMIZER` (lading i de billigste periodene før en frist). Legg en `FB_PRICE_SERIES` i programmet og bruk «Legg til prisserie …» under verdiene til en webkilde eller et MQTT-emne: oppgi instansen, tabellen i svaret og feltene for start, slutt og pris, så legger Studio inn verdiene (192 elementer fra indeks 1, og Count fra antallet elementer). Blokken sjekker hver ny serie (perioder i rekkefølge, ingen overlapp) og beholder den sist godkjente når en ny er feil. `Valid` er TRUE bare mens en godkjent periode dekker Now, så gamle priser aldri gjelder som nye.

```
Now := UTC_SECONDS();
Prices(Now := Now);
Charging(Series := Prices, Now := Now, EnergyNeeded := 20.0, Power := 11.0, ChargeBelow := 0.0);
ChargerOn := Charging.Charge;
```

## Hemmeligheter

- En API-nøkkel står aldri i prosjektfilen. Gi hodet (for eksempel `Authorization`) typen Hemmelighet på PLS-en, navnet på hemmeligheten og et prefiks som `Bearer `.
- Koble til PLS-en og lagre hemmeligheten under Hemmeligheter på PLS-en. Runtimen lagrer den i en fil bare den selv kan lese; Studio kan sette og fjerne en hemmelighet, men aldri lese den tilbake, og verdien logges aldri.

## Testing

- Hent nå fra Studio henter adressen fra PC-en din og viser verdiene PLS-en ville skrevet, før noe er lastet opp. En hemmelighet skrevet inn for testen brukes én gang og lagres ikke.
- Når du er tilkoblet, viser På PLS-en status for hver kilde, siste vellykkede henting, HTTP-status og antall hentinger.

PLS-en trenger en vei til Internett og en DNS-server for adresser med navn. Videresendinger følges ikke: bruk adressen serveren viser til.
