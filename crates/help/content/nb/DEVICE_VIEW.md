---
title: Enhetsvisning og I/O-mapping
category: studio
keys:
---
Enhetsvisningen viser PLS-en og koblerne slik de henger sammen, med modulene i en rack og en oversikt over hver kanal og adresse. Der mapper du I/O ved å skrive et variabelnavn og velge type.

## Åpne

- Under enheten i prosjekttreet åpner Enhetsvisning nettverket: PLS-en øverst og koblerne under. Klikk en boks, eller en stasjon i treet, for å åpne den.
- Stasjonene er PLS-en med egne K-bus-moduler og hver WAGO 750-362-kobler. + Kobler 750-362 legger til en ny.

## Moduler

- Legg til modul, Fjern modul og pilene bygger modullisten i samme rekkefølge som på skinnen. Ctrl+Z angrer.
- Les fra kobleren leser modullisten kobleren melder og viser avvik per plass. Bruk kobleren sin modulliste tar listen inn i prosjektet.
- En Weidmüller UR20-FBC-MOD-TCP legger modulene i slotrekkefølge, byte for byte, og en modul på to byte eller mer på et helt register. Kobleren melder hver moduls ID og hvor dataene ligger, så Les fra kobleren viser også om en adresse avviker fra Studios.
- På PLS-stasjonen gjør Les fra enheten og Bruk enhetens modulliste det samme med K-bus-tabellen runtimen leste. Det krever tilkobling til runtimen.

## Mappe kanaler

- Enhetsoversikten har én rad per kanal med fast adresse. Skriv et variabelnavn og velg type: BOOL for digitale kanaler, INT, UINT, WORD eller REAL (skalert) for analoge, byteområde eller Blokk for komplekse moduler.
- Fyll inn standardnavn gir tomme rader navn som S1_DI1.
- Velg mål under Sett inn i (Main, en GVL eller en ny GVL) og trykk Sett inn. Deklarasjonene havner der; skalering og blokkall legges alltid i Main.
- Sett inn som struktur lager en datatype med én post per kanal for valgt modul.
- Rader som allerede har en variabel, viser navnet og hvor den er deklarert.

## Feltenheter over Modbus

- En varmepumpe, et aggregat eller en måler kobles til som en feltenhet: velg den i enhetskatalogen under + Enhet …, eller velg Generisk → Modbus TCP-enhet (egen registerliste).
- En enhet på en seriell linje (RS-485) legges til med Generisk → Modbus RTU-enhet. Velg porten på PLS-en (/dev/ttyO0 på PFC200, RS-485 velges i WBM), unit, baud, paritet og stoppbit. Enhetene på én port deler linjen og må ha samme innstillinger, men hver sin unit.
- Importer registerliste (CSV) … leser listen fra produsenten. Første rad navngir kolonnene; navn og adresse må være med, og funksjon (holding, input, coil, discrete), format (int16, uint16, int32, uint32, float32), skala, enhet og retning (R, W, R/W) leses når de finnes. Modicon-adresser som 40001 forstås, og Adressene starter på 1 gjelder lister som teller fra 1.
- Punktene får faste adresser i enhetens område og vises som rader i enhetsoversikten. Et punkt med R/W blir både en inngang og en utgang.
- Runtimen leser inngangene hver syklus og skriver en utgang bare når verdien endres. Ved stopp beholder enheten siste verdi.
- Eksporter CSV … og Eksporter til enhetskatalogen … skriver listen ut igjen; den siste gir tabellene en enhet i katalogen trenger.

## BACnet/IP-enheter

- En romregulator, et aggregat eller en måler med BACnet/IP legges til med Generisk → BACnet/IP-enhet (egen objektliste). Skriv IP-adressen (med :port når enheten ikke bruker 47808).
- Importer objektliste (EDE) … leser EDE-filen fra produsenten eller integratoren. Har filen flere enheter, skriv enhetens instans under BACnet-enhet først. Innganger leses; utganger og skrivbare verdier blir både en inngang og en utgang. Tidsplaner, kalendere og trendlogger utelates.
- Under BACnet-enhet velges skriveprioriteten (16 lavest, standard; 8 er manuell operatør), hva som skjer når programmet stopper (holde siste verdi eller gi fra seg prioriteten), og nettverk og MAC for en enhet bak en BACnet-ruter.
- Verdier ved endring (COV) under BACnet-enhet lar enheten sende nåverdi og statusflagg når de endres, i stedet for at runtimen leser dem hver syklus (runtime v0.56.0). Abonnementet fornyes ved halv levetid, alle objekter leses likevel hvert 10. sekund, og et objekt enheten ikke tar abonnement på, leses som før (statusen sier fra). Legg til statusflagg gir et BYTE-punkt «…_Status» per objekt: i alarm %X0, feil %X1, overstyrt %X2, ute av drift %X3. Et objekt med feil eller ute av drift gjør enheten rød i statusen.
- Søk på nettverket (Who-Is) eller Spør enheten (Who-Is) lar runtimen finne enhetene fra PLS-en og vise instans, navn, produsent og modell; Bruk tar adressen og instansen. Kolonnen Enhetskatalogen viser hvilken katalogenhet som svarte (produsent-ID og modellnavn); for en generisk enhet tar Ta punktene katalogens objektliste, og for en katalogenhet sier kolonnen fra når enheten som svarte, ikke er den prosjektet har.
- Runtimen leser verdiene med ReadPropertyMultiple hver syklus (standard 1 s) og skriver en utgang med WriteProperty når verdien endres. Krever runtime v0.55.0 eller nyere.

## EtherNet/IP-enheter

- En adapter, en frekvensomformer eller en ventilterminal med EtherNet/IP legges til med Generisk → EtherNet/IP-enhet (egne assemblyer). Skriv IP-adressen (med :port når adapteren ikke bruker 44818).
- Skriv instansen og størrelsen til inngangs-, utgangs- og konfigurasjonsassemblyen fra enhetens manual eller EDS-fil. Inngangsassemblyen blir raden In (ARRAY OF BYTE fra %IB i adresseområdet), utgangsassemblyen raden Out (fra %QB). Utgangsstørrelse 0 gir en forbindelse med bare innganger; instansen er da adapterens heartbeat-instans.
- RPI er hvor ofte dataene sendes begge veier (standard 10 ms). Forbindelsen regnes som tapt etter RPI × (4 << faktor) uten data, og runtimen åpner den igjen etter et sekund. Run/idle-hodet på utgangene sier RUN mens programmet kjører og IDLE ellers.
- Importer EDS-fil … leser produsentens EDS-fil og viser I/O-forbindelsene (Exclusive Owner, Input Only, Listen Only …) med assemblyer, størrelser, konfigurasjon og RPI. Bruk fyller inn innstillingene, med produktet i filen som elektronisk nøkkel (kan slås av). En forbindelse runtimen ikke kan åpne (for eksempel bare multicast), er merket. Står ikke størrelsen i filen (modulære enheter), skrives den inn etterpå. Eksporter til enhetskatalogen … skriver identiteten og forbindelsen for procerion-devices.
- Elektronisk nøkkel lar adapteren avvise forbindelsen når produsent-ID, enhetstype, produktkode eller revisjon ikke stemmer.
- Søk på nettverket (ListIdentity) eller Spør adapteren (ListIdentity) lar runtimen finne adapterne fra PLS-en; Bruk tar adressen, Nøkkel tar også identiteten som elektronisk nøkkel. Kolonnen Enhetskatalogen viser om adapteren som svarte, er prosjektets katalogenhet, eller hvilken katalogenhet den er; Bruk katalogenheten gjør en generisk enhet til den (forbindelse og nøkkel fra katalogen, kan angres). En adapter fra katalogen under + Enhet … kommer med katalogens forbindelse.
- Runtimen åpner én klasse 1-forbindelse (Forward_Open) og utveksler dataene over UDP 2222. En assembly kan ha høyst 505 byte. Krever runtime v0.57.0 eller nyere.

## EtherCAT-klemmer bak EK1100

- EL-klemmene bak en EK1100 er egne EtherCAT-slaver. Legg dem til som moduler på EK1100-stasjonen. Enhetskatalogen har identiteten og prosessbildet som rå byte; de typede PDO-oppføringene kommer fra produsentens ESI-fil, som du importerer (se under).
- Hver PDO-oppføring blir en rad: en bit blir BOOL (%IX), et felt på flere bit én BOOL per bit, et ord som ligger på et helt ord blir %IW med typen fra filen (INT for analoge verdier). Hver klemme starter på neste multiplum av sitt største ord, så adressene er hele; driveren legger dataene på samme måte.
- Importer ESI-fil … på en EtherCAT-kobler leser produsentens XML-fil og viser enhetene med inn- og utbyte og om katalogen har dem. Legg til i egne enheter lagrer de valgte som egne enheter (se under), med PDO-oppføringene; Lagre i katalogmappe … skriver dem som enhetsfiler et annet sted.
- Runtimen sjekker at klemmene sitter i den rekkefølgen prosjektet har, med samme produktkode og datamengde, før linjen går i drift. En EK1100 med klemmer må foreløpig være alene på EtherCAT-linjen, og adresseområdet må starte på et multiplum av 8. Krever runtime v0.62.0 eller nyere (EtherCAT-driver 0.2.0).

## Egne enheter fra produsentenes filer

- Enhetskatalogen Studio henter, har bare egne data: det produsentenes manualer sier og det enhetene melder selv. Det som bare står i produsentens beskrivelsesfil, kommer fra filen du importerer, og Studio lagrer det som egen enhet i Documents/Procerion/Devices (eller mappa i PROCERION_DEVICES), lagt oppå katalogen.
- PROFINET: Modulkatalog → Importer GSDML-fil … leser GSDML-filen du har lastet ned fra produsenten. Velg tilgangspunktet (kobleren og fastvaren) og Legg til i egne enheter. En WAGO 750-375 får da moduler, submoduler og parametre; før det kjennes den igjen ved skanning, men kan ikke planlegges.
- EtherCAT: Importer ESI-fil … på en EtherCAT-kobler, så Legg til i egne enheter (se over).
- Modulkatalog viser hvor mange egne enheter det er, filer som ikke kan brukes med årsak, Vis mappa og Les på nytt. En egen enhet erstatter katalogens enhet med samme artikkel; slett filen for å gå tilbake.

## Import fra elektrisk prosjektering

- Prosjekt → Importer elektrisk prosjektering … henter I/O-kort, kanaler, signalnavn og funksjonstekster fra en elektrisk prosjektering til den valgte PLS-en. Et OpenECraft-prosjekt (.oec) krever pakken OpenECraft og selve OpenECraft på denne maskinen; prosjektet blir bare lest.
- La tegningen og PLS-prosjektet ligge i samme prosjektmappe, for eksempel plc/ ved siden av eller inne i mappa til OpenECraft-prosjektet. Studio finner da tegningen selv: i prosjektets egen mappe, mappene i den, mappa over og mappene ved siden av. Er det flere, velger du hvilken. Velg en annen fil … tar en fil fra et annet sted.
- Prosjektet husker fila med en relativ sti, så hele mappa kan flyttes eller deles. Mens Studio er fremst, følger det med på fila. Elektrisk prosjektering under enheten i prosjekttreet viser «endret» når kort, kanaler eller tekster er andre enn ved siste import. Klikk på raden for å se endringene.
- Vil du at endringer skal tas inn av seg selv, høyreklikker du på raden og velger Ta inn endringer når tegningen lagres. Studio følger da tegningen også mens du arbeider i det andre vinduet. Når noe krever et valg, for eksempel en kanal som er borte, åpnes importvinduet i stedet. Klikk på raden for å se hva som sist ble tatt inn, og for å angre det. Bare prosjektet endres; opplasting til PLS-en er alltid et eget steg.
- OpenECraft lar en fremmed undermappe være i fred ved lagring, men tar den ikke med når prosjektet kopieres eller arkiveres der. Kopier hele mappa når PLS-prosjektet skal være med.
- Vinduet viser endringene før noe endres: hvilken modul hvert kort blir, nye variabler med navn, og variabler som flytter med modulen sin. Velg modulen selv der Studio ikke kjenner bestillingsnummeret, fjern haken ved det du ikke vil ha, og velg lista de nye variablene skal i.
- Prosjekteringen eier kortene, kanalene og funksjonstekstene; programmet eier navnet på en variabel når den finnes. Adressene er Studios, regnet ut fra modulrekkefølgen, og kan avvike fra dem på tegningen.
- Prosjektet husker hva hver kanal ble, så neste import av samme prosjektering viser bare det som er endret. Et kort som er borte fra prosjekteringen, beholder modul og variabler til du sier noe annet. Angre importen virker så lenge vinduet er åpent.

## Diagrammer til elektrisk prosjektering

- Prosjekt → Diagrammer for elektrisk prosjektering … skriver FBD- og Ladder-nettverkene og SFC-diagrammene som sider (SVG) i mappa diagrams ved siden av prosjektfila, hver gang prosjektet lagres. OpenECraft eller et annet prosjekteringsverktøy kan vise dem i tegningssettet sitt. DIAGRAM-EXPORT i dokumentasjonen beskriver filene.
- Hvert diagram har en ID som blir stående når nettverket eller programmet får nytt navn, flyttes eller endres. En kopi får sin egen. Kopier ID gir den til å lime inn i det andre programmet.
- Velg A3, A4 eller ANSI B. Et diagram som er for stort til å leses på én side, deles mellom blokkene i ark som viser til hverandre. Makrotrinn får egne ark.
- Bare diagrammer som er endret, skrives på nytt, så det andre programmet ser hva som er nytt.
- Studio 0.999.373 og eldre kan ikke åpne et prosjekt etter at eksporten har vært slått på.

## Enheter som stilles inn, ikke programmeres

- Vern, frekvensomformere og lignende kan ha innstillingene sine i prosjektet når en pakke for dem er installert. Enhetsinnstillinger → Innstillinger fra fil i prosjekttreet leser produsentens fil. WRITING-AN-EXTENSION beskriver hvordan en slik pakke lages; repoet har et eksempel med et oppdiktet vern.
- Siden viser innstillingene per del, med område, enhet og beskrivelse. Søk i alle innstillinger, eller vis bare dem som er endret fra standard eller har feil. Logikklikninger skrives under tabellen. Utvidelsen kontrollerer dem et halvt sekund etter at du slutter å skrive.
- Lagre som fil … skriver produsentens fil, og Les en fil på nytt … tar verdiene i en fil inn i samme enhet. Studio sender aldri innstillinger til enheten; bruk produsentens program til det.
- Innstillingene lagres i prosjektet og sammenlignes i Versjoner. De kan leses uten utvidelsen.
- En utvidelse kan også foreslå endringer i prosjektet, for eksempel konstanter som følger innstillingene i et vern. Foreslåtte endringer viser hver endring før den gjøres, og den siste som ble tatt inn, kan angres. Ta inn forslagene uten å spørre er et valg på denne maskinen, og det skriver aldri over noe du har endret siden.

## Merknader

- En kobler eller feltenhet fjernes med Fjern … ved navnet, eller med høyreklikk på stasjonen i enhetsvisningen eller i prosjekttreet. Studio spør først. Angre fjerning tar den siste tilbake; variabler i programmet på adressene blir stående.
- En kobler får eget adresseområde, for eksempel fra byte 1000, så adressene ikke kolliderer med PLS-ens egne moduler. Gi eget område fra byte flytter en eldre kobler.
- Adressene gjelder Procerion Runtime. En OpenPLC-enhet mapper fjern-I/O med I/O-konfigurasjon (OpenPLC).
- Se også [[KNX_SETUP]] og [[WATCH]].
