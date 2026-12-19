# ST-språktjeneste · v0.117.0

English: [ST-SPRAKTJENESTE.md](ST-SPRAKTJENESTE.md).

## Bruk

Velg inngangsprogrammet og trykk Check ST i hovedverktøyraden. Diagnostics-panelet
viser resultater fra compilerens parser og semantiske analyse, inkludert typer.
Klikk på kildested for å åpne riktig ST-fane. Etter hopp til GVL eller annen
avhengighet beholdes opprinnelig inngangsprogram ved neste kontroll.

Konteksten inkluderer valgt program og ST-funksjoner, funksjonsblokker, GVL-er og
DUT-er på aktiv enhet. Før et eget program er valgt, brukes Main. Et FBD-program
kan analyseres via generert ST, men funnene er ikke kartlagt tilbake til blokker.
Som ved bygging inkluderes ikke andre inngangsprogrammer automatisk.

Endringer i konteksten gjør eksisterende resultater utdaterte. Lenker til
utdaterte funn deaktiveres; kjør Check ST på nytt. Vellykket analyse er ingen
bekreftelse på at deploy, fysisk I/O eller målplattformen vil fungere.

## Prosess og protokoll

Rust-klienten starter node scripts/st-language-service.mjs med banen til den
separat installerte STruC++ 0.7.0-pakken. Ingen compilerkode er lenket inn i GUI-et.
Tjenesten benytter det offentlige analyze-grensesnittet, ikke kodegenerering.
JSON-linjer over stdin/stdout har forespørsels-ID, kilde og svar med diagnostikk.
Prosessen gjenbrukes; timeout eller protokollfeil gir feil og ny prosess ved
neste forespørsel. Prosessen avsluttes når klienten lukkes.

Kildegrensen er 1 MB og inntil 200 funn vises. Kompilerte standard-FB-grensesnitt
hentes fra den eksisterende compilerinstallasjonen ved behov. Check ST laster
aldri ned verktøy og lagrer ikke et nytt runtime-artefakt. Installer toolchainen
gjennom eksisterende OpenPLC-bygging først dersom den mangler.

## Avgrensning

Dette er en vedvarende semantisk analysetjeneste, ikke en LSP-implementasjon.
Kontroll er manuell. Lokale forslag, F12, Ctrl+I og symbolinspektør er ennå ikke
koblet til compilerens semantiske modell. Full LSP, incremental dokumentmodell,
formatteringsstøtte, sikker rename og øvrig refaktorering er videre arbeid.

Analyseavvik, ukjente biblioteker og begrensninger i STruC++ gjelder fortsatt.
Ingen runtime-kommando utføres ved analyse. Windows er verifisert; øvrige
plattformer trenger egne integrasjonstester selv om prosessprotokollen er portabel.

## Live ST checks · v0.118.0

Aktiver valget i Diagnostics-panelet. Etter endringer i programkonteksten venter
IDE-en 750 ms før analyse. Videre skriving nullstiller ventetiden. Den vedvarende
tjenesten kjører bare én forespørsel om gangen; det bygges ingen kø med gamle
kildeversjoner. Ved endring under en pågående analyse kontrolleres nyeste versjon
når tjenesten er ledig og skrivepausen er lang nok.

Utdaterte funn er fortsatt markert og ikke navigerbare. Uendret kilde kontrolleres
ikke om igjen automatisk etter en tjenestefeil; bruk Check ST for manuell retry.
Slås valget av, opphører planlagte kontroller. En allerede startet kontroll får
fullføre. Valget er av som standard og lagres ikke i prosjektet eller på disk.

Dette utvider begrensningen til manuell kontroll i v0.117. Det gir fortsatt ikke
LSP-oppslag, semantisk autocomplete, formattering eller trygg refaktorering.

## Semantiske symboler · v0.119.0

Tjenesten eksporterer nå en begrenset, flat oversikt fra compilerens symboltabeller.
Globale kildesymboler og lokale symboler fra programmer, funksjoner og funksjonsblokker
tas med. Hver rad inneholder compilerens navn, symboltype, datatype, scope og
kildested. Navn kan være normalisert til store bokstaver av compileren.
Bibliotek-/standardtyper uten deklarasjon i primærkilden tas ikke med.
Det eksporteres maksimalt 1000 symboler; antallet før begrensning vises også.

Symbols viser modellen etter en vellykket tjenesteforespørsel. Analysefeil gir
en eksplisitt delvis modell; kildeendringer gir en utdatert modell uten aktive
navigasjonslenker. Mens neste kontroll kjører, beholdes forrige modell med sitt
opprinnelige kildeøyeblikksbilde. Den blir ikke fremstilt som resultat for ny kode.

Søk gjelder navn, datatype og scope. Klikk på et symbol for å gå til dets
deklarasjon. Local text model only bruker tidligere lokale oppslag; før første
analyse er lokalmodellen fortsatt tilgjengelig automatisk. Ingen runtime-verdier
presenteres som deklarasjonsdata.

Dette kobler symbolinspektøren til compilerens modell, men F12, Ctrl+I og
autocomplete bruker fortsatt eksisterende lokale tjenester. Namespace-, metode-
og full prosjektindeksering er ikke lagt til i denne milepælen.

## Semantisk F12 · v0.120.0

Ved feilfri, gjeldende analyse eksporterer tjenesten deklarasjonsmål for enkle
VariableExpression-noder fra AST-en. Riktig POU-scope bestemmes av compileren;
scope-oppslaget inkluderer foreldre/globalt scope og håndterer lokal skyggelegging.
Kun deklarasjoner i den analyserte primærkilden inngår. Høyst 2000 mål eksporteres.

F12 eller Go to declaration bruker dette kartet for enkle variabelreferanser.
Mål i andre ST-objekter åpner riktig fane og flytter markøren til deklarasjonen.
Eksempel: Shared i Main kan navigere til Shared i GVL. Gamle analyser og analyser
med feil brukes ikke til semantiske hopp. Lokal tekstbasert navigasjon brukes
fortsatt som reserve, også for allerede støttede lokale typer og blokkporter.

Denne milepælen løser ikke semantiske medlemmer, arrays, dereferering, metoder,
funksjonskall eller genererte FBD-blokker. Alt+Venstre-historikken er fortsatt
lokal for hvert dokument; retur mellom ST-faner må foreløpig gjøres via fanene.
Dette er fortsatt eget prosessgrensesnitt, ikke en LSP-transport.

## Semantisk symbolinformasjon · v0.121.0

Ctrl+I / Cmd+I på en enkel variabelreferanse bruker nå AST-oppslaget til å finne
riktig symbol fra compilerens modell. Navn alene er ikke nok: oppslaget matcher
også deklarasjonens kildeobjekt, linje og kolonne, slik at lokale/globale navn og
flere navn i samme deklarasjonsgruppe kan skilles.

Vinduet viser navn, datatype, symbolkategori, scope og deklarasjonssted.
Go to declaration åpner riktig ST-objekt. Kildeøyeblikksbildet bevares sammen
med informasjonen; endres konteksten, merkes informasjonen som utdatert og
navigasjon deaktiveres. Åpne Ctrl+I på nytt etter en oppdatert kontroll.

Oppslaget krever gjeldende, feilfri analyse. Hvis den ikke har et entydig treff,
brukes eksisterende lokal informasjon som reserve. Støtten er fortsatt begrenset
til enkle variabelreferanser; ikke semantiske medlemmer, arrayelementer, metoder
eller funksjonskall. Vinduet viser deklarasjonsdata, ikke runtime-verdier.


v0.122: Ctrl+I viser også klikkbare brukssteder for enkle variabelreferanser i gjeldende analysekontekst. Oppslag skiller deklarasjoner med samme navn. Listen krever oppdatert, feilfri analyse og er ikke et prosjektomfattende referansesøk. Medlemmer, array-elementer og funksjonskall inngår ikke.


v0.123: Shift+F12 / Find references åpner semantiske brukssteder i symbolinformasjonen når en oppdatert analyse kan løse variabelen. Ellers brukes eksisterende lokalt referansesøk. Ingen endring av kildekode eller runtime.


v0.124: Semantiske referanser kan filtreres på objektnavn, posisjon og kodeutdrag. Copy results kopierer bare synlige treff med objekt/linje/kolonne. Kopiering og navigasjon deaktiveres ved utdatert analyse. Listen viser kildekode, ikke runtime-verdier.


v0.125: Ctrl+I og Shift+F12 kan starte fra variabelnavnet ved compilerens deklarasjonsposisjon i VAR/GVL, ikke bare fra et brukssted. Krever fersk, feilfri analyse. Ved delte deklarasjonsspenn (A, B : BOOL) aksepteres bare navnet som faktisk starter ved posisjonen; andre navn bruker lokal fallback. Typer, kommentarer og initialverdier tolkes ikke som deklarasjonsnavnet.


v0.126: Referansevinduet beholdes ved navigasjon. Forrige/neste treff følger det aktive filteret og stopper ved endene av listen. Valgt referanse markeres. Navigasjon sperres fortsatt hvis kildekonteksten er endret.


v0.127: Navigasjon fra semantiske referanser, deklarasjoner og klikkbare ST-feil markerer hele identifikatoren når den starter ved rapportert posisjon. Posisjoner i kommentarer, strenger eller tegnsetting beholder vanlig markørplassering. Kildekontrollen mot utdaterte linjer beholdes; Unicode og CRLF håndteres med tegnbaserte editorposisjoner.


v0.128: Høyreklikk på en analysert variabel i Symbols-panelet og velg Find variable references for å åpne semantiske brukssteder direkte. Handlingen krever en fersk, feilfri analyse og er deaktivert for andre symboltyper. Resultatet bruker samme filtrering, kopiering og navigasjon som Shift+F12.


v0.129: ST-forslag kan suppleres med analyserte globale variabler fra gjeldende enhetskontekst, med type og deklarasjonskilde. Krever oppdatert, feilfri analyse; Ctrl+Space kan brukes i en gyldig, analysert kilde. Redigering gjør modellen utdatert og fjerner disse forslagene til ny analyse. Lokale forslag beholdes. Ingen globale forslag i kommentarer, strenger, tall eller medlemsoppslag. Dette er et første steg, ikke full semantisk autocomplete eller LSP.


v0.130: Globale kodeforslag kan beholdes fra siste feilfrie analyse mens ett identifikatornavn i en POU-kropp redigeres. Både dokumentet og samlet analysekontekst kontrolleres. Krever en forutgående VAR/END_VAR-seksjon; endringer i deklarasjoner, struktur, tegnsetting, kommentarer eller strenger gir lokal fallback. Dette gjenbruker deklarasjonsforslag, ikke typekontroll av den redigerte koden. F12, referanser og diagnostikk krever fortsatt fersk analyse.


v0.131: Analyserte kodeforslag omfatter også globale funksjoner, funksjonsblokker og datatyper fra ST-objektene i gjeldende analysekontekst. Beskrivelsen viser symboltype, datatype/returtype og kilde. Programnavn og andre POU-ers lokale variabler tilbys ikke. Innsetting legger inn navnet; funksjonsargumenter, parameterhjelp og kontekststyrte typeforslag gjenstår. Reglene for kildeferskhet og begrenset gjenbruk fra v0.130 gjelder fortsatt.


v0.132: Kodeforslag for egne funksjoner og funksjonsblokker viser nå analysert signatur med parameterrekkefølge, navn, datatype, VAR_INPUT/VAR_IN_OUT/VAR_OUTPUT og funksjonens returtype. Signaturen vises også som hint i Symbols-panelet. Interne VAR-variabler tas ikke med. Innsetting er fortsatt bare navnet; aktiv parameter under et funksjonskall og argumentutfylling gjenstår.


v0.133: Signaturhjelp ved markøren viser aktiv parameter i direkte kall til egne analyserte funksjoner. Nestede kall, navngitte argumenter og kommaer i strenger/array-uttrykk håndteres. Medlemskall og lokalt skyggede funksjonsnavn utelates. Hjelpen krever samme ferske/identifikatorbegrensede modell som kodeforslagene; et nytt uferdig kall med endret tegnsetting støttes ennå ikke. Ingen typekontroll av argumentene utføres av denne visningen.


v0.134: Parameterhjelp for egne funksjoner beholdes nå mens nye kall og argumenter skrives i programkroppen. En separat cache sammenligner deklarasjonstokens og kildeidentitet i både dokument og samlet kontekst. Endringer i variabeltyper, funksjonssignaturer eller programnavn fjerner hjelpen til ny feilfri analyse. POU-er med VAR/END_VAR støttes ved gjenbruk; full feiltolerant parsing og typekontroll av uferdig kode gjenstår. Kodeforslag og kildenavigasjon beholder sine strengere regler.


v0.135: Parameterhjelp omfatter lokale og globale instanser av egne analyserte funksjonsblokker. Direkte deklarert FB-type kobles til instansnavnet, og navngitte innganger/utganger vises med retning, også ved =>. Lokale navn skygger globale instanser. Arrays, pekere, nestede medlemmer, typealiaser og standardblokker uten eksportert signatur støttes ikke i denne leveransen. Reglene for deklarasjonscachen fra v0.134 gjelder fortsatt.


v0.136: Ctrl+Space foreslår navngitte argumenter i egne analyserte funksjons- og FB-kall. Tab/Enter setter inn navn med := for innganger/in-out og => for utganger. Tidligere brukte navngitte/posisjonelle argumenter utelates, også ved nestede kall. Forslag gis bare ved starten av et argument, ikke inne i uttrykket. Ingen verdi fylles inn og argumentenes typer kontrolleres ikke av forslagslisten. Deklarasjonscachen må fortsatt være gyldig.


v0.137: Den separate språktjenesten eksporterer signaturmetadata for IEC-standardblokkene i de innlastede timer-, teller- og flankebibliotekene fra STruC++ 0.7.0. Dette gir parameterhjelp og navngitte argumentforslag for blant annet TON/TOF/TP, CTU/CTD/CTUD og R_TRIG/F_TRIG når bibliotekene inngår i analysen. Teller-varianter utløser også bibliotekinnlasting. Eksterne symboler merkes og kan ikke åpnes som prosjektkilde. Bare metadata overføres; bibliotekimplementasjonene kopieres ikke inn i Rust-GUI-et. Dette bekrefter ikke støtte på andre PLC-plattformer.


v0.138: Medlemsforslag etter punktum på direkte FB-instanser bruker nå analyserte porter med datatype og VAR_INPUT/VAR_OUTPUT/VAR_IN_OUT. Gjelder egne og innlastede IEC-standardblokker, både lokale og globale instanser. Tab/Enter erstatter bare medlemsnavnet. Intern VAR-tilstand tilbys ikke. Deklarasjonscachen må være gyldig; arrays, typealiaser, pekere og nestede medlemmer gjenstår. Retningen er informasjon, ikke en kontroll av skrive-/lesetilgang.


v0.139: Ctrl+I på et direkte FB-medlem viser datatype, retning og opprinnelig blokktype fra analysert metadata. Fungerer også for blokktyper i andre ST-objekter og innlastede standardbiblioteker. Krever fersk analyse. Visningen er ikke runtime-overvåking; medlemsreferanser og hopp til selve medlemsdeklarasjonen er markert som utilgjengelig. Private medlemmer, arrays, aliaser og nestede medlemmer omfattes ikke.


v0.140: F12 og Go to declaration i Ctrl+I-vinduet kan nå åpne deklarasjonen av et direkte, offentlig FB-medlem i et annet ST-objekt. Parameterposisjoner kommer fra compilerens navnespenn, også for flere navn i samme deklarasjon. Krever fersk, feilfri analyse og uendret kildelinje. Eksterne bibliotekporter har fortsatt ingen redigerbar prosjektkilde. Medlemsreferansesøk, aliaser, arrays og nestede medlemmer gjenstår.


v0.141: Shift+F12 og Ctrl+I på direkte, offentlige FB-medlemsuttrykk kan vise AST-baserte brukssteder i gjeldende analysekontekst. Identiteten følger portens deklarasjon, slik at samme navn på andre blokktyper ikke blandes inn. Listen omfatter direkte medlemsbruk på tvers av instanser av samme blokktype; interne, ukvalifiserte referanser er ikke med. Krever fersk, feilfri analyse. Eksterne biblioteker, arrays, aliaser og nestede medlemskjeder omfattes ikke av dette referansesøket.


v0.142: Shift+F12/Ctrl+I fra navnet i en offentlig FB-portdeklarasjon åpner portens semantiske informasjon og direkte medlemsreferanser. Symbols-panelets referansesøk normaliserer også offentlige porter til samme identitet. Flere portnavn i én deklarasjon skilles via egne kildeposisjoner. Krever fersk, feilfri analyse; interne ukvalifiserte portreferanser og eksterne bibliotekreferanser inngår fortsatt ikke i denne listen.


v0.143: Referanselisten for offentlige FB-porter inkluderer nå også interne, ukvalifiserte portuttrykk i blokkens egen implementasjon. Ctrl+I/Shift+F12 fra et slikt internt uttrykk bruker samme portidentitet som deklarasjonen og eksterne medlemsuttrykk. Lokale variabler med samme navn holdes adskilt. Flere porter på én deklarasjonslinje kartlegges hver for seg. Krever fersk, feilfri analyse og gjelder fortsatt analysekonteksten, ikke hele prosjektet.


v0.144: Referanser merkes som direkte tilordningsmål eller Other use fra compilerens AST. Et eget filter viser bare tilordningsmål; tekstfilter, kopiering og forrige/neste følger utvalget. Gjelder enkle variabler og støttede FB-porter. Dette er ikke full lese-/skriveanalyse: effekter via funksjonskall, VAR_IN_OUT, I/O og andre kontrollstrukturer kan ligge blant Other use. Krever fersk, feilfri analyse.


v0.145: Edit ST > Reindent ST (Ctrl+Shift+F) beregner ledende innrykk med fire mellomrom for støttede blokkstrukturer. Det er en avgrenset lokal innrykksfunksjon, ikke en full compilerformatterer. Token-tekstene kontrolleres uendret; linjeskift, strenger og innhold i flerlinjekommentarer bevares. Endringen kan angres samlet. Ubalanserte blokker/deklarasjoner og CASE avvises. Operatoravstand, oppdeling av linjer, full formattering og flere leverandørutvidelser gjenstår.


v0.146: Reindent ST støtter nå CASE med egne grennivåer for etiketter, lister, intervaller, enum-navn, ELSE og nestede IF/CASE-blokker. En første etikett på samme linje som CASE/OF støttes også. Kun ledende innrykk endres; eksisterende tokenkontroll og samlet angreoperasjon beholdes. Dette er fortsatt ikke full formattering eller syntaks-/typevalidering.


v0.147: Edit ST > Reindent selected lines (Ctrl+Alt+F på Windows) endrer bare ledende innrykk på linjene markeringen berører. Hele dokumentet brukes som strukturkontekst og må bestå den eksisterende konservative kontrollen. En markering som slutter ved neste linjestart tar ikke med neste linje. Umarkerte linjer bevares nøyaktig, kommentarer/strenger og token-tekst beskyttes, og endringen kan angres samlet. På macOS brukes Command+Option+F.


### v0.148.0 – automatisk innrykk ved Enter

ST-editoren beholder linjens innrykk ved Enter og legger til fire mellomrom etter blant annet THEN, DO, ELSE og VAR-blokkstarter. Kodeforslag har prioritet. Linjeskift og innrykk kan angres samlet. Eksisterende CRLF beholdes. Inne i kommentarer og strenger brukes vanlig Enter; blokkavslutninger genereres ikke. Dette er skrivehjelp, ikke full formattering eller syntakskontroll.


### v0.149.0 – innrykk ved blokkavslutninger

Enter retter innrykket på avslutningslinjer mot tilhørende blokkstarter, også ved nestede IF-blokker. Gjelder END_IF, END_FOR, END_WHILE, END_CASE, END_REPEAT, END_VAR samt ELSE, ELSIF og UNTIL. Bare innledende mellomrom/tabulatorer endres. Kodeforslag har fortsatt prioritet; ingen blokkavslutninger genereres. CASE-grenetiketter krever foreløpig manuelt innrykk eller Reindent ST.


### v0.150.0 – CASE-grener ved Enter

Enter etter en separat CASE-grenetikett justerer etiketten ett innrykksnivå fra CASE og neste linje ytterligere ett nivå. Støtter enkle verdier, lister, intervaller og enum-etiketter. CASE ELSE skilles fra ELSE i nestede IF-blokker. Deklarasjoner behandles ikke som grenetiketter. Dette er konservativ skrivehjelp; sammensatte grenlinjer og leverandørutvidelser kan fortsatt kreve manuelt innrykk.


### v0.151.0 – Backspace i innrykk

Backspace i innledende mellomrom og tabulatorer fjerner tilbake til forrige innrykksstopp (fire kolonner). Teksten etter markøren og linjeskift beholdes. Operasjonen kan angres samlet. Ved markert tekst, modifikatortaster eller inne i kommentarer/strenger brukes vanlig redigering.


### v0.152.0 – Tab og Shift+Tab

Tab uten markert tekst setter inn mellomrom til neste stopp på fire kolonner. Kodeforslag har prioritet. Shift+Tab uten markering beholder en enkelt markør etter justering av linjens innrykk. Innrykksendringer lagrer riktig markør/markering i angrehistorikken. Tab og Shift+Tab på markerte linjer beholder eksisterende blokkredigering.


### v0.153.0 – Home og Shift+Home

Home veksler mellom første tegn etter innrykket og fysisk linjestart. Shift+Home bruker samme mål og beholder markeringens anker. Markøren rulles inn i editorvisningen. Ctrl/Command+Home beholder standardoppførselen. Navigasjonen endrer ikke kildekoden.


### v0.154.0 – samme IEC-bibliotek i analyse og bygg

Språkanalyse og bygg bruker nå samme velger for standard-FB-er fra den eksterne compileren. Dette retter bygg av CTUD, typede CTU/CTD/CTUD-varianter og R_TRIG/F_TRIG uten at en timer også må finnes i kilden. Kommentarer, strenger og lengre identifikatorer utløser ikke bibliotekinnlasting. Reelle compilertester kontrollerer generert kode og debug-kart; ingen opplasting eller runtime-kjøring inngår i disse testene. Bibliotekimplementasjonen ligger fortsatt i den separat installerte compilerpakken.


### v0.155.0 – eksplisitt lab-task-intervall

Task configuration lar deg velge syklusintervall fra 1 til 60000 ms for OpenPLC. Standard er 100 ms. Innstillingen lagres i prosjektets `task` og hver enhets `task`, valideres ved gjenåpning og følger Windows-byggkjeden frem til generert scheduler. Eldre prosjektfiler uten task-felt bruker standardverdien. Endret intervall krever nytt bygg før opplasting. En eksplisitt CONFIGURATION i ST har forrang. Dette omfatter fortsatt ett inngangsprogram, MainTask/MainInstance og prioritet 0; flere tasks og faste programbindinger gjenstår. De nye feltene kan avvises av eldre GUI-versjoner. 25 og 250 ms er compilerverifisert; endret syklustid er ikke labverifisert i runtime. Ingen kjørende PLS endres av innstillingspanelet.


### v0.156.0 – strukturert task-visning

Task configuration følger en CODESYS-inspirert struktur med konfigurasjon, type/intervall, Watchdog og programkall. Intervall er redigerbart; prioritet 0, andre task-typer og Watchdog er synlige, men deaktivert med begrunnelse. Kalltabellen viser sist bygde inngangsprogram med lab-standardinstans, ikke en komplett tolking av eksplisitt CONFIGURATION. Open POU åpner en søkbar programoversikt (ST/FBD) for valgt enhet samt den foreløpig felles Main-bufferen. Åpning lager ingen task-binding og sender ingen PLS-kommando. Add/Remove/Change Call og rekkefølge er deaktivert inntil flere programkall er implementert. Nye tekster finnes på engelsk, norsk, tysk og fransk.


### v0.157.0 – lagret enkelt programkall

Add Call og Change Call velger ett ST-/FBD-program fra valgt enhet. Bindingen lagres som `task.program` med objektets navn, eller `@main` for felles Main-buffer. Build task og editorens bygg-/opplastingslinje bruker den bundne kilden med enhetens egne avhengigheter, uavhengig av aktiv programfane. Åpne POU går direkte til bindingen. Slettet, omdøpt eller flyttet program gir byggfeil uten fallback til annet program. Remove Call gjenoppretter tidligere arbeidsflyt med bygg av valgt program; det sletter ingen kilde og endrer ikke runtime. Endring av binding krever nytt bygg før opplasting. Reordering og flere kall gjenstår. Eksplisitt CONFIGURATION i ST har fortsatt forrang; dette er ikke en fler-task-modell.


### v0.158.0 – redigerbar programinstans

Instanskolonnen i task-kallet kan redigeres. `task.instance` lagres per enhet, valideres som en ASCII-identifikator på 1–64 tegn og sendes gjennom Windows-byggingen til generert CONFIGURATION. Standard for eldre prosjekter er MainInstance. Watch bruker debug-kartets faktiske instansprefiks. Endring av navn krever nytt bygg før opplasting. Eksplisitt CONFIGURATION i ST har fortsatt forrang. Compilertester bekrefter MOTORCYCLE.COUNT i debug-kartet og ny byggidentitet etter navneendring. Kildens PROGRAM-navn endres ikke. Ingen runtime-opplasting inngår i testen.


### v0.159.0 – robust gjenkjenning av program/task-oppsett

Byggingen bruker nå samme lette identifikatorskanner som bibliotekvelgeren. PROGRAM og CONFIGURATION inne i strenger eller nestede kommentarer behandles ikke som deklarasjoner. Kommentar mellom PROGRAM og programnavnet støttes også. Automatisk CONFIGURATION legges fortsatt bare til ved ett inngangsprogram uten eksplisitt konfigurasjon. Den opprinnelige kilden beholdes som et uendret prefiks, slik at eksisterende linjekart for diagnostikk bevares. Skanneren er ikke en parser eller typekontroll; compileren avgjør fortsatt gyldig ST. Testene omfatter reell kompilering med falske nøkkelord i strenger og kommentarer.


### v0.160.0 – navngitt lab-task

Task-navnet kan redigeres øverst i Task configuration og lagres som `task.name` per enhet. Eldre prosjekter får MainTask. Navnet valideres som en ASCII-identifikator på 1–64 tegn og følger Windows-byggkjeden til både TASK-deklarasjonen og programmets WITH-binding. Endring krever nytt bygg før opplasting. Compilertest bekrefter FASTTASK med 25 ms, MOTORCYCLE.COUNT og ny byggidentitet. Eksplisitt CONFIGURATION overstyrer fortsatt lab-innstillingene. Prioritet er fortsatt deaktivert: compilerens runtime-header har et prioritetsfelt, men faktisk prioritetshåndheving i OpenPLC er ikke verifisert. Flere tasks og programkall gjenstår.


### v0.161.0 – ordnede programkall i samme task

Tasken kan ha opptil 32 ST-/FBD-kall med separate, unike instansnavn. Add/Change/Remove Call og Move Up/Down bruker valgt rad. Samme program kan forekomme flere ganger med ulike instanser; deklarasjonen og enhetens ST-avhengigheter legges bare inn én gang. Bygg lager CONFIGURATION med kallene i listeorden, og Watch-kartet får hver instans. `task.calls` lagres i prosjektet. Eldre `task.program`/`task.instance` lastes som ett kall og konverteres ved redigering; begge formater samtidig avvises. Ved fjerning av siste kall brukes tidligere arbeidsflyt med aktivt program. Eksplisitt CONFIGURATION i ST overstyrer automatisk oppsett. En isolert test gjennom installert compiler og Windows-pakking bekrefter to instanser av samme ST-program samt ett FBD-program, scheduler-rekkefølge og separate Watch-stier. Dette er ikke verifisert ved faktisk runtime-kjøring. `--show-task-calls` åpner en lokal demonstrasjon uten PLS-kommandoer. Flere tasks, prioritet og Watchdog gjenstår.


### v0.162.0 – task-diagnostikk med radnavigasjon

Task configuration viser en samlet oversikt over ugyldige navn/intervall, dupliserte instanser og manglende eller feilplasserte programreferanser. Flere feil vises samtidig med kallnummer og instansnavn. Klikk markerer og ruller frem riktig kallrad; listen kan kopieres. Byggfeil for manglende program har også kallnummer og instansnavn. Dette kontrollerer task-konfigurasjon og referanser, ikke syntaks/typefeil i programkildene. Navigasjon og kopiering endrer ikke prosjektet eller PLS-en.


### v0.163.0 – offline kjøretest av generert task-kode

Eksemplet `examples/st/task-order.st` og `scripts/task-native.test.mjs` gir en repeterbar kjøretest med separat installert ST-compiler og g++. Generert C++ kjøres i seks manuelle scans med både opprinnelig og omvendt kallrekkefølge. Testen bekrefter observasjoner 1/12/121 og uavhengige tellere i to instanser av samme program. Den bruker ingen PLS-API-er eller fysisk I/O og endrer ikke en kjørende runtime. Tid, prioritet, Watchdog og den faktiske OpenPLC-scheduleren er ikke verifisert av denne testen. Testen er valgfri og markeres skipped uten verktøystiene.


### v0.164.0 – eksterne BOOL-bindinger og ST/FBD-samspill

FBD-deklarasjoner støtter nå VAR og VAR_EXTERNAL sammen. Deklarerte eksterne BOOL-signaler kan velges for BOOL IN/OUT og kobles til GVL på samme enhet. Duplikater på tvers av seksjoner og initialverdier i VAR_EXTERNAL avvises. Compileren validerer den globale koblingen og typen. En isolert native kjøretest bruker IDE-ens faktiske FBD-generator og tester ST-skriver, FBD NOT og ST-leser i samme task. Begge kallrekkefølger er kjørt lokalt med seks scans; ingen runtime-opplasting, fysisk I/O eller sanntidsplanlegging inngår. `--show-shared-signals` åpner samme modell som lokal demonstrasjon.
