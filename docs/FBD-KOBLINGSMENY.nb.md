# Koblingsmeny i FBD · GUI v0.36.0

English: [FBD-KOBLINGSMENY.md](FBD-KOBLINGSMENY.md).

Høyreklikk direkte på et synlig segment av en FBD-ledning for å vise hvilken kilde og inngang koblingen gjelder. Menyen opplyser om koblingen bruker forrige syklus. Delete connection fjerner kun ledningen, uten å slette blokkene. Undo diagram gjenoppretter den. Sletting er deaktivert når diagrammet ikke er redigerbart.

Ledningen fremheves under musepekeren. Høyreklikk på selve inngangsporten beholder den eksisterende direkte frakoblingen. Begge operasjoner inngår i diagrammets angrehistorikk og påvirker ikke runtime før et nytt program bygges og lastes opp.

Regresjonstesten bruker musehendelser til å åpne menyen, slette koblingen og kontrollere at angre gjenoppretter hele dokumentet.
## Endre tilbakekobling · GUI v0.37.0

Ledningens høyreklikkmeny har Use value from previous scan. Valget kan endres på eksisterende koblinger uten å tegne dem på nytt. Tilbakekobling beholder den oransje ruten med 1 scan og går gjennom den eksisterende ST-genereringen for forrige-syklusverdier. Menyen viser nå også blokkens faktiske inngangsnavn (som IN, CU eller R).

Endringen valideres som en ny kobling før dokumentet endres. Forsøk på å fjerne nødvendig syklusforsinkelse avvises med feil; eksisterende diagram beholdes. Endringen kan angres. Regresjonstesten dekker menyvalg, angre og at en selvkobling ikke kan gjøres om til en vanlig syklisk ledning. Feilmeldingen for umarkerte sykluser er oppdatert slik at den ikke lenger påstår at tilbakekobling generelt mangler støtte.

## Festing til rutenett · GUI v0.38.0

Snap to grid aktiverer 24 px-rutenettet for nye blokker og blokker som slippes etter drag. Valget er av som standard og beholdes i editorøkten. Under drag beveger blokken seg fritt; avrunding skjer ved slipp, slik at små musebevegelser ikke går tapt. Hold Alt ved slipp eller plassering for å omgå festing. Snap selected block kan justere valgt blokk uten å aktivere automatisk festing.

Manuell redigering av X/Y i egenskapspanelet beholder eksakte koordinater. Flytting og avrunding inngår i én angreoperasjon. Koblinger følger blokkene som før. Innstillingen endrer ikke eksisterende diagram før en blokk flyttes eller brukeren velger eksplisitt justering. Test bruker musehendelser og kontrollerer rutenettkoordinater, dokumentgrenser og at angre gjenoppretter posisjonen før drag.

## FBD-hurtigtaster · GUI v0.39.0

Klikk på en blokk eller diagramflaten for tastaturfokus. Ctrl+C kopierer valgt blokk, Ctrl+V limer den inn i aktivt network, Ctrl+D kopierer og limer inn valgt blokk, og Delete sletter valgt blokk med tilknyttede ledninger. macOS bruker Cmd. Skrivebeskyttet diagram tillater kopiering, men ikke endringer. Når et tekst- eller egenskapsfelt har fokus, håndterer ikke diagrammet disse tastene.

Blokkutklippet er foreløpig internt i den aktuelle FBD-editoren; koblinger følger ikke med. Operativsystemets utklippstavle får en tekstmarkør med blokknavnet ved kopiering, slik at native paste-hendelser også virker når utklippstavlen var tom. Ctrl+V tolker ikke vilkårlig tekst som blokker. Eksisterende regler for nye ID-er, navngiving, bindinger og støttede blokktyper brukes. Endringer inngår i Angre diagram. GUI-test dekker duplisering, sletting, angre, fokus og skrivebeskyttelse.

## Angre/gjør om med tastatur · GUI v0.40.0

Ctrl+Z angrer diagramendringer. Ctrl+Shift+Z eller Ctrl+Y gjør dem om. macOS bruker Cmd. Tastene gjelder bare når diagramflaten har fokus og diagrammet er redigerbart. Et navnefelt eller annet tekstfelt beholder sin egen angrehistorikk. Under pågående muse-drag brukes ikke tastatursnarveiene for historikk. Knapper for Angre diagram og Gjør om diagram er uendret. Regresjonstesten dekker angre, begge gjør-om-kombinasjoner og fokusavgrensning.

## Piltastflytting · GUI v0.41.0

Med diagramfokus flytter piltastene valgt blokk 1 px, eller 24 px når Snap to grid er aktivt. Shift øker steget ti ganger. Ved aktiv festing avrundes posisjonen til rutenettet; en blokk som opprinnelig står utenfor rutenettet kan derfor flytte litt mer ved første trykk. Flytting begrenses til diagrammets koordinatgrenser og inngår i angrehistorikken. Under muse-drag eller i skrivebeskyttet diagram flyttes ikke blokker med tastaturet. Tekst- og egenskapsfelt beholder sin vanlige pilnavigasjon.

Diagrammet låser pilfokus mens det er valgt, slik at GUI-rammeverket ikke flytter tastaturfokus til en annen knapp etter første piltrykk. GUI-test dekker flere påfølgende trykk, Shift, rutenett, angre og skrivebeskyttelse.

## Dra koblinger · GUI v0.42.0

En BOOL-kobling kan nå opprettes ved å dra fra en utgangsport og slippe på en inngangsport i samme network. En midlertidig ledning følger musepekeren. Eksisterende klikk på utgang og deretter inngang virker fortsatt. Slipp utenfor inngang avbryter drag-modus. Esc avbryter verktøyet. Feedback-valget brukes som ved klikk-metoden, og eksisterende validering av porter og sykluser beholdes. Skrivebeskyttede diagrammer kan ikke kobles om.

Koblingshintet har en fast tekstlinje slik at diagrammet ikke hopper når koblingen starter. GUI-test dekker drag fra utgang til inngang, angre som én handling, slipp utenfor inngang og skrivebeskyttelse.

## Bytt logikkblokktype · GUI v0.43.0

Velg en AND, OR, XOR, NAND, NOR eller NOT-blokk og åpne egenskapspanelet. Logic block type lar deg bytte mellom disse typene når målprofilen støtter dem. Navn, ID, posisjon, utgående koblinger og fortsatt gyldige innganger beholdes. Bytte til færre innganger fjerner ledninger til porter som ikke lenger finnes. Undo diagram gjenoppretter type og koblinger samlet.

Bytte fra NOT til en operator med flere innganger oppretter ikke nye koblinger automatisk; nødvendige innganger må kobles før bygg. Et tidligere konfigurert input_count beholdes i blokkdata. Bytte av timer-, teller- og andre blokker med minne er foreløpig ikke med i typevelgeren. GUI-test dekker bytte fra AND til NOT, bevaring av gyldige koblinger, fjerning av ekstra inngang og angre.

## Beslektede funksjonsblokker · GUI v0.44.0

Block type omfatter nå TON/TOF/TP, CTU/CTD, SR/RS og R_TRIG/F_TRIG som separate familier. Bare målprofilens støttede typer kan velges. Navn, blokk-ID, posisjon, PT/PV og eksisterende ledninger beholdes. Angre gjenoppretter hele endringen. Inn- og utgangsnavn oppdateres til den nye typen.

Bytte endrer blokkens funksjon: for eksempel blir CTU-inngangen R til LD på CTD, og SR/RS endrer prioritet. Ledninger beholdes etter portnummer; tilkoblingene må derfor vurderes ut fra den nye blokkens semantikk. Det bevares ingen kjørende runtime-tilstand ved typebytte i editoren. Programmet må bygges og lastes opp som andre kildeendringer. GUI-test kontrollerer bytte i alle fire familier, bevaring av parametere og ledninger samt angre. Dette erstatter v0.43-avgrensningen for blokker med minne.

## Inverter inngang · GUI v0.45.0

Høyreklikk ledningen og velg Invert input. Inverteringen vises som en liten sirkel foran inngangsporten, lagres som inverted i koblingsdata og kan angres. Verdien negeres når inngangen leses. Dette gjelder vanlige signaler og tilbakekobling: forrige-syklusverdien lagres uinvertert, og NOT påføres ved lesing. Lokal BOOL-forhåndsvisning og ST-generering bruker samme regel. For blokker som krever runtime Watch gjelder de tidligere begrensningene i lokal forhåndsvisning.

Manglende inverted-felt i eldre prosjekt-/diagramfiler tolkes som false. Eldre GUI-versjoner som avviser ukjente felter kan ikke nødvendigvis åpne filer lagret med den nye koblingsegenskapen. Prosjektets eksisterende backupmekanisme beholdes. Tester dekker meny, angre, BOOL-evaluering, ST for vanlig/tilbakekoblet signal, lagringsrundtur og innlesing uten inverted-felt. Ingen programendringer lastes automatisk til runtime.

## Sett inn NOT på ledning · GUI v0.46.0

Høyreklikk en ledning og velg Insert NOT block. Editor plasserer en ny NOT-blokk i et ledig område nedenfor koblingens endepunkter, velger den nye blokken og erstatter ledningen med to koblinger. Eksisterende feedback- og inverteringsvalg følger koblingen inn til den nye NOT-blokken; koblingen videre til opprinnelig inngang er vanlig og uinvertert. Dermed legges én ekstra NOT-operasjon til signalet.

Endringen valideres på en kopi før diagrammet oppdateres. Blokkgrense, målprofilens NOT-støtte og koordinatgrenser respekteres. Hvis ingen egnet plass finnes eller diagrammet blir ugyldig, beholdes originalen. Angre fjerner innsettingen og gjenoppretter opprinnelig ledning i én handling. GUI-test dekker menyinnsetting, endret BOOL-resultat og angre; en tilleggskontroll verifiserer videreføring av feedback/invertering.

## Erstatt NOT med inngangsinvertering · GUI v0.47.0

Høyreklikk en NOT-blokk og velg Replace NOT with inverted inputs. Den tilkoblede kilden kobles direkte videre til alle mottakerne, og inverteringsflaggene kombineres slik at BOOL-resultatet beholdes. Blokken fjernes. Endringen valideres på en kopi og inngår i én angreoperasjon.

Konvertering krever tilkoblet inngang, minst én tilkoblet utgang og vanlige ledninger både inn og ut. Koblinger med feedback avvises, fordi flytting av NOT over en forsinkelse kan endre oppstartsverdier eller syklustiming. Originaldiagrammet beholdes ved feil. Test dekker meny, angre, kombinasjoner av inn-/utgangsinvertering, bevart BOOL-resultat og avvisning uten mutasjon når feedback er brukt.

## Finn blokk · GUI v0.48.0

Find block i FBD-verktøyraden eller Ctrl+F (Cmd+F på macOS) med diagramfokus åpner blokksøket. Søket matcher navn, blokktype, variabelbinding og network-navn, uten skille mellom store og små bokstaver. Resultatene viser network-nummer og navn. Klikk et treff for å velge blokken, aktivere riktig network, vise egenskapene og rulle blokken frem.

Søket gjelder alle networks i den aktuelle FBD-editoren, ikke hele prosjektet. Søk og navigering endrer ikke diagramdata eller angrehistorikk og fungerer også i skrivebeskyttet visning. En GUI-test kontrollerer treff i et annet network, valgt blokk og uendret dokument.

## Deaktiver networks · GUI v0.49.0

Hvert network har valget «Enabled for build». Fjern avkrysningen for å utelate networket fra generert ST og lokal forhåndsvisning. Innholdet beholdes, kan redigeres og lagres i prosjektet. Endringen kan angres. Eldre prosjekter åpnes med alle networks aktivert.

Bygg avvises dersom ingen aktive networks inneholder blokker. Deaktivering endrer ikke programmet som allerede kjører på PLS-en; dette krever nytt bygg og opplasting.


## Flytt networks med knapper · GUI v0.50.0

Opp- og nedknappene i network-overskriften flytter hele networket ett trinn. Dra-og-slipp er fortsatt tilgjengelig. Knapper ved første og siste posisjon deaktiveres når flytting i den retningen ikke er mulig; begge er deaktivert i skrivebeskyttet visning. Innhold, ID, navn og byggstatus beholdes. Flytting kan angres som én handling og påvirker rekkefølgen i generert ST ved neste bygg. Ingen endring lastes automatisk til PLS-en.


## Network-kontroller · GUI v0.50.1

Flyttekontrollene ligger nå i en egen kolonne til venstre for network-innholdet. Øverst ligger et drahåndtak med seks prikker, deretter opp- og nedknapp. Pilene tegnes som linjer og krever ingen spesielle skrifttypetegn. Verktøytips beskriver handlingene.


## Network-navigering · GUI v0.51.0

Go to network viser alle networks i dokumentrekkefølge med navn og antall blokker. Networks som er utelatt fra bygg er merket. Velg et network for å rulle til det og åpne egenskapene. Navigering fungerer i skrivebeskyttet visning, endrer ikke prosjektdata og avbryter en eventuell påbegynt ledning.


## Sett inn network · GUI v0.52.0

Høyreklikk network-tittelen og velg Insert network before eller Insert network after. Det nye networket er tomt, aktivert for bygg og får en unik ID. Det velges automatisk og rulles frem. Eksisterende innhold beholdes, og innsetting inngår i vanlig angrehistorikk. Valgene er deaktivert i skrivebeskyttet visning og ved grensen på 128 networks.


## Kompakt verktøyrad · GUI v0.53.0

FBD-handlinger er samlet i en verktøyrad med tegnede ikoner og verktøytips: søk, angre/gjør om, fest valgt blokk, kopier/lim inn, dupliser network, avbryt, lagre og åpne. Rutenett, network-velger og forhåndsvisningsvalg beholdes med tekst. Verktøyraden bryter ved smale vinduer. Bygg/opplasting bruker også ikoner; forklaringene ligger under informasjonstipset, og ST-menyen åpner generert kildekode. Aktiveringsregler og tastatursnarveier beholdes.


## Fold networks · GUI v0.54.0

Pilknappen ved network-tittelen viser eller skjuler diagrammet. Navn, byggstatus og antall blokker er fortsatt synlig. Dette er bare en visningsinnstilling for editorøkten: den endrer ikke prosjektfil, bygg eller angrehistorikk. Go to network og blokksøk åpner automatisk et sammenfoldet network før navigering. Fungerer også i skrivebeskyttet visning.


## Fold eller vis alle · GUI v0.55.0

To tegnede ikoner i FBD-verktøyraden folder alle networks sammen eller viser alle diagrammer. Verktøytips identifiserer handlingene. Dette gjelder kun visningen i editorøkten og virker også i skrivebeskyttet visning. Påbegynte ledninger avbrytes når visningen endres.


## Dupliser fra network-menyen · GUI v0.56.0

Høyreklikk network-tittelen og velg Duplicate network. Kopien legges rett etter networket du klikket på, uavhengig av tidligere valgt network, og velges/rulles frem. Blokker, parametere og koblinger beholdes. Som ved duplisering fra verktøyraden fjernes utgangenes variabelbindinger fra kopien for å unngå flere skrivere. Hele kopieringen kan angres. Handlingen er deaktivert i skrivebeskyttet visning og ved 128 networks.


## Flytt til første eller siste posisjon · GUI v0.57.0

Høyreklikk network-tittelen og velg Move network to top eller Move network to bottom. Networket flyttes samlet og kan angres som én handling. Valgene er deaktivert i skrivebeskyttet visning og når networket allerede ligger i ønsket ende. Rekkefølgen brukes ved neste bygg; ingen endring lastes automatisk til runtime.


## F2 for blokknavn · GUI v0.58.0

Velg en blokk i diagrammet og trykk F2. Egenskapspanelet åpnes med fokus i navnefeltet. Snarveien gjelder når diagrammet har tastaturfokus, og respekterer skrivebeskyttelse og målprofilens blokkstøtte. Endring av navn inngår i vanlig angrehistorikk. En påbegynt ledning avbrytes ved overgang til navnefeltet.


## Koble fra blokk · GUI v0.59.0

Høyreklikk blokkens overskrift eller kropp og velg Disconnect block. Alle inn- og utgående ledninger fjernes, inkludert tilbakekoblinger. Blokk, navn, posisjon, parametere og variabelbinding beholdes. Handlingen kan angres samlet og er deaktivert i skrivebeskyttet visning eller når blokken ikke har ledninger. Manglende innganger må kobles igjen før neste bygg.


## Tastaturnavigering mellom networks · GUI v0.60.0

Når diagrammet har fokus: Ctrl+Home/End går til første/siste network (Cmd på macOS). Alt+Page Up/Page Down går til forrige/neste i dokumentrekkefølge og stopper ved endene. Networket åpnes om det var sammenfoldet, og rulles frem. Valgt blokk og påbegynt ledning fjernes fra visningsvalget. Navigering fungerer i skrivebeskyttet visning og endrer ikke prosjekt eller angrehistorikk. Snarveiene overtar ikke tastetrykk mens du skriver i et tekstfelt.


## Blokkkommentarer · GUI v0.61.0

Velg en blokk og skriv en kommentar i egenskapspanelet. Kommentaren vises som verktøytips over blokk og overskrift, inngår i blokksøk og følger kopiering/duplisering. Kommentarer lagres i prosjekt-/diagramfilen og påvirker ikke generert ST. Endringer kan angres. Eldre filer uten kommentarfelt åpnes med tom kommentar. Filer med kommentarer krever denne eller nyere GUI-versjon dersom eldre versjoner avviser ukjente felter.


## Koblingsoversikt · GUI v0.62.0

Block connections nederst i blokkegenskapene viser ledninger inn og ut med kilde, mottaker og portnavn. Tilbakekobling merkes 1 scan og invertering NOT. Klikk en rad for å velge og rulle frem blokken i den andre enden. Navigering fungerer i skrivebeskyttet visning og endrer ikke diagrammet.


## Slett fra koblingsoversikten · GUI v0.63.0

Høyreklikk en rad i Block connections og velg Delete connection. Bare ledningen til den aktuelle inngangsporten fjernes; andre koblinger og blokkdata beholdes. Angre gjenoppretter ledningen med feedback og inverteringsvalg. Sletting er deaktivert i skrivebeskyttet visning eller når endepunktenes blokker ikke støttes av målprofilen.


## Ukoblede innganger · GUI v0.64.0

Block connections viser manglende inngangsporter med navn, også IN3–IN16 på operatorer med variabelt antall innganger. Vanlige ledninger og tilbakekoblinger regnes som tilkoblet. Når alle innganger har ledning, vises All inputs are connected. Oversikten kontrollerer koblingene i editoren, ikke signalverdier eller hele programmets gyldighet.


## Søk etter manglende koblinger · GUI v0.65.0

Find block har filteret Only blocks with unconnected inputs. Det kombineres med tekstsøket og gjelder alle networks i dokumentet, også de som er utelatt fra bygg. Klikk et treff for å vise blokken og inngangsoversikten. Filteret undersøker om inngangene har ledninger og erstatter ikke compilerens fullstendige validering.


## F8 for manglende koblinger · GUI v0.66.0

Med diagramfokus går F8 til neste blokk med ukoblede innganger, og Shift+F8 til forrige. Navigeringen bruker network- og blokkrekkefølgen i dokumentet, går rundt ved endene og hopper over networks som er utelatt fra bygg. Blokken velges og rulles frem, også i skrivebeskyttet visning. Dette er en kontroll av manglende ledninger, ikke full compilervalidering.


## Marker manglende innganger · GUI v0.67.0

Utropstegnikonet i FBD-verktøyraden slår Highlight unconnected inputs av og på. Ukoblede inngangsporter får gul ring, også i networks som er utelatt fra bygg. Tilkoblede porter beholder vanlig utseende. Dette er en visningsinnstilling for editorøkten og endrer ikke prosjekt eller angrehistorikk.


## Inverter fra koblingsoversikten · GUI v0.68.0

Høyreklikk en rad i Block connections og bruk Invert input. Inverteringen vises som NOT i listen og som sirkel ved inngangsporten. Ledningens øvrige innstillinger, inkludert tilbakekobling, beholdes. Endringen lagres og kan angres. Skrivebeskyttelse og målprofilens støtte respekteres.


## Tilbakekobling fra koblingsoversikten · GUI v0.69.0

Høyreklikk en rad i Block connections og velg Use value from previous scan. Endringen valideres på en kopi før den tas i bruk. Hvis en vanlig kobling ville skape en umerket syklus, beholdes originalen og feilen vises. Ledningsrekkefølge og invertering bevares. Endringen kan angres, og listen markerer tilbakekoblingen med 1 scan.


## Snarveioversikt · GUI v0.70.0

Spørsmålstegnet i FBD-verktøyraden viser en kompakt oversikt over søk, navneendring, kopiering, duplisering, angre, flytting og navigering. Den viser Ctrl på Windows/Linux og Cmd på macOS, og forklarer at snarveiene gjelder diagramfokus. Oversikten er oversatt til engelsk, norsk, tysk og fransk.


## Variabelbruk · GUI v0.71.0

Lenkeikonet i verktøyraden åpner FBD variable references. Velg en variabel for å se Input-blokker som leser den og Output-blokker som skriver den. Bindinger matches uten skille mellom store og små bokstaver. Også bindinger som mangler deklarasjon og networks utelatt fra bygg vises. Klikk et treff for å velge og vise blokken. Dette gjelder bindingene i gjeldende FBD-dokument, ikke ST-kode eller hele prosjektet.


## Varsler i variabeloversikten · GUI v0.72.0

Variabeloversikten varsler når valgt binding ikke finnes blant dokumentets innleste BOOL-deklarasjoner, eller når flere Output-blokker i aktive networks skriver samme variabel. Networks utelatt fra bygg telles ikke som skrivere. Oppslag ignorerer store/små bokstaver. Dette er veiledning i gjeldende FBD-dokument; compilerens validering gjelder fortsatt ved bygg.


## Referanser fra blokkegenskaper · GUI v0.73.0

En blokk med variabelbinding har knappen Find variable references i egenskapspanelet. Den åpner variabeloversikten med blokkens binding valgt. Knappen fungerer også ved skrivebeskyttelse, og endrer ikke diagramdata. Oversikten gjelder bindinger i det åpne FBD-dokumentet.


## Filtrer variabelbruk · GUI v0.74.0

Variabeloversikten kan vise All references, Read eller Write, kombinert med Enabled networks only. Filtrene påvirker bare trefflisten og beholdes i editorøkten. Varslene om deklarasjon og flere skrivere gjelder fortsatt valgt variabel uavhengig av tilgangsfilteret.


## Kopier variabelreferanser · GUI v0.75.0

Copy references as CSV kopierer trefflisten for valgt variabel med gjeldende filtre til utklippstavlen. Kolonnene beskriver variabel, lesing/skriving, network-rekkefølge/navn/byggstatus og blokk-ID/navn/type. CSV bruker stabile engelske kolonnenavn, siterte felt og beskyttelse mot formelprefikser ved innliming i regneark. Ingen prosjektdata endres.


## Fest helt network til rutenett · GUI v0.76.0

Høyreklikk network-tittelen og velg Snap network to grid. Alle blokkenes posisjoner avrundes til nærmeste 24 px-rutepunkt innenfor diagramgrensene. Navn, rekkefølge, koblinger og øvrige egenskaper beholdes. Endringen kan angres samlet. Funksjonen flytter ikke blokker for å unngå overlapp; dette er innretting, ikke automatisk layout.


## Network-filter i blokksøk · GUI v0.77.0

Find block har en network-velger med All networks som standard. Valget kombineres med tekstsøk og filter for ukoblede innganger. Filtreringen følger network-ID, slik at networks med samme navn fortsatt kan skilles. Hvis valgt network slettes, går filteret tilbake til All networks.


## Unike kopinavn · GUI v0.78.0

Ved gjentatt kopiering/duplisering får blokker og networks første ledige kopinavn, for eksempel Enable copy og Enable copy 2. Eksisterende navn sammenlignes uten skille mellom store og små bokstaver. Blokknavn sjekkes innenfor mål-networket, network-navn i dokumentet. Originalene endres ikke, og øvrige kopieringsregler beholdes.


## Ledig plass ved blokk-kopiering · GUI v0.79.0

Innliming og duplisering prøver først en plass til høyre for originalen, deretter under og så ledige rutepunkter i diagramområdet. Blokken plasseres med avstand til eksisterende blokker og innenfor grensene. Mangler egnet plass, avvises kopieringen uten å endre dokumentet. Eksisterende ledninger flyttes ikke, og kopien får fortsatt ingen nye ledninger automatisk.


## Vis valgt blokk · GUI v0.80.0

Rammeikonet i verktøyraden eller Home med diagramfokus ruller frem valgt blokk. Hvis ingen blokk er valgt, vises aktivt network. Sammenfoldede networks åpnes ved navigering til en blokk. Innlimte og dupliserte enkeltblokker rulles nå frem automatisk etter plassering. Prosjektdata endres ikke av navigeringen.


## Klipp ut blokk · GUI v0.81.0

Ctrl+X (Cmd+X på macOS) med diagramfokus kopierer valgt blokk til editorens interne utklippstavle og fjerner blokken med tilhørende ledninger. Velg et annet network og bruk Ctrl+V for innliming. Utklipping og innliming er separate handlinger som kan angres. Vanlige innlimingsregler gjelder: nytt ID/kopinavn, ledig plass, ingen ledninger og tømt utgangsbinding. Parametere og kommentar følger blokken. Skrivebeskyttet visning tillater ikke utklipping.


## Sakseikon · GUI v0.82.0

Klipp ut blokk finnes nå som et tegnet sakseikon i FBD-verktøyraden. Handlingen er den samme som Ctrl+X og krever en valgt blokk i redigerbart diagram. Verktøytipset følger valgt språk.


## Flytting med klipp-og-lim · GUI v0.83.0

Første vellykkede innliming etter utklipping bevarer variabelbinding og originalt blokknavn, med et unikt kopinavn hvis målet allerede har navnet. Nye ledninger opprettes ikke. Etter innliming eller angre/gjør om brukes vanlige kopieringsregler igjen, inkludert tømt utgangsbinding. Mislykket innliming beholder flyttemodusen slik at et annet network kan prøves. Dette erstatter v0.81-regelen om alltid å tømme utgangsbinding etter utklipping.


## Kopier og klipp ut fra blokk-menyen · GUI v0.84.0

Høyreklikk blokkens overskrift eller kropp for Copy block og Cut block. Handlingen gjelder blokken du klikket på. Kopiering er tilgjengelig også i skrivebeskyttet visning; utklipping krever redigeringstilgang. Innliming følger samme regler som ved verktøyrad og tastatursnarveier.


## Innliming fra network-meny · GUI v0.85.0

Høyreklikk network-tittelen og velg Paste block. Innlimingen bruker networket du klikket på, finner ledig plass og viser den nye blokken. Vanlige regler for kopiering og første innliming etter utklipping gjelder. Menypunktet er deaktivert uten intern blokkopi, ved skrivebeskyttelse eller manglende støtte for blokktype.


## Ryddig tilstand ved diagramåpning · GUI v0.86.0

Åpning av en annen diagramfil nullstiller flyttemodus, valgt network-filter, åpne søke-/referansevinduer og canvas-valg. En blokk i intern utklippstavle beholdes som vanlig kopi, slik at en tidligere utklippet utgang ikke utilsiktet beholder binding ved innliming i det nye diagrammet. Diagramåpning inngår fortsatt i den eksisterende angrehistorikken.


## F2 for network-navn · GUI v0.87.0

Klikk network-tittelen og trykk F2 for å fokusere navnefeltet i egenskapspanelet. Når en blokk er valgt, gjelder F2 fortsatt blokknavnet. Navneendringen kan angres og påvirker ikke diagraminnholdet. Skrivebeskyttet visning tillater ikke navneendring.


## Synlige kommentarer · GUI v0.88.0

Blokker med kommentar viser en liten snakkeboble i overskriften. Hold pekeren over blokken for å lese kommentaren. Søkehintet i Find block nevner nå også kommentarer. Ikonet tegnes uten ikonfont og påvirker ikke blokkstørrelse eller programdata.


## Dupliser blokk fra meny · GUI v0.89.0

Høyreklikk en blokk og velg Duplicate block. Kopien får ny ID, unikt navn og ledig plass, og velges/rulles frem. Ledninger kopieres ikke og utgangsbinding tømmes. Intern utklippstavle beholdes. Dupliseringen kan angres som én handling og krever redigerbart diagram.


## Duplisering bevarer utklippstavlen · GUI v0.90.0

Ctrl+D (Cmd+D på macOS) bruker nå samme dupliseringshandling som høyreklikkmenyen. Intern utklippstavle og eventuell flyttemodus beholdes. Kopien får fortsatt ledig plass og unikt navn, og dupliseringen kan angres.


## Ryddige valg etter angre · GUI v0.91.0

Angre/gjør om fjerner nå blokkvalg som ikke finnes i det gjenopprettede dokumentet, velger et eksisterende network hvis aktivt network forsvinner og avbryter påbegynt ledning. Ugyldige sammenfoldings-ID-er og ventende navigering/fokus ryddes også bort. Gyldige blokkvalg beholdes.
