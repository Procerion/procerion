# Søk i Structured Text · GUI v0.26.0

English: [ST-SOK.md](ST-SOK.md).

Ctrl+F (Cmd+F på macOS) eller Find in ST åpner søkefeltet i den aktive ST-editoren. Søket er bokstavelig tekstsøk, som standard uten skille mellom store og små bokstaver. Match case aktiverer slikt skille.

Next match / Previous match eller F3 / Shift+F3 velger neste/forrige treff og går rundt ved slutten av teksten. Enter / Shift+Enter gjør det samme når søkefeltet har fokus. Enter i kodefeltet beholder vanlig redigering. Esc eller kryssknappen lukker søkefeltet. Treffet velges i editoren og rulles frem. Treffnummer og totalantall vises.

Søk endrer ikke prosjektteksten. Vanlig skriving i kodefeltet når et treff er valgt erstatter markeringen som ved annen tekstmarkering. Søkestrengen beholdes i editorens økt. Hver editor har eget søk, også ST-objekter og deklarasjonsfelt som bruker ST-editoren.

Dette er ikke prosjektsøk eller erstatting. Søket er begrenset til 256 tegn og de første 10 000 treffene; 10000+ angir grensen. Søkeresultater bufres til teksten eller søkeinnstillingene endres. Unicode håndteres med tegnposisjoner slik at norske bokstaver ikke forskyver markeringen. Sammenligning uten skille på store/små bokstaver skjer per Unicode-tegn og utfører ikke full flertegns case folding.

Tester dekker Unicode-posisjoner, store/små bokstaver, tomt søk, treffgrensen, navigering rundt slutten og at Enter ikke konsumeres utenfor søkefeltet.
## Gå til linje · GUI v0.27.0

Ctrl+G (Cmd+G på macOS) eller Go to line åpner linjevalget. Skriv et linjenummer og trykk Enter eller Go. Gyldig område vises ved feltet; ugyldige og for store linjenumre flytter ikke markøren. Editor ruller til linjestart og får tastaturfokus igjen. Escape eller kryss lukker feltet. Gå til linje endrer ikke kildekoden. Unicode, Windows CRLF og siste tomme linje håndteres i tegnposisjoner. Test dekker disse tilfellene samt ugyldige grenser.

## Erstatting · GUI v0.28.0

Søkefeltet har nå Replace with, Replace match og Replace all. Tom erstatning sletter treffteksten. Erstattingen følger Match case og er bokstavelig tekst, ikke regex eller semantisk symbolrefaktorering. Den kan derfor også endre kommentarer, strenger og deler av variabelnavn. Bare aktivt editorfelt berøres; endringen lagres ikke eller lastes opp automatisk.

Replace match erstatter treffet med gjeldende treffnummer. Replace all bruker ikke-overlappende treff fra venstre mot høyre. Nye treff i erstatningsteksten behandles ikke i samme operasjon. Erstattingen bruker samme angremekanisme som ST-import og kan angres med Ctrl+Z. Prosjektet markeres som endret.

Når søkegrensen på 10 000 treff er nådd, deaktiveres Replace all for å unngå en skjult delvis erstatting. Ny tekst over 1 MB avvises. Unicode-posisjoner omregnes til bytegrenser før tekstendring. Tester dekker Unicode, overlapp, tom erstatning og størrelsesgrensen. Dette erstatter den tidligere avgrensningen om at ST-søket ikke har erstatting.

## Linjekommentarer · GUI v0.29.0

Ctrl+/ (Cmd+/ på macOS) i kodefeltet eller Toggle line comment i editorens verktøyrad kommenterer gjeldende linje eller markerte linjer med //. Dersom alle ikke-tomme linjer allerede begynner med // etter innrykket, fjernes kommentarprefikset. Ellers legges det til på de ikke-tomme linjene. Innrykk, tomme linjer og eksisterende linjeskift beholdes. En markering som slutter ved starten av neste linje tar ikke med den linjen.

Operasjonen markerer de berørte linjene og bruker editorens eksisterende angrehistorikk. Den er tekstbasert og tolker ikke flerlinnende strenger eller blokkommentarer semantisk. Den valgte compilerens språkprofil avgjør støtte for //; OpenPLC-flyten støtter denne kommentartypen. Ingen automatisk lagring eller opplasting skjer. Tester dekker Unicode, CRLF, linjegrense, blandede kommentarer og tomme linjer.

## Innrykk på markerte linjer · GUI v0.30.0

Tab når tekst er markert rykker de berørte linjene inn med fire mellomrom. Shift+Tab fjerner én innledende tabulator eller inntil fire innledende mellomrom per linje. Indent og Outdent i verktøyraden kan også brukes på gjeldende linje. Tomme linjer tilføres ikke nye mellomrom. Unicode, CRLF og markering som slutter ved neste linjestart håndteres som for linjekommentarer. De berørte linjene markeres etter operasjonen, og endringen kan angres med Ctrl+Z.

Vanlig Tab uten markering håndteres fortsatt av editoren eller kodeforslagene. Shift+Tab avviser innrykk i stedet for å godkjenne et forslag. Dette er en tekstoperasjon, ikke en ST-formatterer, og undersøker ikke strenger eller kommentarer semantisk. Test dekker rundtur, norske tegn, linjeskift, tabulatorer, korte innrykk og tomme linjer.

## Dupliser linjer · GUI v0.31.0

Ctrl+D (Cmd+D på macOS) eller Duplicate lines kopierer hele gjeldende linje eller alle berørte linjer under originalen. Kopien markeres. Markering som slutter ved starten av neste linje tar ikke med neste linje. Eksisterende linjeskift bevares; ved siste linje uten linjeskift legges en separator mellom original og kopi. CRLF brukes som ny separator dersom dokumentet inneholder CRLF, ellers LF. Tom linje kan også dupliseres.

Operasjonen går gjennom editorens angrehistorikk og kan angres med Ctrl+Z. Resultat over editorens grense på 1 MB avvises. Dette er tekstduplisering, uten automatisk omdøping eller kontroll av ST-semantikk. Test dekker Unicode, CRLF, flere linjer, siste linje og tomt dokument.

## Kompakt ST-verktøyrad · GUI v0.32.0

Duplicate lines, Indent, Outdent, Toggle line comment og Go to line finnes nå under Edit ST i editorens verktøyrad. Find in ST, Open ST file og Save ST file står fortsatt direkte i raden. Hurtigtastene er uendret. Endringen samler kommandoer som tidligere tok mye plass i smale editorpaneler.

## Deklarasjonsoversikt · GUI v0.33.0

Declarations i ST-verktøyraden viser navngitte PROGRAM, FUNCTION, FUNCTION_BLOCK og TYPE med linjenummer fra aktivt editorfelt. Velg en oppføring for å markere navnet og rulle deklarasjonen frem. Oversikten bufres til tekst eller språkprofil endres. Kommentarer og strenger tolkes ikke som deklarasjoner; Unicode og CRLF gir riktige posisjoner.

Dette er en lokal, leksikalsk navigasjonshjelp, ikke LSP, symboloppløsning eller bekreftelse på gyldig ST. Bare et identifikatornavn direkte etter deklarasjonsnøkkelordet (med mulig mellomrom eller kommentar imellom) registreres. Ekstra typer i samme TYPE-blokk og leverandørspesifikke modifikatorer er foreløpig ikke fullstendig støttet. Listen begrenses til 2000 deklarasjoner. Test dekker navn, kommentar-/strengfiltrering, Unicode-posisjon og linjenummer.

## Markørposisjon · GUI v0.34.0

ST-editorens egen statusrad viser linje, kolonne og antall markerte tegn. Linje og kolonne er én-basert og regnes i Unicode-tegn, ikke UTF-8-byte eller visuelt utvidet tabulatorbredde. CR i CRLF øker ikke kolonnen. Klikk på posisjonen for å åpne Go to line. En fast plass reserveres under rullefeltet slik at statusraden ikke skyver innholdet ved vanlige markørendringer. Tester dekker norske tegn, CRLF, tabulator, tom tekst og markørposisjoner utenfor teksten.

## Flytt linjer · GUI v0.35.0

Alt+pil opp og Alt+pil ned flytter gjeldende eller markerte ST-linjer forbi nabolinjen. Kommandoene finnes også under Edit ST. Blokken markeres etter flytting, og handlingen kan angres med Ctrl+Z. Øverste blokk flyttes ikke opp, og nederste blokk flyttes ikke ned. Markering som slutter ved neste linjestart tar ikke med neste linje.

Linjeinnholdet flyttes mens dokumentets eksisterende linjeskift beholdes på sine posisjoner, også når siste linje mangler linjeskift. Operasjonen er tekstbasert og foretar ikke ST-validering eller automatisk opplasting. Test dekker blokker, Unicode, CRLF, siste linje og dokumentgrenser.

## Lokal deklarasjonsnavigering · GUI v0.92.0

Sett markøren i eller rett etter et lokalt variabelnavn og trykk F12, eller velg
Go to local declaration fra Edit ST. Deklarasjonen markeres og rulles frem.
Alt+Venstre eller Back to previous position går tilbake til posisjonen før siste
F12-hopp. Tilbakeposisjonen forkastes hvis kildeinnholdet er endret.

Oppslaget bruker tokenisering og samme lokale deklarasjonsgrunnlag som
kodeforslagene. Det gjelder enkle variabler i VAR/VAR_INPUT/VAR_OUTPUT/VAR_IN_OUT/
VAR_TEMP i gjeldende PROGRAM, FUNCTION eller FUNCTION_BLOCK i samme editorfelt.
Navn sammenlignes uten skille mellom store og små bokstaver. Kommentarer og
strenger ignoreres; navn etter punktum og tvetydige deklarasjoner avvises.
Inline STRUCT-felter foreslås ikke lenger som selvstendige lokale variabler.

Dette er lokal navigering, ikke LSP eller semantisk typeoppslag. Oppslag på tvers
av prosjektfiler, globale variabler, AT-deklarasjoner, medlemmer, metoder og
biblioteksymboler gjenstår. Navigering endrer ikke kildekode eller PLC-program.

## Finn lokale referanser · GUI v0.93.0

Shift+F12 eller Edit ST → Find local references åpner en liste med linjenummer
og kodeutdrag for den lokale variabelen ved markøren. Deklarasjonen er med i
listen. Klikk et treff for å markere det i editoren; Alt+Venstre går tilbake.
Listen viser opptil 2000 treff. Endres kilden, deaktiveres gamle treff og et nytt
søk må kjøres.

Oppslaget er leksikalsk, avgrenset til samme program/funksjon og samme editorfelt.
Kommentarer, strenger, andre POUs og navn etter punktum holdes utenfor.
Det gir ikke typebasert referanseanalyse, lesing/skriving-klassifisering eller
prosjektomfattende LSP-referanser. Inline STRUCT-felter holdes også utenfor.

## Lokal symbolinformasjon · GUI v0.96.0

Ctrl+I (Cmd+I på macOS), eller Edit ST → Local symbol information, viser navnet,
deklarert type, VAR-område og deklarasjonslinje for en entydig lokal variabel ved
markøren. Knappen Go to local declaration markerer deklarasjonen; Alt+Venstre går
tilbake. Informasjonen ugyldiggjøres hvis kildekoden endres mens vinduet er åpent.

Oppslaget bruker samme lokale avgrensning som F12. Typevisningen gjengir
deklarasjonen, uten startverdi. Den verifiserer ikke at typen eller et bibliotek
finnes, og utfører ikke typeinferens. Globale variabler, medlemmer og oppslag på
tvers av filer er fortsatt ikke med. Inline strukturer vises som STRUCT uten
medlemsoppslag.

## Portforslag etter punktum · GUI v0.97.0

Skriv punktum etter en entydig lokal instans, for eksempel Timer. med Timer : TON.
Editoren foreslår IN/PT/Q/ET for TON/TOF/TP, CU/R/PV/Q/CV for CTU,
CD/LD/PV/Q/CV for CTD og CLK/Q for R_TRIG/F_TRIG. Portforslagene viser retning
og deklarert standardtype. Tab eller Enter setter inn bare portnavnet, og
Ctrl+Space kan åpne forslagene manuelt. CTU og CTD finnes også blant typeforslagene.

Navn på instanser og prefikser matches uten skille mellom store og små bokstaver.
Ukjente/dupliserte instanser, sammensatt tilgang som Device.Timer., arrays og
lokalt definerte typer som skygger standardnavn får ikke standardportforslag.
Det er ingen generell medlems- eller typeoppløsning. Forslagene er veiledning og
bekrefter ikke bibliotektilgjengelighet eller at målplattformen støtter blokken.
De endrer verken runtime-capabilities eller compileroppsett.

## Porter fra egne funksjonsblokker · GUI v0.98.0

Portforslag etter punktum kan nå hentes fra en entydig FUNCTION_BLOCK-definisjon
i samme editorfelt som instansen. VAR_INPUT, VAR_OUTPUT og VAR_IN_OUT vises med
navn, deklarert type og område. VAR og VAR_TEMP foreslås ikke som offentlige porter.
Koden leses som tekst; typer og tilgangsregler valideres fortsatt ikke semantisk.

En egen definisjon som heter TON bruker sine egne deklarerte porter fremfor de
innebygde standardforslagene. Dupliserte blokkdefinisjoner eller offentlige
portnavn gir ingen forslag. Typealiaser, arrayelementer, nestet tilgang, arv og
porter definert i andre POU-editorfelt eller bibliotekpakker løses ikke ennå.
Bare direkte deklarerte porter tas med. Dette utvider v0.97-forslagene, uten å
endre compiler- eller runtime-støtte.

## Navigasjon til egne blokkporter · GUI v0.99.0

F12 og Ctrl+I støtter nå direkte offentlige porter på lokale instanser av
FUNCTION_BLOCK som er definert i samme ST-kilde. F12 på Motor.Ready går til
Ready-deklarasjonen; Alt+Venstre går tilbake. Symbolinformasjon viser deklarert
type, VAR-område og linje. Private variabler og tvetydige navn løses ikke.

Standardbibliotekets veiledende portforslag har ingen lokal kildedeklarasjon å
hoppe til. Navigasjon på tvers av editorfelt, typealiaser og nestet medlemstilgang
er fortsatt ikke implementert. Shift+F12 søker fortsatt lokale variabler, ikke
referanser til blokkporter. Dette er lokal tekstbasert navigasjon, ikke full LSP.

## Referanser til blokkporter · GUI v0.100.0

Shift+F12 på Motor.Ready viser deklarasjonen av Ready og direkte bruk av denne
porten på den valgte Motor-instansen i samme POU. Andre instanser med samme
portnavn tas ikke med. Kommentarer og tekststrenger ignoreres; treff kan klikkes
for navigasjon. Dette utvider begrensningen beskrevet for v0.99.

Oppslaget krever en entydig offentlig port i en FUNCTION_BLOCK-definisjon i samme
ST-kilde. Det søker ikke alle instanser på tvers av prosjektet og løser ikke
nestede medlemmer eller standardbibliotekets porter. Søket er fortsatt
tekstbasert og erstatter ikke semantisk analyse.

## Filtrering og navigasjonseksempel · GUI v0.101.0

Referansevinduet har et tekstfilter som begrenser de viste treffene etter innhold
på kildelinjen. Filteret nullstilles ved nytt søk. Treffantallet viser fortsatt
totalt antall referanser; visningen er fortsatt begrenset til de første 2000.

Åpne examples/st/block-navigation.st med «Open ST file» i ST-editoren.
Sett markøren på Ready i Motor.Ready og prøv F12, Alt+Venstre, Ctrl+I og
Shift+F12. Referansesøket skal vise portdeklarasjonen og de to Motor.Ready-
brukene, uten Other.Ready. Eksemplet har ingen fysiske I/O-adresser.
Dette er et editoreksempel; det er ikke kjørt mot runtime som del av denne endringen.

## Kopiering av referansetreff · GUI v0.102.0

Referansevinduet kan kopiere de viste treffene til utklippstavlen, med linjenummer
og kildetekst. Tekstfilteret gjelder også kopieringen. Ved nytt søk tømmes filteret.
Vinduet og de nye kontrollene har tekster på engelsk, norsk, tysk og fransk.
Symboltekstene omfatter nå også blokkporter. Ingen prosjektfiler endres.

## Frem og tilbake · GUI v0.103.0

Etter Alt+Venstre kan Alt+Høyre gå frem til posisjonen du kom fra. Begge valg
finnes også i Rediger ST-menyen. Dette gjelder én navigeringsrunde mellom to
posisjoner, ikke en full historikk. Et nytt deklarasjonshopp eller referansehopp
erstatter frem-posisjonen. Hvis kildekoden er endret, forkastes gamle posisjoner
ved bruk slik at de ikke peker til feil tekst.

## Navigasjonshistorikk · GUI v0.104.0

Alt+Venstre og Alt+Høyre støtter nå flere navigeringshopp, med inntil 64
posisjoner i hver retning. Deklarasjonshopp, valg av referanse og strukturfunn
registrerer posisjonen du forlater. Et nytt hopp etter tilbakenavigasjon
forkaster fremovergrenen. Identiske etterfølgende posisjoner lagres bare én gang.

Historikken gjelder samme uendrede ST-kilde, og lagres ikke i prosjektfilen.
Kildeendringer forkaster gamle posisjoner ved neste oppslag eller navigering.
Dette erstatter begrensningen til to posisjoner beskrevet for v0.103.

## Historikk for linjehopp og oversikt · GUI v0.105.0

«Gå til linje» (Ctrl+G / Cmd+G) og valg i programoversikten registrerer nå
posisjonen du forlater. Alt+Venstre og Alt+Høyre kan dermed brukes også etter
disse hoppene. Vanlig markørflytting og tekstsøk fyller ikke historikken.

Rediger ST-menyen har «Tøm navigasjonshistorikk». Dette tømmer begge retninger
uten å endre kildetekst, markør eller prosjektfiler. Menyteksten finnes på alle
fire GUI-språk. Historikken er fortsatt lokal for editoren og begrenset til
64 posisjoner i hver retning.

## Gå til linje og kolonne · GUI v0.106.0

Ctrl+G / Cmd+G godtar nå både linjenummer og linje:kolonne, for eksempel 12:8.
Linjer og kolonner telles fra 1. Kolonnen teller Unicode-tegn, ikke byte eller
visuell tabulatorbredde. Posisjonen like etter siste tegn på linjen er gyldig;
kolonner utover denne og ugyldig syntaks avvises. CRLF teller ikke som synlige
kolonner. Bare linjenummer går fortsatt til starten av linjen.

Hoppet lagres i navigasjonshistorikken og kan reverseres med Alt+Venstre.
Inndatahintet finnes på alle fire GUI-språk.

## Gjeldende posisjon i linjehopp · GUI v0.107.0

Når «Gå til linje» åpnes, fylles feltet med gjeldende linje:kolonne.
Hele verdien markeres automatisk slik at en ny posisjon kan skrives direkte.
Dette gjelder både hurtigtasten og menyvalget. Å åpne feltet endrer ikke kilden
eller navigasjonshistorikken; historikken registreres først når et hopp utføres.

## Søk i deklarasjonsoversikten · GUI v0.108.0

Deklarasjonsoversikten kan filtreres etter navn eller deklarasjonstype, uten
skille mellom store og små bokstaver. Søk eksempelvis etter Motor eller
FUNCTION_BLOCK. Listen kan også sorteres alfabetisk; kildeorden er standard.
Filtrering og sortering endrer bare visningen, ikke kildetekst eller byggerekkefølge.

Valg av et treff bruker fortsatt navigasjonshistorikken. Innstillingene gjelder
den lokale editorøkten og lagres ikke i prosjektfilen. Oversikten viser fortsatt
PROGRAM, FUNCTION, FUNCTION_BLOCK og første typenavn etter TYPE, med inntil
2000 deklarasjoner; dette er ingen full semantisk symbolindeks.

## Flere datatyper i samme seksjon · GUI v0.109.0

Deklarasjonsoversikten viser nå flere direkte deklarerte datatyper i samme
TYPE … END_TYPE-seksjon. Alias, STRUCT, enum og ARRAY kan dermed finnes via
navnesøk og velges for navigasjon. Felt i nestede strukturer og enum-verdier
tas ikke med som egne toppnivåtyper. Dette utvider begrensningen for v0.108.

Oversikten er fortsatt tekstbasert. Typene blir ikke validert eller løst
semantisk, og dette endrer ikke compilerens støtte for de enkelte typene.

## Kodeforslag for egne typer · GUI v0.110.0

Kodeforslag inkluderer nå entydige navn fra TYPE-seksjoner og FUNCTION_BLOCK-
definisjoner i samme ST-kilde. Skriv for eksempel TD for å få TData foreslått,
eller bruk Ctrl+Space. Flere typer i samme TYPE-seksjon støttes. Felter i
strukturer, enum-verdier og navn i kommentarer eller strenger tas ikke med.

Dupliserte typenavn foreslås ikke som egne typer. Lokale variabelnavn beholder
prioritet dersom navnene kolliderer. Forslagene følger samme prefiksregler som
dagens kodehjelp og er ikke begrenset til deklarasjonskontekst. De validerer
ikke typer, biblioteker eller målplattform og henter ikke typer fra andre
editorfelt eller prosjektfiler.

## F12 på egne typer · GUI v0.111.0

F12 på et entydig egendefinert typenavn rett etter kolon eller ARRAY … OF
går nå til TYPE- eller FUNCTION_BLOCK-deklarasjonen i samme ST-kilde.
Eksempel: VAR Motor : Drive; gir navigasjon fra Drive til FUNCTION_BLOCK Drive.
Alt+Venstre returnerer til bruksstedet. Navn matches uten skille på bokstavstørrelse.

Dette er direkte tekstbasert navigasjon, ikke aliasoppløsning eller typekontroll.
Ukjente og dupliserte typenavn får ikke et mål. Standardtyper uten lokal kilde,
navnerom og typer i andre editorfelt løses ikke. Ctrl+I og Shift+F12 er ikke
utvidet til generell typeinformasjon eller typereferanser i denne endringen.

## Symbolinformasjon for egne typer · GUI v0.112.0

Ctrl+I på et eget typenavn etter kolon eller ARRAY … OF viser nå navnet,
deklarasjonsformen, TYPE/FUNCTION_BLOCK og linjenummer. Knappen for å gå til
deklarasjonen bruker samme mål som F12 og registrerer navigasjonshistorikk.

Alias vises slik det er deklarert, uten rekursiv oppløsning. STRUCT vises som
STRUCT uten å liste interne felter; funksjonsblokker identifiseres som
FUNCTION_BLOCK. Andre typeuttrykk vises som et begrenset kildeutdrag.
Dette utvider Ctrl+I-begrensningen beskrevet for v0.111. Typereferansesøk med
Shift+F12 og navigasjon på tvers av editorfelt er fortsatt ikke implementert.

## Referanser til egne typer · GUI v0.113.0

Shift+F12 på et eget typenavn etter kolon eller ARRAY … OF viser nå
typedefinisjonen og direkte typebruk i samme ST-kilde, også i andre POU-er
som ligger i dette editorfeltet. TYPE-aliaser som bruker navnet, tas med.
FUNCTION_BLOCK-typer kan søkes på samme måte fra instansdeklarasjonen.

Variabler med samme navn, kommentarer og tekststrenger tas ikke med som
typebruk. Treff kan filtreres, kopieres og klikkes for navigasjon.
Dupliserte typenavn gir ikke treff. Alias følges ikke rekursivt, navnerom og
andre editorfelt søkes ikke, og oppslaget er fortsatt tekstbasert.
Dette utvider begrensningen for Shift+F12 beskrevet for v0.112.
