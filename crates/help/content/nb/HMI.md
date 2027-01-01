---
title: Visualiseringer og HMI
category: studio
keys:
---
En visualisering er et operatørpanel med eget design. Et prosjekt kan ha flere, for eksempel ett i teknisk rom, ett i resepsjonen og ett per sone. Samme design kjører som native panel, i nettleseren og på Android.

## Lage og tegne

- Sett inn → Ny visualisering … lager en ny. Den vises under Visualiseringer i prosjekttreet med en HMI-id som ikke endres når du gir den nytt navn.
- Klikk visualiseringen for å åpne Visu Designer. Velg komponenter fra paletten, plasser dem på lerretet og sett egenskapene for valgt komponent.
- Bind komponenter til variabler med Bla i PLS-variabler. Listen kommer fra siste bygg; før bygging viser Studio stiene fra deklarasjonene.
- Legg til alarm binder en alarm til et BOOL-signal. Den står i alarmlisten mens signalet er på.
- Forhåndsvis kjører panelene: med ekte data når Studio er tilkoblet og noe er bundet til en variabel, ellers med eksempeldata. Kryss av for Ekte data for å vise verdiene fra den tilkoblede runtimen i stedet: bygg, last opp og koble til (Online → Runtime-tilkobling …), så leser forhåndsvisningen de bundne signalene ved siden av Watch-listen, uten å endre den, og først hvis runtimen ikke kan lese alt samtidig. Kommandoer skriver fra forhåndsvisningen bare når Kommandoer skriver til PLS-en er slått på (se under). En mal viser sin første instans. En Trend bundet til én variabel tegner verdiene som er tatt opp siden forhåndsvisningen eller HMI-et koblet til (siste minutt). Er ikke Studio tilkoblet når du krysser av for Ekte data, spør den om den skal koble til nå, åpne tilkoblingsinnstillingene eller vente.
- En knapp kan skrive til PLS-en under Actions → Skriv til PLS: Sett (TRUE), Tilbakestill (FALSE), Veksle, Momentan (TRUE mens den holdes) eller Skriv verdi, eventuelt med bekreftelse. HMI-gatewayen skriver bare når den kjører med --allow-writes (som krever tilgangsnøkkel), bare det designet erklærer, og logger hver kommando. I forhåndsvisningen skriver kommandoer bare med Ekte data og Kommandoer skriver til PLS-en slått på, én gang gjennom Studios runtime-tilkobling, og hver skriving logges i prosjektets revisjonslogg (.studio/audit/writes.jsonl).
- En Numeric-komponent kan la operatøren sette variabelen sin (Bindings → Operatørinndata), eventuelt innenfor en minimums- og maksimumsverdi. I HMI-et markerer en blyant det; et klikk på verdien ber om en ny, og gatewayen skriver den bare som et tall innenfor grensene.
- En Numeric-komponent kan vise en enhet etter verdien (Bindings → Enhet) og farge den etter grenser (Bindings → Grenser): over en varselgrense gul, over en alarmgrense rød.
- Operatørinndata kan vise et numerisk tastatur for berøringspaneler, være passord eller PIN (tastes som ●●●●, vises, publiseres og logges aldri) og bare tillate visse tegn, for eksempel 0123456789. En PIN skrives til en heltallsvariabel som programmet sjekker; ledende nuller forsvinner. Enhet-feltet har en liste med vanlige enheter som °C.
- Hvert design velger hvordan tall vises, 17.9 eller 17,9 (Desimaltegn i fanen Visu); operatører kan taste både punktum og komma, og tastaturet viser designets desimaltegn.
- Operatørinndata kan ha navngitte valg (Bindings → Operatørinndata → Valgmuligheter), for eksempel Auto = 0, Manuell = 1, Av = 2: komponenten viser navnet på nåverdien, et klikk viser én knapp per valg, og bare valgenes verdier skrives.
- Enhver komponent kan vises bare mens et signal er på (Bindings → Synlighet → Synlig når, en BOOL), for eksempel et alarmsymbol; i redigering og med eksempeldata vises den alltid. Gauge, Bar, Progress og Tank tar grenser som Numeric: fyllingen blir gul ved varsel og rød ved alarm.
- En ventil bundet til et tall 0–100 viser stillingen som stolpe og prosent. Et rør med Full fart ved (Bindings) går raskere eller saktere etter verdien, med full fart ved den verdien.
- Et rør kan svinge (Bindings → Rørløp → Lag en sving): dra punktene på lerretet eller sett dem i listen; flyten går langs hele løpet, fra første til siste punkt når verdien er positiv.
- Dra en ende av røret inntil en pumpe, ventil, tank, vifte, spjeld, motor eller et annet rør, så fester den seg på midten av siden eller i rørets punkt (T-stykke). Røret vokser eller flytter seg slik at hele løpet får plass, også når et punkt dras utenfor den gamle rammen.
- «Ventilasjonskanal» tegner røret som en bredere kanal med rette ender og hjørner.
- Et festet rør følger med: flytt eller endre størrelsen på pumpen, ventilen, tanken, viften, spjeldet eller motoren, så flytter rørendene på den seg med (ett angresteg); flytt et helt rør, så følger rør som er T-koblet til punktene. Dra en ende vekk for å løsne den.
- Et rør uten binding får flyten fra pumpen eller viften det er festet til: går den, flyter det bort fra den, også inn i rør som er T-koblet videre. «Snu flytretningen» snur retningen på et rør.
- Rør som krysser uten å være koblet, tegnes med bro: røret høyest i Lag gir en luke i røret under. Ender som møtes, er en kobling, ikke et kryss.
- Operatørinndata med Min og Max kan vise en glidebryter (Bindings → Operatørinndata → Glidebryter, med valgfritt steg) ved siden av tekstfeltet.
- Hver komponent kan få sitt eget utseende under Properties → Stil: bakgrunn, rammefarge og -bredde, hjørneradius og tekstfarge, og for knapper knappebakgrunn og knappetekst. En farge uten hake bruker temaet.
- Rør og Energy flow viser flytretningen etter fortegnet på bundet verdi (et tall med eller uten enhet, eller av/på). I redigering markerer en pil retningen; i forhåndsvisningen, med ekte data og i HMI-et beveger flyten seg. I Energy flow leverer PV, batteri og nett til navet ved positiv verdi, og lasten trekker fra det.
- En vifte som går, roterer bladene, en pumpe eller motor som går, viser en roterende prikkring, og alarmlamper i en statusliste blinker, i forhåndsvisningen, med ekte data og i HMI-et.
- Energy flow kan binde hver gren for seg (Bindings → Bind hver gren for seg): én variabel og enhet hver for PV, batteri, nett og last.
- En statusliste kan binde ett signal per lampe (Bindings → Lamper), typisk en BOOL, med fargen den viser når den er på: grønn, gul eller rød. Et statusord som Fault eller Trip setter fargen selv.

## Maler for flere soner

- Skriv `{parameter}` i signalstier, titler eller radtekster, for eksempel `MAININSTANCE.{zone}.TEMP`. Da blir visualiseringen en mal.
- Instanser … legger til én instans per sone. Hver instans blir et eget HMI med egne verdier og egen HMI-id.

## Kjøre mot PLS-en

- Bygg programmet og velg Eksporter symboltabell … i Watch. Eksporter på nytt etter hver endring i programmet.
- Start procerion-hmi-gateway med --project (prosjektfilen), --symbols (symboltabellen) og --endpoint (runtimens adresse). Gatewayen leser runtimen og eier alarmtilstanden for alle panelene.
- Koble panelet til gatewayen med adressen og HMI-id-en, for eksempel `procerion-visu ws://plc:8790/sone-2`.
- HMI-gatewayen på en Procerion-PLS (runtime v0.72.0 eller nyere, TLS på kontrollporten) er kryptert med runtimens sertifikat: nettlesere åpner `https://plc:8790/sone-2`, og et native panel bruker `procerion-visu wss://plc:8790/sone-2 --ca ca.pem` med runtimens CA-sertifikat. En fornyelse i kortet Sertifikater når neste tilkobling.

## Alarmkonfigurasjon

Legg til objekt → Alarmkonfigurasjon … under en PLS gir PLS-ens alarmer. De vurderes i PLS-programmet, ikke i HMI-et: Studio skriver dem inn i programmet ved bygg, etter deklarasjonene og på samme linje (programmets linjenumre står), og de kjøres i starten av hvert scan. De kjøres i det første programmet en task kaller, eller det som er valgt under Program.

- Hver alarm har navn, melding, alvorlighet (High, Medium, Low, Info), betingelse og påslagsforsinkelse. Betingelsen er en BOOL som er TRUE eller FALSE, en verdi over eller under en grense (et tall eller en variabel) med hysterese, eller et ST-uttrykk i programmets navnerom, for eksempel Level > 80 AND Pump.Run.
- Programmet får Alarm_<Navn>_Active, Alarm_<Navn>_Unacked, Alarm_<Navn>_Ack og Alarm_<Navn>_Count. Skriv TRUE til _Ack for å kvittere; programmet setter den tilbake. En alarm uten avkrysning for Kvittering blir aldri ukvittert.
- Alarms_Active og Alarms_Unacked teller dem, Alarms_Highest gir høyeste alvorlighet blant de aktive (4 høy … 1 info, 0 ingen), og Alarms_AckAll kvitterer alle.
- Online leser tilstanden fra PLS-en; Kvittering og Kvitter alle skriver fra Studio, i revisjonsloggen.
- I et HMI: velg en alarmliste og kryss av for Alarmer fra PLS-ens alarmkonfigurasjon under Alarmer. Listen viser da alle alarmene i konfigurasjonen, holdt i takt med den, ved siden av sine egne rader. PLS-en eier tilstanden: listen viser det programmet sier (aktiv, kvittert, borte men ikke kvittert), og Kvitter skriver TRUE til hver alarms _Ack. Det krever skriving på HMI-gatewayen (HMI på PLS-en: Skriving; på en PC: --allow-writes); en gateway som bare leser, lar dem stå ukvittert, og panelet får en melding om hvorfor (også når PLS-en ikke er nådd eller avviser skrivingen). I Visu-forhåndsvisningen slår du på Kommandoer skriver til PLS-en med ekte data.
- Meldinger per språk: legg til språk med + Språk i alarmkonfigurasjonen og skriv meldingen i hver kolonne. Et HMI viser meldingen på sitt eget språk, ellers selve meldingen: nettsiden nettleserens språk (eller ?lang=de i adressen), procerion-visu --language de (eller PROCERION_LANGUAGE), Visu-forhåndsvisningen Studios språk. Eksporter tekster… og Importer tekster… flytter meldingene som CSV (Name;Message;de;fr …) til og fra en oversetter.
- Alarmhistorikk på PLS-en: Procerion-runtimen (v0.43.0 eller nyere) fører hva som skjer med alarmene i alarmkonfigurasjonen (kom, gikk, kvittert) i en fil på PLS-en, også når ingen er tilkoblet; de siste 1000 hendelsene beholdes. Historikk på PLS-en i alarmkonfigurasjonen viser den med nyeste først, med filter og Eksporter CSV …. En alarm som kommer og går svært ofte gir høyst 120 hendelser i minuttet; resten telles i én «Utelatt»-hendelse.
- Tømme og eksportere: Eksporter CSV … i Historikk på PLS-en lagrer alt PLS-en har (den venter til alt er lest). Tøm på PLS-en … sletter historikken der etter en bekreftelse (Procerion-runtime v0.44.0 eller nyere); én hendelse sier hvem som tømte den og når, og alarmene som er på nå, blir stående. HMI-gatewayen kan ikke tømme.
- Merker i opptakene: med Procerion-runtime v0.45.0 eller nyere merker runtimen selv alarmene fra alarmkonfigurasjonen i Scope og den svarte boksen, og en alarm som kommer lagrer den svarte boksen når «Lagre når en alarm kommer» er valgt, også uten HMI. Gatewayen og forhåndsvisningen merker da bare HMI-ets egne alarmer. Se [[SCOPE]].
- Historikk i HMI-et: en alarmliste med PLS-ens alarmer får knappen History ved siden av Acknowledge på nettsiden og i procerion-visu (gjennom procerion-hmi-gateway 0.999.199 eller nyere). Den viser historikken til listens egne alarmer med nyeste først, med dato og klokkeslett i panelets tid, og nye hendelser kommer av seg selv; trykk History igjen for de aktuelle alarmene. Meldingen vises på panelets språk. Visu-forhåndsvisningen i Studio har samme knapp med Ekte data på, når den tilkoblede runtimen fører historikk.

## Operatørpålogging

Kryss av Operatører logger inn for å skrive under Operatørpålogging i båndets fane Visu (hengelåsen), så bare påloggede operatører kan skrive og kvittere på panelene. De logger inn med Log in på panelet (nettsiden og procerion-visu) som en bruker i runtimen (Brukere og roller) og får rollen til den brukeren.

- Rollen som velges der, gjelder all skriving; en knapp, verdi eller rad i en parameterliste kan ha sin egen under Rolle, for eksempel ingeniør for en tilbakestilling.
- Logg ut etter: operatøren logges ut etter så lang tid uten skriving eller kvittering (0: til Log out).
- Gatewayen sjekker hver skriving og fører hvem som gjorde det i journalen; fem feil pålogginger gjør at panelet venter 30 s.
- Hvem ser hver side: en side kan være for en rolle, for eksempel en serviceside for ingeniører. Gatewayen sender verdiene på siden bare til paneler som er logget inn med den rollen eller høyere, og panelet viser en hengelås i stedet for siden til da.
- Operatører kan logge inn med PIN-kode: panelet viser et tastatur. En administrator gir hver bruker en PIN-kode på 4 til 8 sifre under Brukere og roller (runtime v0.76.0 eller nyere); to brukere kan ikke ha samme kode.
- En berøring av panelet holder påloggingen i live, så en operatør som bare ser på, ikke logges ut.
- I forhåndsvisningen viser Forhåndsvis som sidene og slipper gjennom skrivingene en pålogging med den rollen ville fått.
- Krever procerion-hmi-gateway 0.999.273 og, på PLS-en, Procerion Runtime v0.75.0 eller nyere. Roller per side, PIN-koder og aktivitet krever 0.999.274 og v0.76.0. Tilgangsnøkkelen trengs fortsatt.

## OPC UA på PLS-en

Andre systemer (SCADA, byggautomasjon, UaExpert) kan lese PLS-programmet over OPC UA. Kryss av for Kjør OPC UA-serveren på PLS-en i kortet OPC UA på PLS-en under Runtime-tilkobling og last opp; Procerion-runtimen (v0.73.0 eller nyere, TLS på kontrollporten) starter serveren ved siden av seg.

- Klientene kobler til `opc.tcp://plc:4840` med Basic256Sha256 (signer og krypter). Programmets variabler ligger under mappa PLC, én mappe per del av stien.
- En ny klient avvises til en administrator klarerer sertifikatet i Sertifikater-kortet, der det står blant de avviste.
- Klientene logger inn med brukernavn og passord til en runtimebruker (Brukere og roller) og får rollen til den brukeren. Skriving krever Klientene kan skrive til programmet, rollen operatør eller høyere og en variabel symbolkonfigurasjonen lar dem skrive (alle uten symbolkonfigurasjon). Runtimen logger hver skriving.
- Klienter uten brukernavn kan bare lese når det er krysset av. Endepunktet uten kryptering er bare for et lukket nett: der tar serveren bare anonyme lesere.

## Livskanten

Kanten rundt HMI-et viser at PLS-programmet faktisk går. Den puster grønt så lenge runtimen melder nye sykluser gjennom gatewayen. Blir den stående stille og grå, kan du ikke stole på verdiene. Det skjer når programmet er stoppet, forbindelsen er brutt, gatewayen har frosset eller runtimen er borte. Grunnen står i statuslinjen i procerion-visu og som verktøytips på kanten i nettleseren. Krever gateway 0.999.248 og Procerion Runtime v0.64.0 eller nyere. Med redusert bevegelse (nettleserinnstillingen, eller `PROCERION_REDUCED_MOTION=1` for procerion-visu) er kanten fast grønn i stedet for å puste.

## Merknader

- **Symbol Configuration** (Legg til objekt → Symbolkonfigurasjon … under en Procerion-PLS) begrenser hva HMI-gatewayen på PLS-en kan lese og skrive: bare variablene som står der, og skriving bare for dem som er merket «Les og skriv». Studio selv begrenses ikke. Det MQTT publiserer, må også stå der (Studio 0.999.278, runtime v0.77.0). «Legg til HMI-ets signaler» fører opp det HMI-et på PLS-en bruker; bygget stopper hvis et signal mangler. Procerion-runtime v0.42.0 eller nyere. Tilgangsstier programmet deklarerer med `VAR_ACCESS`, legges til ved hvert bygg (`READ_WRITE` gir skriving).
- Eksporter design som JSON … og Eksporter nettforhåndsvisning … ligger i Fil-menyen i designeren.
- Se også [[WATCH]] og [[GETTING_STARTED]].
