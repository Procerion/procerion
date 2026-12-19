# WAGO 750-362 – første fjern-I/O-test over Modbus TCP

English: [README.md](README.md).

Status 1. november 2026: lesende kommunikasjon med fysisk 750-362 på `192.168.10.225:502`, Unit ID 1, er verifisert med Procerions Rust-klient. Et første blinkprogram med runtime-eid OpenPLC Modbus-klient er nå verifisert; se examples/openplc/wago-blink. Fysisk kanalreferanse, analog skalering og generell GUI-integrasjon av I/O-bygg gjenstår.
Dette er en egen integrasjon, ikke en variant av 750-849-kontrolleren.
Foreslått pakke-ID: `org.procerion.wago-750-362`.

750-362 er en feltbusskobler mellom Ethernet/Modbus og WAGO I/O-moduler.
Den er et fjern-I/O-mål, ikke en programmerbar PLC som mottar Procerion-programmet.
Kode kjøres av valgt runtime; I/O-klienten utveksler prosessverdier med kobleren.

## Det som må registreres før fysisk test

- Full koblervariant og firmware, IP, TCP-port og Unit ID.
- Artikkelnummer og eventuelle varianter for hver modul i fysisk rekkefølge.
- Kanaltype, prosessdatastørrelse, status-/kontrollord, bitrekkefølge og eventuelle parameterkrav fra riktig modulmanual.
- Prosessbildet fra koblerens dokumentasjon/webgrensesnitt som referanse.

Den tidligere inventarlisten for 750-849 skal ikke antas å beskrive denne racken.
Ingen registeradresser beregnes bare fra modulens plassnummer.

## Første ferdigkriterium

1. Installer en passiv enhetsbeskrivelse fra Device Repository.
2. Legg 750-362 som fjern-I/O under valgt runtime/enhet og registrer rackrekkefølgen.
3. Vis kanal → Modbus-område/adresse/bit → variabel i mappingtabellen.
4. Les én kjent inngang og sammenlign med fysisk kanal og koblerens referanse.
5. Vis verdi, kvalitet og tidspunkt; ved timeout skal gammel verdi bli markert som foreldet.
6. Lagre, gjenåpne og gjenta uten endrede adresser.
7. Integrer lesing før programscan i runtime-adapteren; GUI-et skal ikke være den periodiske I/O-driveren.
8. Planlegg utgangstest separat etter verifisert inngangsmapping.

## Første implementerte grunnlag

`crates/modbus` har en separat Rust-klient for én eksplisitt lesing med FC01/02/03/04.
CLI og bibliotek har ingen skrivefunksjoner, bakgrunnspolling eller automatisk søk.
Fra GUI v0.221.0 brukes transporten også av direkte enkeltlesing i I/O-fanen. Dette er ikke en ferdig WAGO-driver eller prosjekt-/runtime-mapping.
Se [protokollnotat](PROTOKOLLER.md).

## Kilder

- [WAGO-produktdata for 750-362-familien](https://pimassetsprdst.blob.core.windows.net/assets/apc_Original/19/89/46911989.pdf) – dokumentet gjelder /000-001-varianten; bekreft faktisk variant før detaljkonfigurasjon.
- [Modbus-spesifikasjoner](https://www.modbus.org/modbus-specifications).

## Registrert fysisk rekkefølge

750-400, 750-400, 750-508, 750-508, 750-507, 750-508, 750-504, 750-466, 750-466, 750-466. Direkte lesing i Procerions I/O-fane er lagt til i GUI v0.221.0; fysisk test og OpenPLC-I/O-mapping gjenstår.

## Device Library

De to lokale WAGO-pakkene er metadataimportert i v0.222.0; ingen importert identitet ga 750-362-treff. Et eget, uverifisert Procerion-utkast ligger i `examples/devices/wago-750-362.procerion.devdesc.xml`. Dette er kun identitet, ikke en ferdig kanal-/prosessbildedefinisjon.

## Remote Scan (GUI v0.374.0)

I/O-konfigurasjon har nå Remote Scan ved koblerens IP/port og Unit ID. Ett eksplisitt klikk leser identitet, firmware major/minor/index, prosessbildestørrelser, I/O-feil og rackbeskrivelser med FC03. Arbeidet kjøres uten å blokkere GUI-et og har en tidsgrense på 15 sekunder. Konfigurasjonsvinduer leses separat, og racklesingen støtter opptil 250 moduler.

Resultatet vises som historisk avlesning fra valgt endepunkt, ved siden av konfigurert rack. Ingen moduler eller mapping endres automatisk. Digitale beskrivelser viser bitbredde og retning, ikke antatt artikkelnummer. CLI støtter også: procerion-modbus discover IP:PORT UNIT.

Den nye discovery-koden er testet mot 192.168.10.225, med ti moduler og samme prosessbildestørrelser som første live-test. OpenPLC-I/O-integrasjon og fysisk kanalreferanse gjenstår.

## Inngangsverdier etter scan (GUI v0.375.0)

Åpne Input values under scan-resultatet. Read digital inputs leser FC02 fra wire-adresse 0 med rapportert antall inngangsbiter (maksimalt 512). Read word-based inputs leser FC04 fra 0 med rapportert antall word-baserte inngangsbiter delt på 16 (maksimalt 125 ord i denne enkeltlesingen). Tomme, feiljusterte og større områder avvises uten avkorting; direkte-leseverktøyet kan brukes for eksplisitte delområder.

Verdier vises med kilde, funksjon, nullbasert adresse, råverdi, hex og alternativ INT16-tolkning for ord. Diagnosebiter er ikke fysisk kanalidentitet, og INT16 er ikke analog skalering. Ved ny lesing eller feil markeres forrige måling som tidligere verdi. Ny Remote Scan nullstiller de tidligere inngangsresultatene. Det foregår ingen automatisk polling eller skriving, og ingen variabler eller mapping endres.

## Finn endringer (GUI v0.376.0)

Les samme inngangsområde to ganger for å sammenligne. Endrede rader fremheves og viser forrige verdi. Sammenligningen krever samme endepunkt, Unit ID, funksjon, startadresse, antall, verditype og posisjonsetiketter. En feilet avlesning bevarer siste vellykkede måling som historisk verdi; neste suksess sammenlignes mot denne. Bytte av område eller kilde starter en ny sammenligning.

For digitale innganger beregnes rapportert slot og bitnummer fra de digitale rackbeskrivelsenes inngangsbredder. Utgangsbredder og word-baserte moduler forbruker ikke adresser i dette digitale inngangsområdet. Ved ukjente digitale beskrivelser eller avvik mellom samlet bredde og rapportert prosessbilde vises råadresser uten slot-tolkning. Dette angir ingen bekreftet terminal eller diagnosebetydning. Ingen mapping eller adressebekreftelse endres. Tabellen er høydebegrenset slik at rackoversikten fortsatt er tilgjengelig.

## Separate inngangspaneler (GUI v0.377.0)

Digitale innganger og word-baserte innganger har nå hvert sitt Read once-panel med separat feilstatus, historisk måling og forrige verdi. Det ene områdets lesing overskriver ikke det andre. Å folde sammen et panel avbryter ikke en pågående enkeltlesing; resultatet hentes også mens panelet er skjult. Ny Remote Scan nullstiller begge panelene. Målingene har separate tidspunkt og utgjør ikke et samtidig prosessbilde.

## Modulfilter (GUI v0.378.0)

Klikk en rad i rapportert rack, eller velg modulen i K-bus-tabellen. Slå på Only selected module i det digitale inngangspanelet for å vise bare rapporterte inngangsbiter for den sloten. De opprinnelige nullbaserte wire-adressene beholdes, og endringstellingen gjelder de synlige radene. Hele området leses fortsatt; filtreringen endrer verken forespørselen, historikken eller prosjektmappingen. En slot uten digitale inngangsbiter viser en tom oversikt med forklaring, ikke et annet områdes verdier.

Filteret er bare tilgjengelig når rackbeskrivelsene og inngangsbredden er konsistente. Rapportert slot er ikke bekreftet fysisk terminal- eller diagnosebetydning. Racktabellen har tydelige rader og markerer valgt slot. En oppdaget slot som ikke finnes i prosjektet kan velges uten å opprette eller erstatte moduler.

## Eksport av labmålinger (GUI v0.379.0)

Copy shown CSV kopierer de viste radene til utklippstavlen. Export shown CSV åpner en lagringsdialog. Modulfilteret respekteres, men wire-adressene omnummereres ikke. Hver rad inkluderer endepunkt, Unit ID, funksjon, opprinnelig forespørselsområde, adresse, rapportert posisjon, råverdi, eventuell sammenlignbar forrige verdi, endringsindikator, tidsstempler i Unix-sekunder, historisk målingstype, siste lesetilstand og eventuell feil. Registerverdier inkluderer hex og alternativ INT16-tolkning; dette er fortsatt ingen skalering.

Eksporten starter ingen lesing og endrer ingen enheter eller mapping. Ved pågående eller feilet ny lesing er dataene fortsatt siste vellykkede historiske måling, med dette angitt i eksporten. CSV-felt siteres og behandles på samme måte som Watch-eksport ved regnearkformler. Filtrert eksport er en delmengde og merkes eksplisitt.

## Test kanalens adresse (GUI v0.380.0)

Read channel address ved en kanal sender én FC01/02/03/04-lesing av den konfigurerte nullbaserte adressen, med koblerens IP/port og Unit ID. Knappen er utilgjengelig ved ugyldig endepunkt, ugyldig kanaldefinisjon eller mens samme moduls leser er opptatt. Semantisk variabelanalyse er ikke nødvendig for en rålesing.

Resultatet viser opprinnelig kilde, slot, kanalnavn og om adressen var markert kontrollert da forespørselen ble sendt. Ved BOOL inne i et register leses ett helt råord; labelen oppgir bitnummeret og dette er ikke en ferdig dekodet BOOL-verdi. Det forekommer ingen utgangsskriving. Ubekreftede adresser kan prøveleses, men forblir ubekreftet. En vellykket lesing er ikke bevis på riktig fysisk kanal.

Hver runtime/kobler/slot har separat historisk leseresultat i økten. Resultater sammenlignes og eksporteres som i det øvrige direkte-leseverktøyet. Kanalnavn/adresse og lesetilstand bindes til forespørselen, og endret definisjon endrer ikke etiketten på en tidligere måling. Ingen runtime-mapping aktiveres.

## BOOL inne i register (GUI v0.381.0)

Ved Read channel address for en BOOL i FC03/FC04 vises nå Selected register bit med TRUE/FALSE, eventuell forrige bitverdi og en separat endringsindikator. Hele råordet beholdes i tabellen. Bitnummer 0 er minst signifikante bit i det dekodede 16-bit Modbus-ordet; gyldig område er 0–15. Råordet kan endre seg selv om den valgte biten er uendret.

Bitvalget lagres i forespørselens metadata, ikke som en etterfølgende tolkning fra dagens kanalinnstillinger. Et annet bitvalg starter nytt sammenligningsgrunnlag. CSV har ekstra kolonner selected_bit, selected_bit_value, previous_selected_bit_value og selected_bit_changed. Uten valgt registerbit er disse tomme. Dette er teknisk bitdekoding, ikke automatisk fysisk kanalbekreftelse.

## Flere koblere og prosjektbytte (GUI v0.382.0)

Scan-resultater, digitale/word-baserte avlesninger, filtre og feil beholdes separat per runtime-ID og kobler-ID. Scan av en annen kobler erstatter ikke tidligere resultater. Resultatkøer behandles i I/O-visningen også når den aktuelle koblerens panel er sammenfoldet. Dette starter ingen nye forespørsler og innebærer ingen automatisk nettverkspolling.

Nytt prosjekt og vellykket prosjektåpning tømmer historiske scan-/kanalresultater, modulvalg og det direkte leseverktøyet. En mislykket prosjektåpning nullstiller ikke eksisterende I/O-data. Data for fjernede koblere og kanallesere for fjernede moduler ryddes ved neste I/O-visning. Resultater lagres ikke i prosjektfilen og skal ikke oppfattes som gjeldende fysisk tilstand.

Separate kobleres arbeider/resultater og avsluttet worker-feil er verifisert med lokale testdata. Flere fysiske koblere er ikke testet i LAB; live-verifiseringen gjelder fortsatt 192.168.10.225.

## Gjennomgå digitale adresseforslag (GUI v0.383.0)

Et ferdig scan for samme endepunkt og Unit ID kan gi Draft digital input addresses ved valgt modul. Forslaget kobler rapporterte bitposisjoner til input-kanalene i prosjektets rekkefølge. Tabellen viser kanalnavn og nåværende/foreslått nullbasert FC02-adresse. Bruk Apply these draft addresses bare etter at kanalrekkefølgen, inkludert eventuelle diagnose-/tilbakemeldingsinnganger, er gjennomgått.

Forslag avvises ved rapportert I/O-feil, ukjente/inkonsistente digitale beskrivelser, avvikende inngangsantall, manglende inngangsposisjoner eller dupliserte kanal-ID-er. Bare ukontrollerte BOOL-innganger som allerede bruker FC02 uten registerbit er aktuelle. Moduler med kontrollerte inngangsadresser beholdes uten masseoverskriving. Utganger, registerbaserte kanaler og eksisterende variabelmål endres ikke. Endringer gjelder prosjektutkastet og blir ikke skrevet til WAGO eller OpenPLC.

Adresseforslagene bruker et historisk scan, ikke en ferskhetsgaranti. Brukeren må bekrefte faktiske terminaler ved signalkontroll. Apply setter ingen adresser til kontrollert. Analoge og digitale utgangsadresser foreslås ikke i denne versjonen.

## Angre anvendte adresseutkast (GUI v0.384.0)

Undo applied address drafts gjenoppretter tilstanden før siste adresseforslag som faktisk endret modulen. Knappen krever at hele kanaloppsettet fortsatt er identisk med tilstanden rett etter anvendelsen. Senere endringer i adresser, navn, kontrollstatus, variabelmål, kanalrekkefølge eller kanalantall gjør angringen utilgjengelig. Dette beskytter senere arbeid mot overskriving.

Angregrunnlaget er separat per runtime/kobler/slot og finnes bare i økten. Det nullstilles ved prosjektbytte og ryddes for fjernede moduler. Angring krever ikke et nytt eller vellykket scan og starter ingen nettverksoperasjon. En anvendelse uten faktisk endring og en mislykket anvendelse erstatter ikke forrige angregrunnlag. Det finnes ett angretrinn for adresseforslag, ikke generell angrehistorikk for alle mappingendringer.

## Gjenta adresseutkast (GUI v0.385.0)

Redo address drafts gjentar siste angrede adressehandling med nøyaktig den tidligere lagrede kanalkonfigurasjonen. Hele kanaloppsettet må fortsatt samsvare med tilstanden etter Undo. Ved senere endringer i adresser, navn, kontrollstatus, variable bindinger eller kanalstruktur blir Redo utilgjengelig. Etter Redo kan handlingen angres igjen.

Et nytt forslag som faktisk endrer kanaler erstatter den tidligere handlingen. En mislykket anvendelse eller en anvendelse uten endring beholder historikken. Historikken er ett angre-/gjentatrinn per modul i økten, og slettes som øvrig I/O-øktdata ved prosjektbytte. Undo/Redo krever ikke scan, sender ingen nettverksforespørsel og bekrefter ingen fysisk kanal.

## Digitale utgangsadresser for lesing (GUI v0.386.0)

Draft digital output readback addresses viser adresseforslag for eksisterende, ukontrollerte BOOL-utganger med FC01. Utgangsbitene fordeles etter de rapporterte digitale modulbreddene; lesebildet begynner ved nullbasert wire-adresse 512. I LAB-racket gir slot 3–6 to utgangsbiter hver (512–519) og slot 7 fire (520–523). Dette er forslag til rapportert prosessbilde, ikke fysisk terminalbekreftelse.

Brukeren gjennomgår tabellen og velger Apply draft output readback addresses. Eksisterende kontrollerte utgangsadresser, registerbaserte kanaler og innganger beholdes. Variabelmål endres ikke. Det samme modulvise Undo/Redo-trinnet brukes for siste anvendte inngangs- eller utgangsforslag. Read channel address bruker fortsatt bare lesefunksjoner; ingen skrivefunksjon er implementert.

Live-kontroll 1. november 2026 kl. 20:33:18 UTC: Procerions Rust-klient leste unit 1, FC01, adresse 512, antall 12 fra 192.168.10.225:502. Alle bitene var FALSE. Målingen verifiserer utgangslesebildet, ikke fysisk tilstand ved terminalene eller OpenPLC-utveksling.

## Samlet utgangslesebilde (GUI v0.387.0)

Etter Remote Scan finnes Digital outputs · readback only ved siden av de to eksisterende inngangspanelene. Read once bruker FC01, nullbasert adresse 512 og rapportert antall digitale utgangsbiter. Tomme områder og bilder over 512 biter avvises uten avkorting. Dette er det samme lesebildet som ble live-verifisert i v0.386.0.

Modulfilter og posisjonsetiketter følger rapporterte utgangsbredder og kontrolleres mot scanets totale utgangsstørrelse. Ved valgt slot uten digitale utganger vises ingen rader. Wire-adressene beholdes ved filtrering. Panelet har egen vellykket måling, feilstatus og sammenligningshistorikk samt CSV-kopiering/eksport. Modulfiltrene er separate per prosessområde.

Resultater er uavhengige historiske enkeltmålinger, ikke et samtidig prosessbilde. Utgangslesebildet bekrefter ikke terminalspenning eller fysisk kanalidentitet. Ingen skrivefunksjon eller automatisk polling er lagt til.

## Forenklet Remote I/O-arbeidsområde (GUI v0.388.0)

Én rackliste viser både prosjektmoduler og scanets rapporterte moduler, med felles slotvalg. Ikke-konfigurerte rapporterte sloter beholdes i listen; konfigurerte sloter forsvinner ikke selv om de ikke rapporteres. Listen og valgt moduls arbeidsområde står ved siden av hverandre når bredden tillater det og under hverandre i mindre vinduer.

- Channels / Mapping: kompakte kanalrader med variabelvalg, adresse/kontrollstatus og Read. Details… åpner alle tidligere kanalfelt, inkludert type, retning, funksjon, bitvalg, adressebekreftelse og fjerning. Last channel read viser eksisterende avlesning med sammenligning og eksport når en måling finnes.
- Address suggestions…: eget vindu for relevante inngangs-/utgangsforslag. Gjennomgang, anvendelse og modulvis Undo/Redo er beholdt. Forslag utbrettes ikke i hovedarbeidsområdet.
- Values: velg Digital inputs, Raw words eller Digital outputs. Bare ett område vises samtidig, men alle områders historikk, feil og modulfiltre beholdes. Lesing og CSV-eksport fungerer som tidligere.
- Device setup: navn, IP/port, Unit ID, definisjons-/metadatainformasjon, valgt biblioteksmodul til K-bus og fjerning av kobler. Tekniske scan-størrelser er tilgjengelige på statuslinjens tooltip; rapportert I/O-feil vises fortsatt tydelig.
- Advanced · direct Modbus read: tidligere frittstående leseverktøy, sammenfoldet som standard.

Dette er en visningsendring. Å åpne eller bytte faner starter ingen nettverkslesing, bekrefter ingen adresser og aktiverer ingen runtime-mapping. Prosjektformat og eksisterende kanaldata er uendret. Native layout er kontrollert i smalt/bredt vindu og Device setup; tester dekker felles rackliste og at områdebytte beholder tilstand uten å starte lesinger.

## Kompakt Values-verktøyrad (GUI v0.389.0)

Read once, Selected module only og Export står nå samlet over valgt prosessområde. Export inneholder Copy shown CSV og Save shown CSV…. Begge bruker de viste radene og bevarer samme kilde-, tids-, status- og sammenligningsdata som tidligere. Menyen er utilgjengelig uten synlige avleste verdier, også når et modulfilter gir tomt resultat.

Kilde, Unit ID, funksjon, startadresse, historisk alder, antall viste verdier og endringstall vises kompakt. Eksakt Unix-tid, forespørselens størrelse og sammenligningsprøvens tidspunkt er tilgjengelige via tooltip. Pågående/feilet ny lesing markerer fortsatt tidligere måling tydelig. Eksportmeldinger er forkortet i visningen, med full filsti/feiltekst på hover.

Digitale verdier har fire relevante kolonner uten tomme Hex/INT16-felt. Råord beholder alle tallrepresentasjoner. CSV-kolonnene og bitdekoding for kanalavlesninger er uendret. Dette er en visningsendring uten nye nettverksoperasjoner eller endret prosjektformat.

## Søk i racklisten (GUI v0.390.0)

Søk på modulnavn, kanalnavn eller mappet variabel. Bruk «slot 3», «#3» eller slotnummer for eksakt slotvalg i filteret. Clear viser alle modulene igjen. Valgt moduls arbeidsområde beholdes også når modulen ligger utenfor filteret; dette opplyses ved listen. Søket starter ingen lesing og endrer ingen adresser, mappinger eller målehistorikk.

## Grafisk rack (GUI v0.391.0)

GUI v0.391.0: Remote I/O har grafisk rackvisning med klikkbare sloter og samme kanal-/mappingpanel som listevisningen. Rack/List bytter presentasjon uten å endre prosjektet. Søk demper moduler utenfor filteret og bevarer fysisk slotrekkefølge. Lokale BMP-bilder fra WAGO I/O-Check brukes som illustrasjoner; generiske terminalbilder fastslår ikke eksakt artikkelvariant og viser ingen live LED-status. Uten installerte bilder vises egne skjematiske moduler. WAGO-bilder distribueres ikke med Procerion.

Bildemappen finnes automatisk under ProgramFiles(x86)/WAGO Software/WAGO-IO-CHECK 3/Image. Kobleren bruker Coupler/07500362.bmp; kjente DI/DO/AI-modeller bruker generisk terminalillustrasjon. Ukjente modeller får skjematisk symbol. Bildene lastes én gang per visningsøkt, og bildevisningen starter ingen scan eller lesing. Rack bygges fra prosjektets sloter sammen med eventuelle rapporterte, ukonfigurerte sloter. Ingen ekstra endemodul eller artikkelidentitet utledes fra grafikken.

GUI v0.392.0: Rackvisningen starter kompakt og har Size-justering (140–280 punkter) og Reset. Hver modul viser antall mappede kanaler og en fremdriftslinje; disse beskriver prosjektmapping, ikke fysisk bekreftelse eller runtime-status. Størrelsen beholdes per kobler i inneværende økt. Kanaldata og nettverkslesing er uendret.

GUI v0.393.0: Previous module / Next module følger synlige sloter i nummerrekkefølge uten å hoppe over søkefilteret. Next unmapped går til neste synlige prosjektmodul med umappede kanaler og fortsetter fra starten ved slutten; tomme eller ferdig mappede moduler hoppes over. Valgt modul rulles inn horisontalt ved navigasjon. Klikk på koblerbildet åpner Device setup med IP/port og Unit ID. Navigasjonen endrer ingen kanaldata og starter ingen nettverkslesing.

GUI v0.396.0: Hide / Show overview skjuler og viser rack eller tabell uten å endre valgt modul, mapping eller avlesninger. Når oversikten er skjult, beholdes en kompakt modulvelger og Previous/Next/Next unmapped; velgeren følger søkefilteret. Visningsvalg og rackstørrelse beholdes per kobler i økten, også ved bytte mellom mapping og Values. --show-io-compact åpner kompakt visning uten nettverksoperasjoner. Bygg og streng Clippy-kontroll bestått; normal og kompakt layout visuelt kontrollert.

GUI v0.397.0: Siste kanalavlesning vises direkte på den tilhørende kanalraden med historisk alder, pågående/feilet ny lesing og endringsmarkering. Tooltip viser kilde, adresse, tidspunkt og eventuell forrige verdi/feil. INT tolkes signert og registerbasert BOOL bruker valgt bit; råord, detaljer og CSV beholdes i Last channel read. Kildekontroll inkluderer endpoint, Unit ID, slot, kanal-ID, navn, retning, datatype, funksjon, adresse, bit og adressekontrollstatus; redigert definisjon gjenbruker ikke en gammel verdi som ny kanalverdi. Kun siste vellykkede prøve per modul beholdes som før. Ingen automatisk lesing eller fysisk adressebekreftelse innføres. 621 tester, streng Clippy-kontroll og bygg bestått.

GUI v0.398.0: Manuelle kanalavlesninger beholdes separat per kanal i økten. Lesing av DI2 fjerner ikke lenger verdien på DI1. Ny lesing sammenlignes med forrige vellykkede prøve av samme kanal, også når andre kanaler er lest imellom. Inline-resultater viser fortsatt historisk alder; feil/pågående lesing knyttes til den aktuelle forespørselen. Last channel read og CSV viser siste prøve med korrekt sammenligningsgrunnlag. Historikken er begrenset til 128 kanalkilder per modul og ryddes mot gjeldende definisjoner; fjernede/endrede kilder eller endret endpoint gjenbruker ikke gamle verdier. Ingen automatisk polling eller skriving. 624 tester, streng Clippy-kontroll og bygg bestått.

GUI v0.399.0: Last channel read > Export kan kopiere eller lagre alle beholdte kanalprøver for valgt modul som én CSV. Hver rad beholder egen kilde, adresse, prøve-/sammenligningstid og råverdi/bitdata. Dette er uavhengige historiske enkeltlesinger, ikke et samtidig prosessbilde. Pending/feilstatus knyttes til riktig kanalkilde. CSV har ett felles kolonneoppsett og samme escaping som tidligere. Eksport forblir tilgjengelig når siste prøve er ryddet, men andre gyldige kanalprøver fortsatt finnes. Ingen nye lesinger eller skriving til enhet. 626 tester, streng Clippy-kontroll og bygg bestått.

GUI v0.400.0: Read module starter én manuell sekvens av valgt moduls konfigurerte kanaler, med antall fullførte lesinger og Cancel round. Hele planen (1–128 kanaler, unike ID-er og gyldige lesedefinisjoner) valideres før første forespørsel. Kun én forespørsel er aktiv av gangen; første feil stopper resten. Avbryt og endret endpoint/Unit ID/slot/kanaldefinisjon stanser køen, mens en allerede sendt forespørsel kan fullføre innen sin eksisterende timeout. Mapping av målsymboler påvirker ikke lesedefinisjonen. Fremdrift følges mens Remote I/O-siden er åpen; ingen periodisk polling, utgangsskriving eller automatisk adressebekreftelse. Prøver er individuelle historiske lesinger og kan eksporteres samlet. 631 tester, streng Clippy-kontroll og bygg bestått; knappens plassering visuelt kontrollert.

LAB 1. november 2026: Blink/openplc_v4_1 kjører NavigationDemo med WAGO_Blink1/2 på %QX0.0/0.1 og OpenPLC sin modbus_master-plugin mot 192.168.10.225. To utganger på slot 3 veksler omtrent hvert 2. sekund; FC01-tilbakelesing viste 7 overganger over 36 prøver, øvrige 10 utganger av og I/O-feilkoder 0/0. Reproduserbart eksempel og byggscript ligger i examples/openplc/wago-blink. Modbus-konfigurasjonen er foreløpig en eksplisitt del av denne LAB-pakken; automatisk inkludering av prosjektmapping i vanlig GUI-bygg/opplasting gjenstår. Fysisk terminalspenning/last er ikke målt.
