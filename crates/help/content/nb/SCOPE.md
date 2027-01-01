---
title: Skop, traces og svart boks
category: studio
keys:
---
Skopet tar opp variabler i hver syklus på PLS-en, på runtimens egen klokke, og viser dem som kurver med markører, zoom og analyse. Det krever Procerion Runtime (v0.25.0 eller nyere).

## Ta opp

- Åpne skopet med Feilsøking → Skop, eller med Skop i Watch.
- Legg til kanaler: søk i feltet over kanalene, som finner alle variablene i programmet, dra en variabel hit fra Watch, eller høyreklikk den i Watch eller et program og velg Legg til i scope. Opptil 16 kanaler: BOOL, tall og TIME.
- Velg task, hver n-te kjøring og antall samplinger, og trykk Ta opp. Stopp avslutter.
- Analoge kanaler deler akse, eller får hver sin med Egne skalaer. BOOL-kanaler står som digitale baner under.
- Hjulet zoomer, dra flytter, dobbeltklikk viser alt. Følg holder de nyeste sekundene i bildet. Tidslinjen under plottet viser hele opptaket.
- Markørene A og B gir tid, Δt og verdiene, og Mellom A og B gir snitt, RMS, min, maks og frekvens.
- Løsne legger skopet i eget vindu, for eksempel på en annen skjerm.

## Trigger

- Normal gir et utsnitt ved hver trigger, Enkel ett utsnitt og så stopp.
- Velg kanal, flanke (stigende, fallende eller begge) og nivå; en BOOL trigger på endringen. Før er hvor stor del av utsnittet som kommer før triggeren.
- Overskridelse i stedet for Kanal trigger når den opptatte tasken overskrider syklusen sin, så utsnittet viser hva som førte fram til den (Procerion-runtime v0.61.0).
- Automatisk utsnitt gir et utsnitt også når ingenting har trigget på like lang tid som ett utsnitt, så bildet aldri står stille; statuslinjen sier fra når et utsnitt kom automatisk.
- Før opptaket er nivået en stiplet T-linje i plottet: dra den opp eller ned.

## Analyse

- Visninger: over tid, XY, FFT og spektrogram.
- Regnekanal lager en kanal av andre, med et uttrykk (for eksempel a - b, rms(x, 1) eller power(u, i)).
- Innstillingsknappen på kanalkortet (glidebryterne ved ×), eller høyreklikk på kanalnavnet: frekvens og RMS over tid, effekt med en strømkanal, THD over tid, flimmer og Grenser (øvre og nedre).
- I FFT: effekt per overharmonisk, søyler og grenser fra EN 50160 og IEC 61000.

## Egne visninger

- Velg + Visning over verktøylinjen for en visning til fagområdet ditt, en av dine egne maler eller en tom visning. Kurver er det vanlige skopet.
- Denne visningen → Lagre som mal … tar vare på en visning til andre prosjekter, med fagområde og ikon. Filene ligger under Mine visningsmaler og kan gis til andre; Importer visningsmal … åpner en.
- + Panel legger til et panel. Dra det etter navnet for å dele, stable eller flytte; × tar det bort. Denne visningen gir nytt navn, dupliserer og sletter.
- Pakken Kraftanalyse gir fasorer, sekvenskomponenter, usymmetri, effekt og overharmoniske for tre spenninger og strømmer. Velg kanalene under Kanaler og innstillinger; Studio foreslår dem ut fra navn som UL1 og IL1.
- Effekt og energi viser P, Q og S over tid, effekttrekanten og energi inn og ut. Energien telles under opptaket og slutter med det; et register som skal vare, legges i PLS-programmet.
- I et nett uten nøytral (IT eller TT, 230 V mellom fasene) setter du Nett til Uten nøytral og velger spenningene mellom fasene. To spenninger og to strømmer er nok; totaleffekten er riktig, mens verdien per fase bare er en andel av den.
- Impedans viser Z = U/I i R/X-planet med banen og valgfrie referansesoner. Sonene er til sammenligning, ikke innstillingene i et vern.
- PID-analyse (pakken Reguleringsanalyse) leser dødtid, stigetid, oversving og innsvingning av et sprang i settpunktet. Trykk Behold som før, endre innstillingen og gjør et nytt sprang for å se de to ved siden av hverandre. Sløyfekvalitet viser hvor godt sløyfen holder settpunktet i vanlig drift. Analysen skriver ingenting til PLS-en.
- Pakken Ventilasjonsanalyse har Fuktig luft (punktene i aggregatet i et Mollier- eller vanninnholdsdiagram, med duggpunkt og entalpi) og Ventilasjonsaggregat (varmegjenvinning, SFP, luftmengde og filtre). ≈ merker en fuktighet som ikke er målt, men følger av punktet før.
- Sett bare markør A for å se ett øyeblikk, eller A og B for samplingene mellom dem.
- Kurver krever en rask task og en rask inngang: 1 ms gir 20 samplinger per periode ved 50 Hz. Med en målemodul lar du kanalene holde RMS-verdier i stedet.
- + Visning → Hendelser og sammenligning legger opptak fra vern (COMTRADE), lagrede opptak og dette på én tidsakse, justert etter klokker, triggere, kurveform eller for hånd, med én liste over alle hendelser. Åpne i skopet lar markører, FFT og Kraftanalyse virke på et vernopptak.

## Måleinstrumenter

- Knappen **+ Instrument** ved siden av kurvene kobler til et måleinstrument, og målingene blir kanaler ved siden av PLS-ens. Instrumentene kommer med utvidelsen Måleinstrumenter; den har et simulert instrument å prøve med.
- **SCPI-instrument** er multimetre, strømforsyninger, effektanalysatorer og loggere på nettverk eller serieport, og på USB og GPIB når VISA er installert. Uten annet valg leses det instrumentet er stilt til å måle; med egne spørsmål blir hver rad i tabellen en kanal.
- **Modbus-måler** leser energimålere og andre målere over TCP eller RTU, med en tabell over registrene eller en kjent modell.
- En CSV-fil fra en logger åpnes med Fil, Åpne opptak.
- Uten kanaler fra PLS-en kan skopet ta opp instrumentet alene, uten tilkobling og uten bygg.
- Den raskeste av PLS-en og instrumentene bestemmer samplingene. De andre holder siste verdi til neste kommer.
- Under Om opptaket står det hvor langt fra hverandre tidene til PLS-en og instrumentet kan være.
- Mister instrumentet kontakten, får kurven et hull, og Studio kobler til igjen av seg selv.
- Studio leser bare fra instrumentet, det stiller ingenting på det.

## Innregulering og kontroll

- **+ Visning → Føler mot referanse** holder en føler i anlegget opp mot et referanseinstrument. Referansen er en kanal, eller du leser den av instrumentet og skriver den inn.
- Ta et punkt ved lave, midlere og høye verdier. Studio viser avviket mot toleransen din og regner ut korreksjonen: nullpunkt, eller nullpunkt og forsterkning når punktene ligger langt nok fra hverandre. Kopier linjen med ST, eller bruk den nye skaleringen, ikke begge.
- **+ Visning → Luftmengde per ventil** har ventilene i et anlegg med prosjektert luftmengde. Legg dem til én etter én, eller lim dem inn fra et regneark. Mål luftmengden, eller trykket og ventilens k-faktor.
- Etter hver måling går visningen videre til neste ventil. Neste steg sier hvilken ventil som skal stenges og hvor mye, og hvilken hastighet viften bør ha når ventilene deler luften som prosjektert. ▼ markerer ventilen som skal stå helt åpen.
- En måling er snittet av de nyeste sekundene under opptak. Vent til det står Stabil. I et opptak som er stoppet eller åpnet fra fil, setter du markørene A og B rundt den delen som skal brukes.
- **Innreguleringsrapport** lager en PDF- eller HTML-side til kunden med instrumentene, resultatene før og etter og plass til signatur, og en CSV-fil med alle målingene. Målingene lagres i prosjektet.

## Skala og glatting

- Innstillingsknappen på kanalkortet → Skaler til en enhet: to punkter (rå → vist) og en enhet, for eksempel 0 → 0 ppm og 32760 → 2000 ppm. Verdier, markører, statistikk, regnekanaler og triggernivået vises da i enheten.
- Samme meny → Glatt ut: Median (fjerner korte topper og dykk, trinn holdes skarpe og på riktig tid), Glidende snitt eller Lavpass (henger etter som et filter i PLS-en). Vinduet eller tidskonstanten er i sekunder. Råkurven vises svakt bak.
- Dette gjelder bare visningen: opptaket, triggeren og svart boks bruker råverdiene, og lagrede opptak og traces beholder råverdiene sammen med skala og glatting.
- I uttrykk gir median(x, s) midtverdien de siste s sekundene.

## Hendelser og notater

- Merkene i plottet viser skriving (W), force (F), frigivelse (R), overskridelser (!), nytt program (U), alarmer (A) og egne notater (N). Hendelser ({}) i panelet til høyre lister dem, med søk, filter på type og hopp. En variabel som skrives igjen og igjen, får bare korte streker øverst og står ikke i listen; Gjentatte viser den.
- Alarmer kommer fra alarmkonfigurasjonen (Procerion Runtime v0.45.0 eller nyere merker dem selv), fra HMI-gatewayen og fra Visu-forhåndsvisningen.
- Høyreklikk i plottet → Legg til et notat her… Med en runtime fra v0.31.0 lagres notatet også i opptaket på PLS-en.
- Fil lagrer og åpner opptak (.pscope), eksporterer CSV og holder en referanse å sammenligne med.

## Traces

Et skopoppsett kan lagres med PLS-en i prosjektet som en trace: kanaler, task, trigger og visning, men ikke samplingene.

- Legg til objekt → Ny trace …, eller Fil → lagre oppsettet som trace i skopet. Tracene står under PLS-en i treet, under Traces.
- Klikk på en trace for å sette opp skopet slik. Når oppsettet er endret, gir linjen øverst Lagre i trace og Tilbakestill.

## Svart boks

Den svarte boksen er et opptak som alltid går på PLS-en. Utsnittet rundt et øyeblikk lagres som fil der og kan hentes etterpå, også når Studio ikke var tilkoblet. Det krever Procerion Runtime v0.27.0 eller nyere.

- Åpne den med Svart boks under PLS-en i prosjekttreet, med Åpne svart boks … i alarmkonfigurasjonen, eller med knappen Svart boks i skopets verktøylinje (gruppen Opptak). Panelet står til høyre, under kanalene.
- Kryss av for Ta opp svart boks på PLS-en. Den tar skopets kanaler, task og trigger; Ta skopets kanaler og trigger henter dem på nytt.
- Vindu og Før gir utsnittets lengde i samplinger og hvor mye som kommer før øyeblikket. Behold er hvor mange opptak PLS-en tar vare på. Høyst hvert sparer flashminnet ved triggede lagringer og alarmer.
- Den lagrer når kanalen trigger, ved Lagre når vakthunden stopper programmet, ved Lagre når en alarm kommer (alarmkonfigurasjonen med runtime v0.45.0, HMI-gatewayen på PLS-en fra v0.30.0), og når du trykker Lagre nå.
- Oppsettet hører til PLS-en i prosjektet og sendes med neste opplasting.
- Lista viser opptakene på PLS-en med tid og årsak. Åpne viser et opptak i skopet med øyeblikket ved t = 0, og × sletter det.

## Profilering

Debug → Profilering viser hva hver POU koster på PLS-en (Procerion-runtime v0.90.0 eller nyere).

- Slå på Mål tiden til hver POU i programmet, og bygg og last opp. Hver PROGRAM, FUNCTION_BLOCK, FUNCTION og METHOD måles; hvert kall koster to avlesninger av klokka, så slå det av når du er ferdig.
- Tabellen viser per POU egen tid i siste kjøring av en task (uten kallene den gjør), tiden med kallene, kall i den kjøringen, snitt, lengste kall og alle kall. Andel er POU-ens del av alle egne tider sammen.
- Nullstill tellingene setter kall, snitt og lengste kall tilbake til 0. Kopier tabellen gir den som tekst til et regneark.
- Skop tar opp tiden for hver kjøring av en POU i skopet, ved siden av programmets egne signaler. Watch kan også lese tallene: de er variablene PROCERION_PROFILE.<POU>.<FELT>.

## Feilsøker

Debug → Feilsøker stopper programmet på en linje og lar deg gå gjennom det linje for linje (Procerion-runtime v0.91.0 eller nyere).

- Kryss av for Bygg med feilsøking, og bygg og last opp. Hver linje får en kontroll, så programmet blir litt tregere; slå det av før anlegget settes i drift.
- Klikk i margen til venstre i ST-editoren, eller trykk F9, for å sette eller fjerne et stoppunkt. Et stoppunkt på en linje uten setning (en deklarasjon, END_IF) tar neste linje med en setning i samme POU.
- Når en task kommer til et stoppunkt, åpner Studio linja og merker den. Bare den tasken venter; med én tråd per task går de andre videre.
- Fortsett (F5) går til neste stoppunkt. Steg over (F10) går til neste linje, Steg inn (F11) også inn i en blokk, funksjon eller metode den kaller, Steg ut (Shift+F11) til linja etter kallet.
- Kallstakken viser POU-ene fra tasken ned til linja; klikk åpner en av dem.
- Mens programmet står, viser Watch og editoren verdiene der, og en verdi kan skrives (ikke forces). Utgangene beholder verdiene, og I/O utveksles ikke; en feltbusskobler kan slå av utgangene med sin egen vakthund. Runtimens vakthund lar en task som venter, være.
- Stopp, opplasting eller Fjern alle stoppunkter lar programmet gå videre.
- I et FBD-, LD- eller SFC-objekt krysser du av for nettverk eller trinn i Feilsøker-vinduet for å stoppe der: et FBD- eller LD-nettverk stopper ved første setning, et SFC-trinn hver syklus det er aktivt. Studio åpner nettverket når programmet stopper der.
- Et stoppunkt kan ha en betingelse, som Teller > 10 AND NOT Ferdig, og en treffteller: det stopper bare når betingelsen holder, og bare hver n-te gang (runtime v0.92.0 eller nyere). Et navn uten sti er en variabel i objektets instans når objektet har én instans; skriv ellers hele stien. Et stoppunkt med betingelse har en hul prikk i margen.

Se også [[WATCH]] og [[HMI]].
