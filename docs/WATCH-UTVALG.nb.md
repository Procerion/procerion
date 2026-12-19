# Watch-utvalg · GUI v0.16.0

English: [WATCH-UTVALG.md](WATCH-UTVALG.md).

Watch viser nå identiteten til bygget som avlesningene gjelder. Under Select Watch variables kan man søke på navn eller datatype og velge inntil 64 variabler. Alle støttede variabler fra debug-kartet er tilgjengelige; tidligere ble kartet kuttet til de første 64 allerede ved bygging.

De første 64 velges etter et vellykket nytt bygg. Clear selection og Select first 64 gjør det enkelt å lage et mindre utvalg. Endret utvalg sender ikke PLC-kommandoer i seg selv. Listen beholdes i økten; den lagres foreløpig ikke i prosjektfilen.

Read once utfører én avlesning og pauser løpende lesing. Read live values aktiverer periodiske avlesninger som før. Valglisten låses mens en adapteroperasjon pågår. Ved tomt utvalg stoppes polling. Tidsangivelsen viser alder på siste mottatte avlesning; pausede verdier er historiske.

Verdiene kobles til variabelens fulle sti, ikke radnummeret. Nye variabler uten mottatt verdi viser en strek. Hver avlesning kontrollerer runtime-programmets MD5 mot debug-kartet. Oppføringene gjelder det ferdige bygget, ikke ulagrede endringer i editoren.

Dette er kun lesing. Det legges ikke til forcing, variabelskriving eller automatisk programbytte. Lesefeil stopper den eksisterende tilkoblingsflyten som tidligere. Watch er ikke en skannlogg og kan overse korte pulser.

Tester verifiserer at variabler utenfor første 64 kan velges med korrekt adresse, at kildebygget ikke endres, og at tomme eller for store forespørsler avvises før adapterkall.

## CSV-eksport · GUI v0.17.0

Export Watch CSV lagrer de valgte variablene med program-ID, avlesningens alder i sekunder, navn, type, verdi og read-flagg. Manglende verdier er tomme med read=false. Eksporten er et øyeblikksbilde av sist mottatte avlesning og utfører ingen ny lesing. Verdier fra en pauset tilkobling kan eksporteres. Dette er ikke en historikk eller en atomisk skannlogg. Eksisterende fil bevares som .bak ved overskriving. CSV bruker komma, siterte felt og CRLF. Formel-prefikser beskyttes for åpning i regneark; negative tall får derfor et innledende apostrof i CSV-feltet.

## Gjenbrukbare Watch-lister · GUI v0.18.0

Utvalget beholdes nå mellom bygg i samme økt, også når listen er tom. Første bygg velger fremdeles de første 64. Variabelnavn som mangler i et nytt bygg vises med advarsel og kan fjernes. De leses aldri med gamle adresser: hver forespørsel slår opp navnene i det gjeldende debug-kartet og bruker det gjeldende byggets program-ID.

Save Watch list og Open Watch list bruker lesbar TOML med version=1 og variables-listen. Filen inneholder kun navn, ikke verdier, adresser, passord eller tilkobling. Listen kan versjoneres i Git. Import støtter inntil 64 navn og 64 KiB; ugyldige filer endrer ikke det eksisterende utvalget. Manglende variabler teller mot grensen inntil de fjernes. En liste kan inneholde navn fra andre programmer; disse markeres som manglende. Listen lastes manuelt, ikke automatisk per prosjekt. Eksisterende listefil bevares som .bak ved overskriving.

Dette erstatter v0.16-beskrivelsen av at første 64 velges etter hvert bygg. Løpende avlesning beholder sin eksisterende oppførsel ved endring av utvalg.

## Oppdateringsintervall og verdiendringer · GUI v0.19.0

Watch har valg mellom 250, 500, 1000, 2000 og 5000 ms, med 1000 ms som standard. Intervallet telles etter mottatt svar; én forespørsel om gangen, uten overlapp. Dette er visningspolling, ikke PLS-taskens syklustid. Innstillingen beholdes i økten.

Verdier som er forskjellige fra foregående vellykkede Watch-avlesning markeres med oransje punkt og tekst. Hold musen over for forrige verdi. Første verdi og variabler som ikke var med i forrige svar markeres ikke som endret. Markeringen gjelder siste sammenligning og blir stående ved pause; den er ikke en hendelseslogg. Nytt bygg og tømming av måledata nullstiller sammenligningsgrunnlaget. CSV-formatet er uendret.

## Vedvarende WebSocket · GUI v0.20.0

Standardintervallet er nå 100 ms. OpenPLC-adapter v0.4 gjenbruker en WebSocket-forbindelse. Se OPENPLC-WEBSOCKET.md for protokoll, avgrensninger, TLS, heartbeat og gjenoppkobling. Tidligere beskrivelser av 1000 ms som standard gjelder eldre GUI-versjoner.

## Tallformat · GUI v0.21.0

Watch har et felles valg for desimal, heksadesimal og binær heltallsvisning. Standard er desimal. BYTE/WORD/DWORD/LWORD og de signerte/usignerte heltallstypene vises med sin deklarerte bredde på 8, 16, 32 eller 64 bit. Negative tall bruker tokomplement. Heksadesimal har IEC-prefiks 16# og binær har 2#. BOOL, REAL/LREAL og TIME er uendret. Valget gjelder også forrige verdi i hover-teksten og beholdes i økten. CSV lagrer fortsatt de opprinnelige dekodede verdiene, uavhengig av visningsformat. Ingen verdier skrives til runtime ved formatbytte. Tester dekker negative grenser, ULINT maksimum, bitbredde og uendrede ikke-heltall.

## Tabellfilter og utklippstavle · GUI v0.22.0

Filter Watch table søker på navn og datatype blant valgte variabler. Dette endrer bare synlige rader, ikke utvalg, avlesninger eller den eksisterende CSV-fileksporten. Filtrering på verdi er utelatt for å unngå rader som forsvinner når levende verdier endrer seg. Høyreklikk på variabelnavnet for Copy variable name eller Copy displayed value. Verdikopiering er deaktivert når verdien ikke er lest.

Copy visible rows (CSV) kopierer bare de synlige radene til utklippstavlen med valgt tallformat, program-ID, alder og read-flagg. Dette skiller seg fra CSV-fileksporten, som beholder det opprinnelige tallformatet og hele utvalget. Før første avlesning er read=false, verdi tom og alder 0; alder er da ikke en måletid. CSV-feltene beskyttes mot formeltolkning i regneark som ved fileksport. Filteret beholdes i økten.

## Enkel trend · GUI v0.23.0

Høyreklikk på et variabelnavn i Watch og velg Show trend. Valget begynner ny historikk fra neste vellykkede avlesning. Kun én variabel lagres, med maksimalt 300 punkter i minnet. BOOL vises som trinn (0/1), heltall og flyttall som linjer, og TIME i millisekunder. Tallformatvelgeren endrer ikke trendens numeriske grunnlag. Minimum, maksimum og faktisk tidsrom mellom første og siste mottatte punkt vises. X-aksen bruker tidspunkt for mottak i IDE, ikke PLS-tid eller skannnummer. NaN, uendelige og manglende verdier tegnes som brudd, uten linje over bruddet.

Clear trend tømmer målingene. Close trend avslutter innsamlingen. Pause i Watch stopper nye punkter, og nytt bygg eller tømming av måledata tømmer historikken. Trendvalget beholdes i økten; det lagres ikke i prosjekt eller Watch-liste. Verdien må inngå i Watch-utvalget for å gi nye punkter. Historikken eksporteres foreløpig ikke.

Linjer mellom numeriske observasjoner er en visuell interpolasjon, ikke målt mellomliggende oppførsel. Store 64-bits heltall omregnes til f64 for tegning og kan miste presisjon; bruk tabellens tekst for eksakt verdi. Dette er en enkel feilsøkingsvisning, ikke en deterministisk trace eller trendlogger. Korte pulser kan bli oversett. Regresjonstesten dekker minnegrense, manglende verdier, bytte av variabel og BOOL/TIME/ikke-endelige tall.

## Trendeksport og punktavlesning · GUI v0.24.0

Hold musepekeren over grafen for å se nærmeste mottatte punkt med relativ tid og den opprinnelige verditeksten. En vertikal markør viser hvilket punkt som avleses. Verdien interpoleres ikke i verktøytipset.

Export trend CSV lagrer hele den tilgjengelige trendhistorikken (opptil 300 punkter) med program-ID, variabel, type, tid i sekunder relativt til første beholdte punkt, opprinnelig verdi, read-flagg og plottable-flagg. Heltall beholdes som opprinnelig tekst uten grafens f64-avrunding. Manglende avlesningsverdier beholdes med tomt felt og read=false. Ikke-endelige verdier har read=true men plottable=false. CSV bruker samme sitering og formelbeskyttelse som Watch-eksporten. Overskrevet fil bevares som .bak.

Trenden tømmes også dersom innkommende program-ID endres, slik at én eksport ikke blander forskjellige bygg. Tidsaksen er fortsatt IDE-ens mottakstid. Eksport oppretter ikke en ny avlesning og inneholder ingen absolutt klokketid. Test dekker eksakt ULINT-maksimum, hull i måleserien, tidsavstand og bytte av program-ID. Dette erstatter v0.23-begrensningen om at trendhistorikk ikke kan eksporteres.
