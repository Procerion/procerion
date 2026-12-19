# Prosjektfiler · GUI v0.251.0

English: [PROSJEKTFILER.md](PROSJEKTFILER.md).

## Schema 4 – Ladder

Gjeldende lagringsformat er 4. Format 1–3 kan åpnes og oppgraderes ved
eksplisitt lagring. Eldre GUI-versjoner avviser format 4. Hver LD-POU har
en egen `ladder`-tabell med schema_version 1–4, ordnede nettverk, grener,
kontakter og spole. LD krever denne tabellen; data valideres før åpning.
Åpning skriver ikke til prosjektfilen og starter ingen PLS-trafikk.


## Schema 3 – fjern-I/O (v0.223.0)

Historisk lagringsschema fra v0.223.0 er 3. Schema 1 og 2 kan åpnes, og oppgraderes ved eksplisitt lagring. Eldre GUI-er skal avvise schema 3 slik at fjern-I/O ikke mistes ved lagring. De eldre schema-beskrivelsene nedenfor gjelder historisk format.

Hver device kan ha `remote_io` med stabile kobler-ID-er, definisjons-ID/versjon, protokoll `modbus-tcp`, buss `k-bus`, IP:port (kan stå tom), Unit ID og moduler. Hver modul har fysisk slot, modellnavn, metadata-versjon og SHA-256 for den importerte XML-kilden. Tom endpoint betyr uavklart adresse, ikke localhost.

Første modell støtter Procerion-utkastet for WAGO 750-362. Den normaliserer ikke kanal-/statusdata og oppretter ingen PLC-variabelbindinger. IP og topologi er prosjektdata; åpning/lagring starter ingen trafikk. Dupliserte kobler-ID-er, slots eller ugyldige kildehasher avvises.

## Tidligere format og arbeidsflyt


Fil → Lagre, Ctrl+S og Lagre som oppretter en `.procerion`-fil. Formatet er lesbar TOML med skjema-versjon 3 og passer for Git. Fil → Åpne prosjekt gjenoppretter prosjektet. Før bytte kan gjeldende prosjekt lagres eller åpningen avbrytes.

Prosjektet inneholder Main-ST, valgt ST-dialekt, enheter med pakke-/modell-ID, ikke-hemmelige tilkoblingsinnstillinger, POU/GVL/DUT-objekter, deklarasjoner og FBD-networks med blokker, koblinger, navn, startverdier, posisjoner og rekkefølge.

Passord, sesjonstoken, kjøretilstand, genererte bygg og Watch-målinger lagres ikke i prosjektfilen. Passord beholdes i operativsystemets passordlager. Etter åpning kobler man til manuelt; eventuell lagret passordprofil kan hentes fra Runtime-tilkobling. Sertifikatstier er lokale og kan måtte endres på en annen maskin.

Adapterpakker følger ikke prosjektfilen. Mangler en nødvendig enhetspakke eller modell, avvises åpningen med forklaring, og gjeldende prosjekt beholdes. Skjemaversjon, størrelsesgrenser, enhets-/objektreferanser og FBD-grafer kontrolleres før bytte. Prosjektfilen kjøres aldri automatisk.

Lagring skriver først til en midlertidig fil og erstatter deretter prosjektfilen. Autosave og gjenoppretting etter krasj er foreløpig ikke implementert. Lagre før vinduet lukkes. UI-oppsett og importert enhetskatalog lagres ikke ennå.

## Nye FBD-blokker

XOR, NAND og NOR supplerer AND/OR/NOT. SR og RS er BOOL-minneblokker: øverste inngang er Set, nederste Reset. SR prioriterer Set; RS prioriterer Reset. Q starter FALSE og beholdes mellom PLC-skann, men ikke over runtime-omstart.

R_TRIG gir TRUE én skann ved FALSE→TRUE. F_TRIG gir TRUE én skann ved TRUE→FALSE. Forrige inngangsverdi starter FALSE; derfor gir en innledende TRUE en R_TRIG-puls, mens en innledende FALSE ikke gir en F_TRIG-puls. Dette er eksplisitt implementert i generert ST.

Statisk lokal forhåndsvisning deaktiveres i diagrammer med minneblokker. Bruk Watch for avlesning på runtime. Én-skannspulser kan falle mellom Watch-avlesningene; Watch er ikke et oscilloskop. TON/TOF/TP og CTU/CTD har faste parameterverdier; numeriske signalporter gjenstår.

De nye blokkene er prøvekompilert gjennom den eksterne STruC++-byggkjeden. Oppførsel mot ekte runtime må verifiseres i lab.

## Main per enhet og migrering

Toppnivåets `main` er lokalt Main. Hver `[[devices]]` har et eget `main`-felt.
Schema 2 krever feltet for hver enhet; tom tekst er tillatt. Nye enheter starter
tomt. Aktiv enhet er en visningstilstand og endrer ikke lagret kildeinnhold.

Schema 1 med ett felles Main kan fortsatt åpnes. Teksten kopieres i minnet til
hver eksisterende enhet og beholdes også lokalt. Originalfilen endres først ved
lagring, som skriver schema 2 med vanlig .bak-mekanisme. Eldre GUI kan ikke lese
schema 2. Editorhistorikk og markørtilstand lagres ikke i prosjektfilen.

## Ladder schema 2 (GUI v0.234.0)

Nye Ladder-dokumenter bruker schema 2. Kontaktfeltet `edge` er valgfritt
(Level når utelatt), med Rising eller Falling for flankekontakter. Schema 1
kan åpnes, men avviser flanker. Ved valg av flanke oppgraderes dokumentet
til schema 2. Eldre GUI-versjoner støtter bare Ladder schema 1 og avviser
disse dokumentene fremfor å miste flankeoppførsel. Prosjektformat 4 beholdes.
Generert flanke-/sampleminne lagres ikke i prosjektfilen.

## Ladder schema 3 (GUI v0.235.0)

Valgfri `timer` på nettverket har `kind` (TON/TOF/TP) og `preset_ms`
(1–3600000). Timer krever Ladder schema 3. Schema 1/2 uten timer åpnes som
før; ved innlegging av timer oppgraderes dokumentet. Eldre GUI-versjoner
avviser schema 3. Timerens interne kjøretidstilstand er ikke prosjektdata.

## Ladder schema 4 (GUI v0.236.0)

Valgfri counter-tabell på nettverket har kind (CTU/CTD), preset (1–32767),
control (Reset/Load-uttrykk) og value (valgfri INT-binding for CV). Tellere
krever Ladder schema 4. Schema 1–3 uten tellere åpnes; ved innlegging av
teller oppgraderes dokumentet. Eldre GUI-er avviser nye dokumenter. Det
overordnede prosjektformatet er fortsatt 4. Intern CV er ikke lagret.

### GUI v0.237.0 – CTUD i Ladder

Ladder har nå CTUD med rung som CU, egne BOOL-valg for CD, Reset og Load,
PV og valgfri INT-binding for CV. Velg QU (CV >= PV) eller QD (CV <= 0)
som signal videre til timer/spole. Tom inngang betyr FALSE. Reset prioriteres
før Load; samtidige stigende CU/CD-flanker kansellerer hverandre. Telleren
begrenser CV til 0..PV med den installerte standardimplementasjonen.

Ladder schema 5 lagrer CTUD og de ekstra bindingene; schema 1–4 åpnes
fortsatt. Prosjektformatet er fortsatt 4. Tilstand som CV lagres ikke.
Generert kode er kontrollert lokalt med kompilator og skanntester, inkludert
begge grenseutganger. Dette er ikke en ny test på OpenPLC-runtime eller fysisk I/O.

### GUI v0.246.0 - ET-binding fra Ladder-timere

TON, TOF og TP kan nå koble ET til en deklarert TIME-variabel. Feltet finnes
under Timer i høyrepanelet, med søkbart TIME-utvalg og Unbound ET for å
fjerne bindingen. Bindingen vises under timerblokken; dette er et variabelnavn,
ikke en liveverdi. Generert ST kopierer ET etter timerkallet og før spolen.
Feil datatype åpner timeregenskapene og markerer timeren.

Ladder schema 6 lagrer det valgfrie elapsed-feltet. Schema 1–5 åpnes fortsatt;
gamle timere uten feltet blir ubundet. Eldre GUI-versjoner avviser schema 6.
Prosjektformatet er fortsatt 4. Timerens interne tilstand lagres ikke.

Koden er testet med lokal kompilator og C++-skannkjøring, med 36 ET-kontroller
fordelt på TON/TOF/TP. OpenPLC-runtime og fysisk I/O er ikke testet i denne runden.

### GUI v0.251.0 - kommentarer på Ladder-nettverk

Network-egenskapene har navn, aktivering og et eget flerlinjefelt for
kommentarer. En kort forhåndsvisning over logikken kan klikkes for å åpne
hele kommentaren i høyrepanelet. Nettverkskommentarer inngår i vanlig søk,
men regnes ikke som variabelbindinger ved eksakt søk.

Kommentarer lagres i Ladder schema 7 og følger med ved duplisering og
angre/gjør om. Schema 1–6 uten kommentarer kan åpnes; feltet er valgfritt
og eldre GUI-versjoner avviser nye dokumenter. Prosjektformatet er fortsatt 4.
Maksimalt 4096 tegn per kommentar. ST-generering tar med kommentaren og
nøytraliserer kommentardelimitere; kildehenvisninger følger nettverket
også etter flerlinjetekst. Lokal kompilator-/kjøretest; ingen runtime-opplasting.

### GUI v0.263.0 - Ladder schema 8

Det valgfrie comparison-feltet lagrer operator og to INT-operander per
nettverk. Feltet krever schema 8; uten feltet er schema 1–7 fortsatt lesbare.
Nye sammenligninger oppgraderer diagrammet, og angre gjenoppretter forrige
innhold/versjon. Operander har maksimalt 128 byte hver. Ukjente operatorer,
felter og diagramversjoner avvises. Prosjektformatet er fortsatt 4, og
separate .ld.toml-programfiler bruker fortsatt format_version 1.
