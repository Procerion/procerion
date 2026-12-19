# Ladder · første editor (GUI v0.265.0)

English: [LADDER.md](LADDER.md).

Opprett et Program via Add Object og velg Ladder Diagram (LD). Dette er lokal
editorstøtte. LD oversettes til ST i eksisterende OpenPLC-byggekjede.

Deklarer BOOL-variabler under Variable declarations. Klikk en kontakt eller
spole i diagrammet for å redigere variabel og type. Variabelen kan skrives inn
eller velges fra BOOL-listen. Verktøylinjen legger til NO/NC-kontakter i valgt
gren, en parallell gren eller et nytt nettverk. Nettverk kan aktiveres,
navngis, flyttes opp/ned og slettes. Grener og kontakter kan slettes fra
utvalgsområdet. Hvert nettverk har én spole.

Kontakter i serie blir AND; parallelle grener blir OR. NC-kontakt negerer
BOOL-verdien. Tom gren er en direkte forbindelse (TRUE). Normal spole tilordnes
hver skann; invertert spole får negert resultat. Set og Reset skriver bare når
betingelsen er TRUE; ellers beholdes verdien. Nettverk evalueres i rekkefølge.
Flere nettverk kan skrive samme variabel; siste utførte tilordning gjelder.
Deaktiverte nettverk genererer ikke ST. Tegningen viser forbindelser og valg,
ikke strømflyt eller faktiske runtime-verdier.

Generated Structured Text viser den genererte programkilden. Bare deklarerte BOOL-
variabler støttes, og feil angir nettverksnummer. Kvalifiserte FB-felt og generelle FB-kall, hopp og nøstede forgreninger gjenstår.
STruC++ 0.7.0 har generert C++ og debugkart for en kombinert ST/FBD/LD-task
med alle spoletypene. Ingen runtime-kjøring er verifisert for Ladder ennå.

Prosjekter lagres i format 4, med strukturerte Ladder-data i egne tabeller.
Gamle prosjekter kan åpnes uten å endres; eksplisitt lagring oppgraderer formatet.
`--show-ladder` åpner et nytt lokalt eksempel uten å kontakte en PLS.

## Bygging og diagnostikk

Velg LD-programmet og bruk Build, eller legg det i Task configuration via
Add Call. Aktivt program og task bygges fra diagrammet, ikke fra objektets
ubrukt ST-kildetekst. Check ST og enhetsanalyse bruker samme generering.
Eksisterende OpenPLC-flyt kan laste opp et vellykket bygg når brukeren
velger dette; denne utviklingsrunden utfører ingen runtime-opplasting.

Klikk lokale nettverksfeil for å velge nettverket. Klikk genererte
kompilator-/analysefeil for å åpne deklarasjoner eller markere nettverket.
Byggefeil navigerer bare når kildeøyeblikksbildet fortsatt stemmer.

Lokal kontroll av v0.230.0: den genererte Ladder-C++-koden er kompilert med
MSVC og kjørt separat for åtte kombinasjoner av innganger og lagret spoleverdi.
Alle ga forventet normal/invertert spole, Set/Reset-rekkefølge og bevaring av
verdi ved falsk betingelse. Dette er ikke en OpenPLC-runtime-test.

Kompilatorbroen testes med `cached_compiler_generates_cpp_for_mixed_ladder_task`
(ignored, krever installert kompilator og oppgitte teststier). Standalone
C++-kontrollen ligger i `crates/studio/tests/fixtures/ladder-scan.cpp`.
Inverterte spoler genereres som sammenligning med FALSE for å unngå en
observert feil i STruC++ 0.7.0 ved NOT rundt sammensatte uttrykk.

## Angre og gjør om

Bruk Undo/Redo-ikonene i Ladder-verktøylinjen. Ctrl/Cmd+Z angrer, mens
Ctrl/Cmd+Shift+Z eller Ctrl/Cmd+Y gjør om når ingen teksteditor har fokus.
I et tekstfelt beholdes teksteditorens egne hurtigtaster; verktøylinjeknappene
bruker diagramhistorikken. Endringer i kontakter, spoler, nettverk og grener
inntar historikken; tekst grupperes per redigeringsøkt. Valg og navigering
endrer ikke historikken. Ny redigering etter Undo forkaster Redo.

Historikken har inntil 32 steg per POU, følger ikke med i prosjektfilen og
startes på nytt ved åpning av prosjektet. Variabeldeklarasjoner håndteres av
ST-editorens egen teksthistorikk.

### GUI v0.232.0 – redigering av kontaktrekkefølge

Velg Before/After for å sette inn en ny NO/NC-kontakt ved valgt kontakt.
Uten kontaktvalg legges den til på slutten av valgt gren. Move left/right
flytter kontakten og beholder valget. Duplicate på nettverket kopierer alle
grener, kontakter, spoleinnstillinger og variabelkoblinger. Kopiens spole
peker til samme variabel til brukeren endrer den. Operasjonene inngår i
Undo/Redo, og grensene på 32 kontakter per gren / 128 nettverk håndheves.

### GUI v0.233.0 – direkte Ladder-redigering

Høyreklikk kontakter for NO/NC, innsetting før/etter, flytting og sletting.
Nye kontakter fra menyen får samme variabel som valgt kontakt til den endres.
Spoler har en meny for normal/invertert/Set/Reset. Delete sletter valgt
kontakt når diagrammet har fokus; tekstfelt, åpne menyer og skrivebeskyttet
visning blokkerer snarveien. Alle endringer støtter Undo/Redo. Tom gren
vises som Direct connection (TRUE). BOOL-variabelvelgeren har søk som
filtrerer på alle søkeord og bare viser deklarerte BOOL-variabler.

### GUI v0.234.0 – flankekontakter

P (stigende) og N (fallende) kan velges i kontaktinnstillingene eller
høyreklikkmenyen. Hver kontakt har eget ikke-retentivt BOOL-minne i hver
programinstans, initialisert FALSE. Flanken gir TRUE i ett programkall.
Variabelen samples ved starten av det aktive nettverket, også når andre
kontakter blokkerer grenen. Deaktiverte nettverk genererer ingen flankeoppdatering.
Eldre Ladder-dokumenter (schema 1) åpnes fortsatt; nye bruker schema 2,
som eldre GUI-versjoner avviser. Prosjektets overordnede format er fortsatt 4.
Undo/Redo og prosjektlagring bevarer kontakttypen.

STruC++ har generert C++ for en blandet ST/FBD/LD-task med flankekontakter.
Den genererte Ladder-koden er kompilert med MSVC og kjørt lokalt: åtte
spolekombinasjoner, åtte flankeskann og uavhengige programinstanser består.
Dette er fortsatt ikke en kjøretest mot OpenPLC-runtime.

Ved første kall med inngang TRUE gir P en puls, fordi forrige verdi starter
på FALSE. N gir ingen første puls når inngangen starter FALSE. Minne er
vanlige programvariabler og overlever ikke ny programinitialisering/nedlasting.
`ProcerionLdState_` er reservert for generert flanke-, puls- og sampleminne.
NO/NC og P/N er egne kontaktvarianter; negert flankekontakt avvises.

### GUI v0.235.0 – TON, TOF og TP i Ladder

Hvert nettverk kan ha én timer før spolen, valgt under Timer before coil.
PT konfigureres fra 1 ms til 1 time. Grenresultatet går til timerens IN; Q
styrer normal/invertert/Set/Reset-spolen. Klikk timerblokken for å velge
nettverket. Deaktiverte nettverk kaller ikke timeren. Bibliotekets TON/TOF/TP
fra den separat installerte STruC++-distribusjonen brukes ved kompilering.

Ladder schema 3 lagrer timertype og PT. Schema 1 og 2 kan åpnes; eldre
GUI-versjoner avviser nye timerdokumenter. Overordnet prosjektformat er 4.
Lagring, duplisering, Undo/Redo og diagnostikknavigering støtter timeren.

Lokal C++-test består for 12 styrte tidspunkter med TON/TOF/TP, sammen med
spole-/flanketester og uavhengige instanser. OpenPLC-runtime er ikke testet
med Ladder-timere ennå. Flere blokker i samme nettverk og synlig ET gjenstår.

TON forsinker innkobling, TOF forsinker utkobling og TP holder en tidsbestemt
puls. Blokken oppdateres én gang per aktivt nettverk/programkall; ingen
separat bakgrunnstråd driver timeren. Ny programinitialisering/nedlasting
nullstiller timerinstansene. Timer before coil = None fjerner blokken.

### GUI v0.236.0 – CTU og CTD i Ladder

Hvert nettverk kan ha én CTU/CTD før eventuell timer og spole. PV er
1–32767; Reset (CTU) og Load (CTD) bindes til deklarert BOOL eller TRUE/FALSE,
med tomt felt som FALSE. CV kan bindes til en deklarert INT-variabel og blir
dermed tilgjengelig i programmet og Watch. Variabelvelgeren filtrerer BOOL/INT.
Telleren vises som egen blokk; klikk velger nettverket og innstillingene.

Biblioteket i installert STruC++ 0.7.0 brukes: CTU teller stigende flanker og
stopper CV ved PV; CTD lastes fra PV og teller ned til 0. CTD starter ved
CV=0/Q=TRUE før Load. Reset/Load har prioritet, og holdt inngang gir ikke
gjentatt telling. Tellerens interne verdi er ikke prosjektdata.

Ladder schema 4 lagrer telleroppsettet; 1–3 åpnes fortsatt. Eldre GUI-er
avviser schema 4. Prosjektformatet er fortsatt 4. Lagring, Undo/Redo,
duplisering og nettverksdiagnostikk støtter tellere. Generert C++ er kjørt
lokalt med 17 telleskann, Reset/Load-prioritet, separate instanser og
kombinert teller/timer. Ingen OpenPLC-runtime-test er utført for dette.

Velg Counter before timer/coil for å legge til eller fjerne telleren.
CV variable er valgfri; tomt felt lar CV være intern. Å endre PV, Reset/Load
eller CV-binding er en diagramendring og inngår i Undo/Redo. Deaktiverte
nettverk oppdaterer ikke telleren. Ny programinitialisering/nedlasting
nullstiller tellerinstansen.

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

### GUI v0.238.0 – mer plass til Ladder

Valgegenskapene kan foldes sammen og starter lukket. Klikk på timer eller
teller åpner egenskapene. CTUD viser CD-, R-, LD-, PV- og CV-bindingene
direkte i blokken, med plass i nettverket til hele blokken. CU og valgt
QU/QD vises ved signallinjen. Dette er statiske bindinger, ikke liveverdier.

### GUI v0.239.0 – Ladder-valg og feilhopp

Klikk på kontakt eller spole åpner nå valgegenskapene, også når samme
element velges på nytt. Teller og timer beholder samme arbeidsflyt.
Navigasjon fra diagnostikk til et Ladder-network åpner egenskapene og
ruller til nettverket. Valg og feilhopp endrer ikke prosjektdata eller
angrehistorikk, og fungerer også ved skrivebeskyttet visning.

Regresjonstester klikker på de tegnede kontaktene/spolene og kontrollerer
at egenskapene blir synlige, uten å gjøre prosjektet endret.

### GUI v0.240.0 - raskere kontaktredigering i Ladder

Valgt kontakt kan dupliseres med Ctrl+D, fra egenskapene eller fra
høyreklikkmenyen. Kopien settes rett etter originalen og beholder variabel,
NO/NC og eventuell P/N-flanke. Kopien velges automatisk. Alt+venstre/høyre
flytter kontakten i samme gren. Egenskapene åpnes etter handlingen.

Hurtigtastene endrer ikke diagrammet når et skrivefelt har fokus, en meny
er åpen eller editoren er skrivebeskyttet. Flytting stopper ved grenens
ender, og duplisering respekterer grensen på 32 kontakter. Begge handlinger
kan angres/gjøres om. Ingen endring av prosjektformat eller runtime-støtte.

### GUI v0.241.0 - parallelle grener i Ladder

Hver gren har en synlig B1/B2-markør ved venstre skinne. Klikk velger
grenen og åpner egenskapene. Menyen Branch i verktøyraden og høyreklikk
på markøren tilbyr duplisering, flytting opp/ned og fjerning. Kopien velges
automatisk og beholder alle kontakter, bindinger og flanketyper.

Handlingene støtter angre/gjør om. Siste gren kan ikke fjernes, og grensen
på 16 parallelle grener gjelder fortsatt. Tomme grener kopieres som direkte
TRUE-forbindelser. Kopierte flankekontakter får egne genererte tilstandsvariabler.
Prosjektformat og runtime-støtte er uendret.

### GUI v0.242.0 - lokale bindingsfeil i Ladder

Diagrammet viser første bindingsfeil for hvert aktivert nettverk før bygging,
med riktig nettverksnummer og Edit bindings-knapp til egenskapene. Kontakter,
spoler og tellerbindinger sjekkes med samme regler som ST-genereringen.
Felles feil i deklarasjoner eller dokumentstruktur vises samlet. Deaktiverte
nettverk inngår ikke i bindingskontrollen.

Resultatet mellomlagres og beregnes på nytt ved endring av diagram eller
deklarasjoner. Navigasjon og gjentatt tegning utløser ikke nye kontroller.
Dette er en lokal bindingskontroll, ikke full ST-typekontroll eller en
erstatning for kompilatorens diagnostikk. Ingen endring av prosjektformat.

### GUI v0.243.0 - presise feilhopp i Ladder

Edit bindings velger nå kontakten som har den viste feilen, også i parallelle
grener, eller åpner spoleegenskapene ved feil på spolen. Tellerfeil åpner
nettverkets telleroppsett. Feilstedet markeres med rød ramme i diagrammet.

Målet bestemmes fra bindingene med samme navne- og typeregler som genereringen,
uten å tolke teksten i feilmeldingen. Første feil per nettverk vises fortsatt.
Navigasjonen fungerer i skrivebeskyttet visning og endrer verken diagram
eller angrehistorikk. Lokal kontroll erstatter ikke kompilatordiagnostikk.

### GUI v0.244.0 - Ladder-egenskaper i høyrepanelet

Den innebygde Selection properties-seksjonen er fjernet fra diagramområdet.
Properties-fanen til høyre viser egenskapene til valgt kontakt, spole, teller
eller timer. Klikk i diagrammet aktiverer fanen automatisk, også om panelet
var skjult. Network/Coil/Counter/Timer-valgene gir tilgang til resten av
nettverkets oppsett. Feltene har etiketter over bindingene og panelet kan rulles.

Valg deles mellom diagram og høyrepanel og holdes separat for hvert objekt.
Bindingsfeil navigerer fortsatt til riktig element. Redigering i høyrepanelet
bruker samme angrehistorikk og målplattformens skrivebeskyttelse. Tester
med separate paneler kontrollerer valg, plassering og angre/gjør om.
Prosjektformat og runtime-støtte er uendret.

### GUI v0.245.0 - enklere variabelvalg i Ladder-egenskaper

Bindingsfeltene viser lokal hjelp under feltet ved ukjent variabel, manglende
påkrevd binding eller feil datatype. Tellerens BOOL-innganger tilbyr TRUE,
FALSE og Unconnected (FALSE) i velgeren. CV-velgeren tilbyr Unbound CV.
Kontakt og spole krever fortsatt en deklarert BOOL-variabel.

Deklarasjonene mellomlagres for feltkontrollen. Valg er testet mot
kodegenereringen, inkludert tomme felt, typefeil og store/små bokstaver.
En GUI-test velger TRUE i den faktiske menyen og kontrollerer binding,
generert kode og angre/gjør om. Ingen endring av prosjektformat.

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

### GUI v0.247.0 - søk og navigasjon i Ladder

Forstørrelsesglasset i Ladder-verktøyraden eller Ctrl+F (uten aktivt skrivefelt)
åpner Find in Ladder. Søket finner nettverksnavn, kontakter, spoler, timer- og
tellerbindinger, inkludert CV/ET. Alle søkeord må finnes, uavhengig av store/små
bokstaver. Også deaktiverte nettverk tas med og merkes. Opptil 200 treff vises.

Klikk på treffet eller bruk Enter på første treff. Diagrammet ruller til
elementet, velger det og åpner riktig egenskapsdel til høyre. Esc lukker søket.
Søk fungerer ved skrivebeskyttet visning, er separat per objekt og endrer
ikke prosjektdata eller angrehistorikk. Treff beregnes fra dagens diagram.

### GUI v0.248.0 - tastaturnavigasjon i Ladder-søket

Pil opp/ned i søkefeltet velger treff i listen. Valgt rad markeres og rulles
frem; Enter åpner dette treffet. Tastene flytter ikke tekstmarkøren samtidig.
Valget stopper ved første/siste treff og nullstilles ved endret søk eller
treffliste, slik at gamle treff ikke åpnes etter endringer i diagrammet.
Esc og musevalg fungerer fortsatt. Søkevalg er bare lokal visningstilstand.

### GUI v0.249.0 - filtre i Ladder-søket

Find in Ladder har typefilter for nettverk, kontakter, spoler, tellere og
timere, samt valg om å inkludere deaktiverte nettverk. Velg en konkret
type uten søketekst for å bla gjennom alle elementer av denne typen.
Filtrering skjer før grensen på 200 treff. Endret filter nullstiller
radvalget, og tastaturnavigasjon og direkte hopp fungerer som før.

Filteret huskes separat per objekt som lokal visningstilstand. Ingen
prosjektdata endres. Tester dekker treff forbi den ufiltrerte grensen,
deaktiverte nettverk og valg av Timers i den faktiske søkemenyen.

### GUI v0.250.0 - finn variabelbruk fra Ladder-egenskaper

Find variable usages i høyrepanelet åpner søket med eksakt variabelbinding.
Menyen tar utgangspunkt i valgt kontakt, spole, teller, timer eller nettverk.
Eksakt søk finner hele variabelnavnet, uavhengig av store/små bokstaver;
Motor gir ikke treff på MotorReady eller nettverksnavn. Konstante BOOL-verdier
og tomme bindinger tas ikke med som variabler.

Søkevinduet har også eget Exact variable binding-valg, kombinert med type-
og nettverksfilter. Treffene gjelder bare det aktive Ladder-objektet, ikke
hele prosjektet eller ST-kode. Menyen virker i skrivebeskyttet visning og
endrer ikke prosjektdata eller angrehistorikk.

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

### GUI v0.252.0 - kopier nettverk mellom Ladder-programmer

Kopier-/lim inn-ikonene i Ladder-verktøyraden bruker et internt Procerion-
utklipp, delt mellom Ladder-objekter mens programmet er åpent. Kopier valgt
nettverk, bytt til et annet Ladder-program og lim inn etter valgt nettverk.
Kommentar, aktivering, kontakter, timer/telleroppsett og variabelnavn følger
med. Deklarasjoner og runtime-tilstand kopieres ikke.

Bindingskontrollen viser variabler som mangler i målprogrammet. Det innlimte
nettverket velges og kan angres/gjøres om. Kopiering virker ved skrivebeskyttet
visning; innliming krever redigeringstilgang og respekterer nettverksgrensen.
Målformatet oppgraderes bare når innholdet krever det. Dette er ikke operativ-
systemets utklippstavle, og utklippet lagres ikke i prosjektet.

### GUI v0.253.0 - sammenfoldbare Ladder-nettverk

Nettverk kan foldes sammen hver for seg eller alle samtidig fra verktøyraden.
Navn, kommentar, feilmelding og en kort oppsummering er fortsatt synlige.
Søk og feilhopp åpner nettverket automatisk. Visningen endrer ikke programmet,
prosjektformatet eller angrehistorikken; nye nettverk starter åpne.

### GUI v0.254.0 - direkte navigasjon mellom Ladder-nettverk

Go to network viser nummer og navn og har et eget søkefelt for nummer, navn,
kommentar og utgangsspole. Flere søkeord kombineres, uavhengig av store/små
bokstaver. Deaktiverte nettverk er også tilgjengelige og merkes i listen.
Previous og Next flytter valget uten å endre rekkefølgen.

Valgt nettverk åpnes, rulles frem og vises i Properties. Navigasjonen fungerer
også i skrivebeskyttet visning og endrer ikke programmet eller angrehistorikken.
Søkefilteret huskes bare i den lokale visningen for hvert Ladder-objekt.

### GUI v0.255.0 - hopp mellom lokale Ladder-bindingsfeil

First issue, Previous issue og Next issue åpner riktig kontakt, spole, timer
eller teller i Properties og ruller diagrammet frem. Sammenfoldede nettverk
åpnes automatisk. Forrige/neste går rundt listen ved første/siste feil.

Kontrollen viser første bindingsfeil per aktivert nettverk. Etter retting
oppdateres listen, slik at neste feil kan vises. Felles deklarasjons- eller
strukturfeil må rettes først; dette erstatter ikke kompilatorens diagnostikk.
Navigasjonen fungerer også i skrivebeskyttet visning og endrer ikke program
eller angrehistorikk. Ingen runtime-forbindelse er nødvendig.

### GUI v0.256.0 - dra Ladder-nettverk til ny plass

Et håndtak med seks prikker i nettverkshodet brukes til å dra nettverket
opp eller ned. En oransje linje markerer plassering før eller etter
målnettverket. Nettverkene som passeres, beholder sin innbyrdes rekkefølge.

Flyttingen kan angres/gjøres om i ett steg. Sammenfolding følger nettverket,
også når sammenfoldede nettverk dras. Opp/ned-knappene er fortsatt tilgjengelige.
Skrivebeskyttet visning hindrer flytting. Drag fra andre Ladder-objekter eller
fra en eldre versjon av diagrammet avvises; dette er flytting innen ett objekt,
ikke kopiering mellom programmer. Prosjektformatet er uendret.

### GUI v0.257.0 - sett inn Ladder-nettverk der de trengs

Insert network i verktøyraden setter inn før eller etter valgt nettverk.
De samme valgene finnes ved høyreklikk på nettverksnummeret. + Network
legger fortsatt til nederst, også i et Ladder-objekt uten nettverk.

Nye nettverk har en ubundet kontakt og utgangsspole; de kobles ikke automatisk
til Enable/Lamp. Fyll ut bindingene i Properties før bygging. Innsettingen
velger det nye nettverket, åpner Properties og kan angres/gjøres om i ett steg.
Eksisterende nettverk beholder rekkefølge og sammenfolding. Grensen på 128
nettverk og skrivebeskyttelse gjelder fortsatt. Prosjektformatet er uendret.

### GUI v0.258.0 - tastaturvalg i Ladder-variabellister

Variabellistene i Properties gir søkefeltet fokus når de åpnes. Pil opp/ned
velger et treff, Enter binder valgt variabel, og Esc lukker uten å endre
bindingen. Valgt rad markeres og rulles frem i lange lister.

Søk og datatyper gjelder fortsatt: BOOL for kontakter/spoler og styring, INT
for CV og TIME for ET. Endret søk eller deklarasjonsliste nullstiller treffvalget
slik at et gammelt treff ikke settes inn. Musevalg og valg av konstanter eller
ubundet CV/ET er fortsatt tilgjengelig. Filteret huskes lokalt per felt.

### GUI v0.259.0 - bytt Ladder-variabelbindinger med forhåndsvisning

Rebind variable i Properties tar utgangspunkt i bindingene på valgt element
eller nettverk. Velg en annen, allerede deklarert variabel som mål. Dialogen
viser antall bindinger og hvilke nettverk/felt som endres før Apply.
Deaktiverte nettverk kan inkluderes eller utelates.

Byttet gjelder hele, eksakte variabelnavn i det aktive Ladder-objektet,
uavhengig av store/små bokstaver. Kontakter, spoler, tellerstyring, CV og ET
tas med. Datatypen må passe alle berørte felt; ellers avvises hele byttet.
Konstanter, navn, kommentarer, deklarasjoner, ST og andre objekter endres ikke.
Dette er ombinding av diagrammet, ikke prosjektovergripende symbolrefaktorering.

Apply gir ett samlet angresteg. Cancel/Esc endrer ikke diagrammet, og
skrivebeskyttet profil hindrer Apply. Treffene beregnes fra dagens diagram
og deklarasjoner. Prosjektformatet er uendret; ingen runtime-tilkobling brukes.

### GUI v0.260.0 - kontroller treff før ombinding

Treffene i Rebind variable er klikkbare. Klikk på et treff for å velge riktig
kontakt, spole, teller eller timer i diagrammet og åpne Properties. Nettverket
rulles frem og åpnes hvis det er sammenfoldet. Deaktiverte nettverk merkes.

Forhåndsvisningen blir stående åpen, og trefflenken bruker dagens diagram.
Ingen binding endres før Apply. Navigasjonen fungerer også i skrivebeskyttet
visning og gir ikke et angresteg. Prosjektformatet er uendret.

### GUI v0.261.0 - eksporter og importer Ladder-programmer

Export Ladder lagrer diagram og deklarasjoner i en egen .ld.toml-fil.
Import Ladder viser en forhåndsvisning med navn, deklarasjoner og antall
nettverk, og oppretter deretter et nytt Ladder-program på samme enhet eller
i den samme frakoblede applikasjonen. Eksisterende objekter overskrives ikke;
ved navnekollisjon må et nytt navn velges. Import krever redigeringstilgang.

Filformat 1 er separat fra prosjektformatet og er begrenset til 2 MiB, med
inntil 256 KiB deklarasjoner. Ukjente felt/versjoner og ugyldige diagrammer
avvises før oppretting. Uferdige deklarasjoner kan overføres for videre
redigering; dette bekrefter ikke at programmet kan kompileres.

Enheter, task-kall, eksterne biblioteker, passord og runtime-tilstand inngår
ikke. Kontroller bindinger og legg til et task-kall før programmet kjøres.
Import utløser ingen runtime-opplasting. Prosjektformatet er uendret.

### GUI v0.262.0 - ferdige Ladder-eksempler

Ladder examples ved import/eksport åpner to innebygde eksempler gjennom
importforhåndsvisningen: start/stopp med selvhold, og TON/CTU med ET/CV.
Velg navn og bekreft import for å opprette et nytt program. Valg av eksempel
endrer ikke eksisterende logikk og starter ingen runtime-tilkobling.

Filene ligger også i examples/ld som .ld.toml og kan importeres manuelt.
De innebygde eksemplene følger GUI-en og krever ikke at kildefilmappen finnes
på maskinen. Alle innganger starter FALSE, og ingen fysisk I/O er mappet.
README i eksempelmappen beskriver signaler, stoppolaritet og task-oppsett.
Filformatet og prosjektformatet er uendret.

### GUI v0.263.0 - INT-sammenligninger i Ladder

Compare i Properties legger til én sammenligning per nettverk, med =, <>, <,
<=, > eller >=. IN1/IN2 er deklarerte INT-variabler eller desimale heltall
fra -32768 til 32767. Andre datatyper og frie ST-uttrykk avvises. Resultatet
AND-es med kontaktgrenene før teller, timer og spole behandles.

Blokken viser operator og inngangsnavn, kan velges direkte og inngår i
søk, lokale bindingsfeil, feilhopp og Rebind variable. Et nytt INT limits-
eksempel ligger i Ladder examples og examples/ld/int-limits.ld.toml.

Sammenligninger krever internt Ladder schema 8; eldre diagrammer uten feltet
kan fortsatt åpnes. Prosjektformat 4 og Ladder-programfilformat 1 er uendret,
men eldre GUI-versjoner avviser diagrammer med schema 8. Lokal kompilering og
native skannkontroller er utført; ingen runtime-opplasting eller fysisk I/O.

### GUI v0.264.0 - presise inngangsfeil i Ladder-sammenligninger

Lokal bindingskontroll skiller mellom IN1 og IN2 på INT-sammenligninger.
Inngangen med første feil markeres rødt i blokken. First/Previous/Next issue
og Edit bindings åpner Compare og gir riktig inngangsfelt fokus. Treff i
Rebind-forhåndsvisningen peker også til riktig inngang uten å bruke byttet.

Skrivebeskyttet visning tillater inspeksjon, men gir ikke redigeringstilgang.
Vanlig angre/gjør om gjelder for rettinger. Diagram- og prosjektformat er
uendret; dette er lokal bindingsdiagnostikk, ikke runtime-overvåking.

### GUI v0.265.0 - reproduserbart Ladder-labprosjekt

Ladder examples har Comparison, counter and timer. Et komplett, separat
prosjekt ligger i examples/openplc/ladder-pipeline/LadderPipeline.procerion,
med Signals-GVL og tre ordnede 100 ms-task-kall: Stimulus, CompareChain, Observe.
Observe eksponerer testverdier i Watch etter Ladder-kallet. Ingen tilkobling,
opplasting, passord eller fysisk I/O følger åpning av prosjektet.

Prosjektet er lagret/gjenåpnet og lokalt kompilert. Den genererte kallrekkefølgen
bestod 60 native skann og 660 verdiasserts. Labmappen har README og forventet
Watch-CSV; CSV-en er testforventninger, ikke runtime-observasjoner. M4-labtesten
står fortsatt åpen. Generell håndtering av globale navnekollisjoner og manglende
GVL-debugmetadata i ekstern compiler gjenstår; eksempelet bruker Threshold og
en egen Observe-POU. Prosjektformatet er uendret.

## Workspace controls (GUI v0.266.0)

The right-hand **Toolbox** tab provides searchable contacts, coils, timers,
counters and INT comparison tiles. Select a network or branch in the canvas,
then click a tile; Properties edits its bindings. Contacts insert before/after
the selected contact according to Insert settings. A coil tile changes the
network output type; timer and counter tiles change the existing stage while
preserving its preset and bindings. These are offline document edits with undo.
Unsupported/read-only targets cannot apply tiles.

**File / examples** contains Ladder import, export and examples. **Declarations**
opens the existing ST declaration editor in a separate window. The diagram
**ST** button opens generated code in a read-only dialog with Copy ST; invalid
diagrams show the validation error instead. These views do not build or upload.
Both Ladder and FBD have a full-width dashed **Add network** footer after the
last network. Scroll to it when the diagram is taller than the canvas.

## Network variables and parallel branches (GUI v0.267.0)

Use **Variables...** in any network header to set its contact and coil variables.
The dialog also includes bindings for the comparison, timer and counter already
configured on that network. Choose an existing variable of the required type,
or type a new name and press **Declare BOOL / INT / TIME**. The new declaration
is a program-local variable; all networks in the same program can use it.
External/global declarations are never silently replaced with locals.

Declaration creation preserves existing source and rejects duplicates, reserved
names, unsupported types and malformed declaration sections. **Undo declaration**
restores the exact previous declaration text if nothing has since changed it.
Diagram binding edits use the normal diagram history; undoing a diagram edit
keeps declared variables. **Edit declarations as ST...** opens the full editor.
Changes apply immediately; **Done** or Escape closes the dialog.

**+ Branch** adds a parallel branch to that network, with one blank NO contact.
The contact is selected for configuration in Properties; **Variables...** can
choose or declare its binding. The existing 16-branch limit and read-only gating
apply. The entire insertion is one diagram undo step. Empty contact/coil bindings
highlight Variables as the next setup action.

## Search and batch declarations (GUI v0.268.0)

Variable dropdowns in the network Variables dialog include a case-insensitive
search field and only list the required datatype. External declarations remain
available as existing bindings.

After entering several names, **Declare all missing (N)** creates their missing
local declarations together. Hover to review names and datatypes. The complete
candidate is validated first: duplicate references are collected once, valid
constants are ignored, and conflicting types or invalid names block the entire
batch. Empty fields are left for the user to name. **Undo batch declaration**
restores the exact previous declaration text while keeping diagram bindings;
it is disabled if declaration text has changed since the batch.

## Keyboard selection in Variables (GUI v0.269.0)

Opening a variable dropdown focuses its search field. Use Up/Down to highlight
a result and Enter to apply it; arrow navigation alone does not change a binding.
The highlighted result scrolls into view. Changing the search or declaration
choices resets the highlight to the first result. Enter with no matches leaves
the value unchanged. Esc closes the dropdown without applying; a second Esc
closes the Variables dialog. Read-only profiles reject keyboard selection.

## Setup overview (GUI v0.270.0)

Variables shows a count of fields needing attention and explicit messages for
missing required names, undeclared names and incompatible/invalid bindings.
Empty optional timer/counter bindings are excluded from the count. Constants
are accepted only in the fields that support them. This local check does not
replace compilation or validate runtime behavior.

Use **Only fields needing setup** to reduce the list. The filtered field set is
kept stable while editing, so resolving a name or declaring a variable does not
remove its focused row. **Refresh list** recomputes the set; reopening the dialog
also starts with a fresh set. Filtering and refreshing never change bindings or
declaration text and remain available in read-only views.

## Open variables from an element (GUI v0.271.0)

Double-click a contact or output coil to open Variables at that element's exact
binding. A counter opens CV, a timer opens ET, and an INT comparison opens IN1.
The requested field scrolls into view and receives typing focus when editable.
The pending-only filter is turned off for this entry path so it cannot hide the
requested field. Contacts and coils also provide **Variables / declaration...**
in their context menu. Single-click still selects Properties. Opening a view is
not a diagram edit, does not create declarations and adds no undo step. Read-only
profiles allow viewing but do not receive an editable field focus.

## Append a contact on the branch (GUI v0.272.0)

The **+** below each B1/B2/... branch marker opens a contact insertion menu.
Choose NO, NC, rising-edge or falling-edge contact to append it to that branch.
This also works on an empty direct (TRUE) branch. The new contact is unbound;
Variables opens at its exact field so a variable can be selected or declared.
No default signal is assigned silently. Undo restores the previous diagram in
one step. Read-only targets and branches at 32 contacts disable insertion.

## Insert between contacts (GUI v0.273.0)

Select a branch using its B marker or a contact to reveal **+** insertion points
on wires between its contacts. Choose a contact type at a point to insert there.
Existing contacts keep their order and bindings; the new contact is unbound and
Variables opens at its exact position. Insertion is one undo step. Limits and
read-only gating match branch-end insertion. The **+** below the branch marker
continues to append at the end.

## Contact clipboard (GUI v0.275.0)

Select a contact and use **Contact > Copy contact** or Ctrl+C. Paste after the
selection with Ctrl+V, or choose Paste before/after in the contact context menu.
With a branch selected, paste appends to that branch; its marker's context menu
also provides **Paste contact at end**. Normal/negated type, edge mode and variable
binding are preserved. This is Procerion's internal contact clipboard, separate
from its network clipboard; system clipboard text is not parsed into contacts.

Copying is available read-only. Pasting requires an editable destination and
room below the 32-contact limit. Existing contacts retain their order and each
paste is one undo step. Declarations are not imported or created, so check the
destination's binding report. Text-edit focus, open popups and modal layers keep
contact clipboard shortcuts from overriding their input.


### GUI v0.275.0 – flytte Ladder-kontakter med musen

Kontakter kan dras til en ny plass i samme gren eller til en annen gren/network
i samme LD-editor. En gjennomsiktig forhåndsvisning følger pekeren, og en
oransje innsettingslinje viser målet. Kontakttype, flanke og variabelbinding
bevares. Flyttingen kan angres i ett steg. Skrivebeskyttelse og grensen på
32 kontakter per gren gjelder også ved dra-og-slipp. En tom kildegren blir
en direkte TRUE-forbindelse, som ved vanlig sletting. Dette flytter ingen
deklarasjoner og endrer ikke kjørende PLS.


### GUI v0.276.0 – automatisk rulling under kontaktflytting

Ved dra-og-slipp av Ladder-kontakter ruller diagrammet automatisk når pekeren
holdes nær en kant inne i diagramområdet. Dette virker både vannrett og
loddrett, med økende fart mot kanten. Rullingen gjelder bare aktiv kontaktflytting
i samme redigerbare LD-editor og stopper når museknappen slippes eller pekeren
forlater området. Rulling endrer ikke diagrammet eller angrehistorikken.


### GUI v0.277.0 – åpne nettverk under kontaktflytting

Når en Ladder-kontakt holdes over et sammenfoldet nettverk i samme editor,
markeres nettverket med oransje ramme og åpnes etter 0,65 sekunder. Deretter
kan kontakten plasseres i ønsket gren. Ventingen avbrytes når pekeren flyttes
videre eller kontakten slippes. Automatisk åpning endrer bare visningen,
ikke diagrammet eller angrehistorikken. Funksjonen gjelder redigerbare
diagrammer og tar ikke imot drag fra andre editorer.


### GUI v0.278.0 – kopiere kontakter med Ctrl-dra

Hold Ctrl under dra-og-slipp av en Ladder-kontakt for å kopiere i stedet for
å flytte. På macOS brukes Command. Forhåndsvisningen viser «+ Copy contact»
eller «Move contact · Ctrl to copy»; modusen ved slipp avgjør handlingen.
Kopien beholder variabelbinding, NO/NC og flanke. Originalen blir stående,
og kopieringen kan angres i ett steg. Grensen på 32 kontakter gjelder også
kopiering i samme gren. Ingen deklarasjoner opprettes automatisk.


### GUI v0.279.0 – tydeligere mål under kontaktflytting

Forhåndsvisningen av Ladder-kontakter viser nettverk, gren og endelig posisjon
for et gyldig mål. Pekeren viser når plassering er mulig. Fulle grener får rød
markering og forklaring om grensen på 32 kontakter; Ctrl-kopiering tar også
hensyn til denne grensen i kildegrenen. Samme posisjon vises som «No change».
Utenfor en gren vises plasseringshjelp, og over et lukket nettverk vises hjelp
for automatisk åpning. Forhåndsvisningen holdes innenfor vinduets kanter.


### GUI v0.280.0 – klippe ut Ladder-kontakter

«Cut contact» finnes i Contact-menyen, i kontaktens høyreklikkmeny og som
Ctrl+X. Kontakten legges på Procerions kontaktutklippstavle med variabelbinding,
NO/NC og flanke; Ctrl+V kan lime inn i en annen gren eller et annet program.
Utklipping og innliming har hvert sitt angresteg. Deklarasjoner flyttes ikke,
og kildeprogrammets angrehandling endrer ikke utklippstavlen. Skrivebeskyttede
diagrammer kan ikke klippes fra. I tekstfelt beholdes vanlig tekstutklipping.
Fjerning av siste kontakt etterlater en direkte TRUE-gren, som ved sletting.


### GUI v0.281.0 – kopiere hele Ladder-grener

Branch-menyen i verktøyraden og høyreklikk på B1/B2-markøren har «Copy selected
branch» og «Paste branch after selected». Utklippet deles mellom LD-editorer
i samme Procerion-økt. Alle kontakter, typer, flanker og bindinger følger med;
felles spole, timer, teller og deklarasjoner gjør det ikke. Innliming lager
en ny parallellgren etter den valgte og kan angres i ett steg. Maksimum
16 grener per nettverk og 32 kontakter per gren håndheves. Kopiering tillates
i skrivebeskyttet visning, mens innliming krever et redigerbart diagram.
En kopiert tom gren forblir en direkte TRUE-forbindelse.


### GUI v0.282.0 – tastaturnavigasjon i Ladder

Med en kontakt eller gren valgt brukes venstre/høyre piltast til å velge
kontakter i grenen; Home/End velger første/siste kontakt. Opp/ned går til
forrige/neste gren, også på tvers av nettverk, og beholder kontaktkolonnen
så langt neste gren tillater. Tomme grener kan velges. Målnettverket åpnes
og visningen ruller til valget. Navigasjon virker også i skrivebeskyttet
visning og endrer ikke diagrammet eller angrehistorikken. Tekstfelt, popup,
modaler og aktiv dra-og-slipp beholder sine egne tastetrykk. Alt+piltast
beholder den eksisterende funksjonen for å flytte kontakter.


### GUI v0.283.0 – variabeloppsett og innsetting fra tastaturet

Enter åpner Variables-dialogen ved valgt Ladder-kontakt og fokuserer dens
variabelfelt. Med bare en gren valgt åpnes nettverkets variabeloversikt.
Insert setter inn en ubundet NO-kontakt etter den valgte kontakten, eller
sist i valgt gren, og åpner oppsettet direkte. Innsettingen kan angres i
ett steg og følger grensen på 32 kontakter. Enter kan brukes til visning
i skrivebeskyttet diagram; Insert krever redigerbar visning. Tekstfelt,
modifiserte tastetrykk, modal/popup og dra-og-slipp overtas ikke.


### GUI v0.284.0 – dra kontakter fra Ladder-paletten

NO- og NC-kontakter kan dras fra Toolbox til en bestemt plass i en Ladder-gren.
En gjennomsiktig forhåndsvisning viser «Insert contact», og en oransje linje
viser innsettingspunktet. Slipp oppretter en ubundet kontakt og åpner det
tilhørende variabelfeltet direkte. Innsettingen kan angres i ett steg.
Automatisk rulling, åpning av sammenfoldede nettverk og kapasitetsmelding
for fulle grener gjelder også palett-drag. Skrivebeskyttelse og editorscope
håndheves. Vanlig klikk beholder tidligere innsetting ved valgt element;
øvrige palettfliser bruker fortsatt klikk på valgt nettverk.


### GUI v0.285.0 – dra timere og tellere til Ladder-nettverk

TON, TOF, TP, CTU, CTD og CTUD kan dras fra Toolbox til et nettverk. Nettverket
markeres under pekeren, og forhåndsvisningen viser hvilket felles trinn som
settes. Slipp legger til eller endrer timer-/tellertype og åpner Properties.
Hvert nettverk har fortsatt ett felles timertrinn og ett tellertrinn; drag
oppretter ikke frie blokker. Gyldige eksisterende innstillinger beholdes,
og endringen kan angres i ett steg. Automatisk rulling, editorscope og
skrivebeskyttelse gjelder også disse palett-dragene.

Ved bytte fra CTUD til CTU/CTD fjernes CD, LD og valg av QD, som bare er
gyldige for CTUD. PV, Reset og CV beholdes. Dette retter også den tidligere
klikkveien i paletten; Undo gjenoppretter CTUD-oppsettet fullt ut.


### GUI v0.286.0 – dra spoler og sammenligning til Ladder-nettverk

Coil, Negated coil, Set coil, Reset coil og INT comparison støtter nå samme
dra-og-slipp som timere og tellere. Slipp på et nettverk setter felles
spoletypen eller oppretter nettverkets sammenligning og åpner Properties.
Utgangsvariabel, kontakter og øvrige trinn bevares. En eksisterende
sammenligning beholder operator og operander. Endringer har ett angresteg;
slipp som bare åpner en uendret sammenligning lager ikke et ekstra steg.
Skrivebeskyttelse, editorscope, forhåndsvisning og automatisk rulling gjelder.
Network-flisen bruker fortsatt klikk for å opprette et nettverk nederst.


### GUI v0.287.0 – dra nye Ladder-nettverk til riktig plass

Network-flisen i Toolbox kan dras før/etter et eksisterende nettverk. En
oransje linje og forhåndsvisning viser innsettingsposisjonen. Slipp på
«Add network» legger til nederst, også i et diagram uten nettverk. Det nye
nettverket får ubundet kontakt og spole, og Variables-dialogen åpnes for
oppsett. Innsettingen har ett angresteg og bevarer øvrige nettverk.
Automatisk rulling, editorscope, skrivebeskyttelse og grensen på 128 nettverk
håndheves. Klikk på Network beholder den eksisterende funksjonen for å legge
til nederst. Dette fullfører dra-og-slipp for de nåværende Toolbox-flisene.


### GUI v0.288.0 – Ladder-feil samlet i Messages

Lokale Ladder-bindingsfeil vises som klikkbare Error-rader i Messages med
objekt, nettverk og kontakt/spole/timer/teller/sammenligningsinngang som kilde.
Klikk åpner riktig objekt, folder ut nettverket, ruller til elementet og
velger Properties. Deklarasjonsfeil åpner deklarasjonseditoren. Listen gjelder
LD-objektene på aktiv enhet, oppdateres når kilden endres og hopper over
deaktiverte nettverk. Første bindingsfeil per aktivt nettverk vises; dette er
fortsatt lokal kontroll og erstatter ikke kompilatoren.

Duplikatene over diagrammet, inne i nettverket og under Add network er
fjernet. Diagrammet beholder røde elementmarkeringer og en kompakt !-knapp
som åpner Messages. Properties beholder røde feltetiketter med hjelpetekst
ved hover, uten ekstra feillinjer. Feillisten ligger i meldingspanelets eget
rulleområde og er tilgjengelig også når diagrammet fyller et lite vindu.


### GUI v0.291.0 – alle bindingsfeil og tydelig nettverksvalg i Ladder

Ladder-kontrollen viser nå alle ugyldige bindinger i hvert aktivt nettverk,
ikke bare første feil fra kodegenereringen. En ubundet kontakt og spole
gir hver sin Messages-rad og hver sin røde elementmarkering. Det samme
gjelder sammenligningsinnganger, tellerbindinger og timerens ET-binding.
Valgfrie tomme bindinger og gyldige kontrollkonstanter gir fortsatt ikke feil.

Valgt nettverk har tydelig oransje ramme og svak bakgrunnsfarge, også når
en kontakt/spole/blokk er valgt gjennom Messages. Klikk på tom bakgrunn,
ledning eller marg inne i et nettverk velger hele nettverket og åpner
Network Properties. Elementer, tekstfelt og knapper beholder klikkprioritet.
Valg og feilhopp virker også i skrivebeskyttet visning og lager ingen
prosjektendring eller angresteg.
