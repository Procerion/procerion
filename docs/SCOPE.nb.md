# Procerion Scope (Studio 0.999.134, runtime v0.25.0)

English: [SCOPE.md](SCOPE.md).

Et oscilloskop for PLS-programmet. Runtimen tar opp de valgte variablene etter hver kjøring av en
task og stempler hver sampling med taskens planlagte frigivelsestid. Studio henter opptaket i
blokker og tegner det. Watch-grafen tegner det som kommer fram til Studio, med Studios klokke og
høyst hvert 100 ms. Skopet mister ingen syklus, og tidsaksen er runtimens egen.

## Bruk

- Åpne skopet med «Scope» i Watch-verktøylinjen eller under Debug. Det er et dokument, og det kan
  åpnes i eget vindu med «↗ Pop out», for eksempel på en annen skjerm.
- Legg til kanaler ved å dra variabler hit fra Watch eller Variabler / Signaler, eller med
  «Add to scope» i høyreklikkmenyen i Watch. Opptil 16 kanaler: BOOL, tall og TIME.
- Velg task (standard er busscyklus-tasken), «every» (hver n-te kjøring) og bufferlengde, og
  trykk «● Record». «■ Stop» avslutter, og det som er igjen i bufferet hentes.
- **Visningen:**
  - Analoge kanaler deler akse, eller får hver sin skala med «Own scales».
  - BOOL-kanaler står som digitale baner under.
  - Tidsaksen viser ms eller s etter utsnittet.
- **Mus:**
  - Hjulet zoomer rundt pekeren, Shift+hjul flytter sidelengs.
  - Dra for å flytte, dobbeltklikk for å se alt («Fit»).
  - «Follow» holder de nyeste sekundene i bildet (0,1 s til 5 min).
- **Markører A og B:**
  - Klikk på knappen og deretter i plottet for å sette dem. Dra dem for å flytte.
  - Tabellen gir tid, Δt, 1/Δt og verdien til hver kanal ved A og B, med differansen.
- **Forklaringen:** verdien ved A (ellers den nyeste), og min, maks og snitt i utsnittet.
- Når pekeren holdes over plottet, vises tid og verdier.
- «Export CSV…» lagrer hele opptaket med sekunder fra første sampling.
- Tegningen tar én pikselkolonne om gangen: første, laveste, høyeste og siste verdi. Da tegnes en
  million samplinger like raskt som tusen, og ingen topp forsvinner.

## Runtimen

- Plugin-API v1.18:
  - `runtime.scope.start` (`program`, `channels` som symboler, `task`, `every`, `samples`);
  - `runtime.scope.read` (`recording`, `after`, `max` ≤ 20 000);
  - `runtime.scope.stop`;
  - evnen `capabilities.scope`.
- Opptaket ligger i skanneren:
  - Med én skannetråd skjer det etter hver task.
  - Med tråd per task skjer det etter `task_out` under samme lås.
  - Tidsstempelet er når skannet eller tasken skulle startet (fristen), ikke når den faktisk
    startet. Avstanden mellom to samplinger er derfor nøyaktig perioden. Forsinkelse ser du i
    taskstatistikken.
- Ringbufferet har 10 til 500 000 samplinger (standard 100 000). `lost` sier hvor mange som ble
  overskrevet før de ble lest. Studio leser hvert 200 ms og holder opptil en million samplinger.
- Én opptaker per runtime: en ny start erstatter den som går. Et nytt program avslutter
  opptaket («The program changed»).
- HMI-gatewayens pålogging kan ikke ta opp.
- En verdi som ikke kan leses, er `null` på ledningen og NaN i klientene.

## Testet

- `procerion-runtime` `scope::tests`: ringbuffer, hver n-te kjøring, tall fra verdier.
- `scope::controller_tests`: en kjørende kontroller.
  - Hver syklus kommer med, med eksakt 10 ms mellom tidsstemplene.
  - STRING, ukjent task og feil bygg avvises.
  - Stopp og nytt program avslutter opptaket.
- `plugins/procerion` `tests/control.rs` `the_scope_records_every_cycle_through_the_adapter`:
  gjennom adapterprosessen og TLS, som fra Studio.
- `plc-runtime-client` `scope::tests` og kontrakttestene, med eksempler i
  `docs/plugin-api/v1/examples.json`.
- Studio `scope::tests`:
  - forespørsler, blokker og stopp;
  - avrundede akseverdier og tidstekst;
  - 200 000 samplinger tegnet med baner og markører på under 5 s i debug.
- `ui_preview` tegner skopet i mørkt og lyst tema.

## Trigger (Studio 0.999.135, runtime v0.26.0)

Linjen «Trigger» under verktøylinjen. Den vises når runtimen kan trigge (`capabilities.scope_trigger`).

- **Modus:**
  - **Off:** hver sampling, som en strøm.
  - **Normal:** et utsnitt ved hver trigger.
  - **Single:** ett utsnitt, så avsluttes opptaket.
- **Kanal og flanke:** en av kanalene. Flanken er ↑ stigende, ↓ fallende eller ↕ begge.
- **Nivå:** for en BOOL er nivået alltid 0,5, så den trigger på endringen.
- **Before:** hvor stor del av utsnittet som kommer før triggeren (standard 20 %).
- **Window:** utsnittets lengde i samplinger, 10 til 20 000. Lengden i tid er taskens periode ganger
  dette.
- **Runtimen gjør triggingen:**
  - Den ser på hver sampling, også ved 1 ms og 16 kanaler.
  - Ved treff fyller den resten av utsnittet og legger det klart.
  - Studio henter bare ferdige utsnitt, uten kontinuerlig strøm.
  - Inntil 8 utsnitt holdes for en treg leser. Eldre utsnitt droppes og telles som tapt.
- **Visningen:** t = 0 er triggeren, og samplinger før den har negativ tid.
  - En stiplet T-linje står ved 0, og nivået står som en stiplet linje på kanalens skala.
  - Med «Follow» vises hvert nytt utsnitt helt.
- **Status:** «Armed · waiting for … rising through …», «Triggered · filling the window …» og antall
  utsnitt og tapte.
- **API v1.19:**
  - `trigger` i `runtime.scope.start`: `channel`, `edge`, `level`, `pre`, `window`, `single`.
  - `read` med `after` = siste utsnitt gir neste utsnitt, med `trigger_ns`, `frame` og `armed`.
- **Eldre runtime:** Studio sender ikke trigger til en runtime uten evnen. En v0.25-runtime ville
  ellers ha oversett den og strømmet alt.

**Testet:**
- Runtime `scope::tests`:
  - stigende flanker med to utsnitt og tapte utsnitt;
  - enkelt fallende flanke;
  - tidlig trigger med kortere historikk.
- Adapteren gjennom TLS: en enkelttrigger på telleren. Det sjette av ti punkter er triggeren, og
  `trigger_ns` er dets tid.
- Studio `scope::tests::a_triggered_recording_shows_each_window_from_its_trigger`.
- Forhåndsvisning av et trigget utsnitt i mørkt og lyst tema.

## Svart boks på PLS-en (Studio 0.999.136, runtime v0.27.0)

Et opptak som alltid går på PLS-en. Utsnittet rundt et øyeblikk lagres som fil på PLS-en, og kan
hentes etterpå, også når Studio ikke var koblet til. Det lagres i tre tilfeller:
- når en kanal trigger;
- når vakthunden stopper programmet;
- når du ber om det.

**I Studio** («Black box» i skopet):

- **Oppsett:** «Record a black box on the PLC» tar skopets kanaler, task og trigger (en BOOL
  trigger på 0,5). «Take the scope's channels and trigger» henter dem på nytt.
- **Innstillinger:**
  - utsnittets lengde i samplinger og andel før øyeblikket (standard 2000 og 80 %);
  - hvor mange opptak PLS-en beholder (standard 20);
  - korteste tid mellom to triggede lagringer (standard 10 s, for å spare flash);
  - lagring når vakthunden stopper programmet.
- **Lagring:** oppsettet hører til enheten i prosjektet og sendes som `blackbox.json` med neste
  opplasting. Til en runtime uten evnen sendes ingenting, og bygget sier hvorfor.
- **Opptakene på PLS-en:**
  - Tid (UTC) og årsak for hvert opptak. «Open» viser det i skopet fra øyeblikket det ble
    lagret for (t = 0), og × sletter det.
  - «Save now» ber PLS-en lagre utsnittet rundt nå. Det skrives når delen etter nå er tatt opp,
    og listen hentes da på nytt.

**I runtimen:**

- `blackbox.json` i programpakken (`bundle::EXTRAS`) sjekkes før det kjørende programmet røres, og
  tas i bruk etter opplasting og ved oppstart (`Controller::apply_black_box`).
- Kanalene slås opp på sti og type i programmet. Uten navngitt task brukes tasken med kortest
  periode.
- **Opptak:** et eget opptak i skanneren ved siden av skopets, med samme logikk for ringbuffer og
  trigger. Det tar samplinger under en kort lås, og skannet venter aldri på flash.
- **Skriving:** egen tråd hvert 250 ms (`black_box_tick`). Når vakthunden har stoppet programmet,
  lagres det nyeste utsnittet med årsaken «watchdog: …», én gang per ny feil. En feil fra før en
  omstart lagres ikke.
- **Filer:** `blackbox/bb-<ms>-<årsak>-<samplinger>.json` ved siden av runtime-konfigurasjonen.
  - Hver fil skrives som `.tmp` og gis så sitt navn, så et strømbrudd ikke etterlater en halv fil.
  - Bare de `keep` nyeste beholdes. Triggede lagringer som kommer for tett, telles som «left out».
- **API v1.20:** `runtime.blackbox.list`, `get {id}`, `save` og `delete {id}`, og evnen `blackbox`.
  HMI-gatewayens pålogging kan ikke bruke dem.

**Testet:**
- Runtime `blackbox::controller_tests`, mot en kjørende kontroller med programmappe:
  - lagret ved trigger, med triggerpunktet i midten og hver syklus med;
  - lagret på forespørsel;
  - bare de nyeste beholdes;
  - sletting, og avvisning av ugyldige id-er;
  - et nytt program uten svart boks slår den av.
- Vakthunden: bare en ny feil lagrer, med årsak og det siste utsnittet.
- Adapteren gjennom TLS: oppsett fra programmappen, «Save now», liste, henting og sletting.
- Studio:
  - oppsettet fra skopet;
  - kø og svar som ikke rører opptaket;
  - åpning med t = 0;
  - `blackbox.json` bare til en Procerion-runtime med evnen.
- Forhåndsvisning av panelet.

## Fase 4: analyse og hendelser (Studio 0.999.137, runtime v0.28.0, API v1.21)

**I Studio** (menyen «Recording» og valgene y(t), XY og FFT i verktøylinjen):

- **Lagre og åpne:** «Save recording…» skriver det som vises til en `.pscope`-fil (JSON):
  kanalene med regnekanalenes oppskrift, tidene, verdiene, hendelsene, task og periode, og nullpunktet
  på tidsaksen. «Open recording…» åpner en slik fil, eller et svart boks-opptak kopiert fra PLS-en.
  «Export CSV…» er flyttet hit.
- **Referanse:** «Keep as reference» tar vare på det som vises nå. «Open reference…» henter en fil.
  Referansen tegnes svakt under kanalene med samme navn, og kan flyttes langs tidsaksen. Forklaringen
  viser referansens verdi ved markør A (eller ved siste sampling).
- **Regnekanaler:** «+ Math channel» lager `gain · (A op B) + offset` med A − B, A + B, A × B,
  A ÷ B eller bare A, inntil 8. De regnes ut i Studio for hver ny blokk, også i triggede utsnitt
  og åpnede opptak, og sendes aldri til runtimen eller den svarte boksen. ƒ endrer en regnekanal.
  En kanal som mangler, eller en divisjon med null, gir ingen verdi.
- **XY:** én kanal mot de andre synlige analoge, over samplingene i visningen eller mellom markør A
  og B. Den nyeste samplingen er en prikk.
- **FFT:** amplitudespekteret til de synlige analoge kanalene, over samme samplinger:
  - de nyeste 2ⁿ samplingene (inntil 65 536), med Hann-vindu og snittet trukket fra;
  - lineær skala eller dB;
  - toppen per kanal står øverst til høyre;
  - hjulet zoomer, et drag panorerer og dobbeltklikk viser alt.
  - Spekteret regnes bare ut på nytt når samplingene endrer seg.
- **Hendelser:** merker på tidsaksen, W (skrevet), F (forcert), R (frigitt) og ! (overskridelse).
  Holder du pekeren over et merke, ser du hva det var. De kan skjules i menyen.

**I runtimen (v0.28.0):**

- `Scanner::apply` noterer hver skriving, force og frigivelse i begge opptakene (`Recording::note`).
  Hendelsen stemples med den neste samplingen, som er den første som viser virkningen.
- Den første overskridelsen i en sammenhengende rekke stemples med den nyeste samplingen, både med
  én skannetråd og med tråd per task.
- Opptaket beholder inntil 512 hendelser så lenge ringbufferen har samplingen deres:
  - `runtime.scope.read` gir hendelsene i blokken;
  - et utsnitt gir dem som ligger i utsnittet;
  - den svarte boksen lagrer dem i filen.
- **API v1.21:** `ScopeEvent {sample, time_ns, kind, text}` i `ScopeData.events` og
  `BlackBoxRecording.events`, og evnen `scope_events`.

**Testet:**
- Runtime:
  - hendelser hører til riktig sampling;
  - de følger med i blokker, utsnitt og i det den svarte boksen lagrer;
  - mot en kjørende kontroller ligger force og frigivelse på de samplingene som viser dem.
- Adapteren over TLS: en skriving kommer frem som hendelse ved den første samplingen med den nye
  verdien.
- Studio:
  - regnekanaler i strøm og utsnitt, og at de aldri sendes;
  - lagring og åpning med regnekanaler og hendelser, også av svart boks-filer;
  - referanse etter navn, med forskyvning;
  - FFT som finner sinusen på 1 Hz, og mellomlagringen av spekteret;
  - utvalget mellom markørene.
- Forhåndsvisning av y(t), XY og FFT.

## Opplastinger og alarmer som merker (Studio 0.999.138, runtime v0.29.0, API v1.22)

**Opplasting:**
- Et opptak fortsetter gjennom en opplasting når det nye programmet har alle kanalene (sti og type)
  og tasken (navn). Det gjelder både skopets opptak og den svarte boksen. Studio fortsetter å lese
  når et nytt bygg har alle kanalene, og stopper bare når en kanal mangler.
  - Tidsaksen fortsetter: det nye programmets tider legges etter det gamle, med tiden mellom de to
    oppstartene (`Recording.offset_ns`).
  - Opplastingen er en hendelse (U) ved den første samplingen fra det nye programmet. Utgangene og
    merkerne starter fra null, så det ses i kurvene.
  - Mangler noe, ender skopets opptak som før («The program changed»), med U ved den siste
    samplingen.
- Den svarte boksen beholder opptaket når det nye programmet har samme `blackbox.json`. Et utsnitt som
  lagres etter opplastingen, viser da det gamle programmet, opplastingen og det nye. Med et annet
  oppsett starter den på nytt.

**Alarmer fra HMI-gatewayen:**
- Når en alarm går, går tilbake eller kvitteres, sender gatewayen `runtime.scope.note {kind: "alarm",
  text}`, for eksempel «raised: Tank high (TANK.HIGH)» eller «acknowledged by panel A: …». «normal»
  (en kvittert alarm som er borte) sendes ikke.
- Runtimen stempler notisen med den nyeste samplingen i begge opptakene (A). Gatewayen ser alarmen ved
  sin lesing, så merket kommer opptil et leseintervall (standard 250 ms) etter flanken i kurven.
- Notisen sendes bare til en runtime med evnen `scope_notes`. Gatewayens pålogging kan bruke metoden.
  Feil gir ingen melding, siden det bare er et merke.

**I skopet:** U (nytt program, grønn) og A (alarm, rød) ved siden av W, F, R og !.

**API v1.22:** `runtime.scope.note` (`ScopeNote {kind, text}`, bare `alarm`, 1–200 tegn på én linje),
hendelsestypene `upload` og `alarm`, og evnen `scope_notes`.

**Testet:**
- Runtime:
  - et opptak fortsetter når det nye programmet har kanalen og tasken, med sammenhengende tid og U
    ved første sampling;
  - det fortsetter ikke uten kanalen, uten tasken eller med en annen type, og ender da med U;
  - mot en kjørende kontroller: opplasting og alarm i samme opptak, i riktig rekkefølge;
  - den svarte boksen fortsetter med samme oppsett, og et utsnitt etter opplastingen har U med det
    gamle programmet foran. Med et annet oppsett starter den på nytt.
- Adapteren over TLS: en alarmnotis kommer frem som hendelse, og en annen type avvises.
- Studio:
  - opptaket fortsetter ved et bygg med alle kanalene og stopper når en mangler;
  - gatewayen sender raised og acknowledged som notiser, men ikke normal.

## Svart boks ved alarmer (Studio 0.999.139, runtime v0.30.0, API v1.23)

- I oppsettet for den svarte boksen i Studio: **Save when an alarm comes**. Det blir `"on_alarm": true`
  i `blackbox.json` og når PLS-en med neste opplasting. Feltet skrives bare når det er på, så eldre
  runtimer leser fortsatt filer uten det.
- Når en alarm kommer, sender HMI-gatewayen notisen med `raised: true`. Det skjer bare til en runtime
  med evnen `alarm_saves`. Runtimen lagrer da vinduet rundt den nyeste samplingen, med `pre` prosent
  før, som et utsnitt ved triggeren.
- Lagringen heter `alarm` i listen. Årsaken i filen er `alarm: raised: Tank high (TANK.HIGH)`, og
  A-merket står midt i vinduet der alarmen kom.
- Lagringer ved alarmer deler `min_interval_s` med triggeren for å spare flashen. De som kommer for
  tett, telles i `suppressed`. Fylles et vindu allerede, er alarmen med i det.
- En alarm som går tilbake eller kvitteres, gir bare et merke.

**Testet:**
- Runtime mot en kjørende kontroller:
  - en alarm som kom, lagres med alarmen midt i vinduet;
  - en som gikk tilbake, lagres ikke;
  - en ny alarm rett etter telles som undertrykt;
  - uten `on_alarm` blir alarmen bare et merke.
- Klienten: `raised` går over ledningen bare når den er sann.
- Adapteren over TLS: en notis med `raised` tas imot, og evnen meldes.
- Studio:
  - gatewayen merker raised, men ikke acknowledged;
  - oppsettet beholder `on_alarm` og skriver det bare når det er på.

## RMS og frekvens mellom markørene (Studio 0.999.140)

Med begge markørene satt får sidepanelet en del til under markørtabellen, **Between A and B**. Den har
en kort blokk per kanal, også regnekanaler, med par av navn og verdi, så den passer i panelet. Tallene
regnes over samplingene mellom A og B, og rekkefølgen på markørene spiller ingen rolle.

| Verdi | Innhold |
|---|---|
| Mean | Middelet. En BOOL får i stedet TRUE: andelen som er TRUE, i prosent. |
| RMS | Roten av middelkvadratet, middelet tatt med. |
| AC RMS | RMS rundt middelet (standardavviket). En sinus med amplitude A gir A/√2, uansett offset. |
| Min, Max, P-P | De minste og største verdiene, og forskjellen mellom dem. |
| Frequency, Period | Stigende kryssinger av middelet per sekund, fra den første til den siste, og perioden. |

- Frekvensen bruker en hysterese på en tidel av spennet (P-P), så støy på et sakte signal ikke teller
  som kryssinger. Hver kryssing legges mellom sine to samplinger.
- Det trengs minst to stigende kryssinger mellom markørene. Står en markør nøyaktig på en kryssing,
  telles den ikke, så det er best å ha litt mer enn to perioder mellom markørene.
- For en BOOL telles de stigende flankene.
- Manglende verdier hoppes over. TIME vises i ms.
- Tallene regnes ut på nytt bare når samplingene, markørene eller kanalene endres.

**Testet:**
- `scope_math::stats`:
  - en sinus med støy gir middel, RMS, AC RMS og frekvens, og støyen telles ikke;
  - en BOOL gir andel TRUE og flankerate;
  - flate signaler og manglende verdier håndteres.
- I skopet: sinus, sagtann og BOOL mellom markørene, med B før A; tallene beholdes når ingenting
  endres, og en regnekanal tas med.
- Forhåndsvisningen av skopet viser blokkene for alle tre kanalene.

## Egne notater i plottet (Studio 0.999.141)

- Høyreklikk i plottet og velg **Add a note here…**. Notatet settes på samplingen nærmest klikket, og
  teksten skrives i sidepanelet under regnekanalene. Enter eller **OK** lagrer.
- Notatet vises som N med teksten ved siden av, kuttet til 32 tegn. Hele teksten vises når du holder
  over merket. N har tekstfargen, så det skiller seg fra runtimens merker.
- Høyreklikk ved et notat gir også **Change the note…** og **Remove the note**. Runtimens hendelser
  kan ikke endres.
- Teksten blir én linje på høyst 200 tegn. Et tomt notat lagres ikke.
- Notatene ligger blant hendelsene i tidsrekkefølge. De lagres i `.pscope`-filen og kommer tilbake når
  filen åpnes.
- Notatene følger samplingene:
  - under et opptak forsvinner de med samplingene som skyves ut av bufferet;
  - et nytt opptak eller et nytt triggervindu starter uten dem;
  - før Studio 0.999.142 sendes de ikke til PLS-en (se neste del).
- **Show events** skjuler og viser notatene sammen med de andre merkene.

**Testet:** et notat havner på samplingen nærmest klikket og i tidsrekkefølge. Linjeskift og for lang
tekst ryddes, og et notat utenfor en sampling avvises. Endring og fjerning rører ikke runtimens
hendelser, og notatet kommer tilbake fra en lagret fil. Forhåndsvisningen viser merket og redigeringen.

## Notater som når PLS-en (Studio 0.999.142, runtime v0.31.0, API v1.24)

- Et nytt notat på samplinger fra PLS-ens skopopptak sendes også til runtimen:
  `runtime.scope.note {kind: "note", text, recording, time_ns}`, med opptakets nummer og samplingens tid
  slik `runtime.scope.read` ga den. Det gjelder også etter at opptaket er stoppet, til et nytt starter.
- Runtimen setter notatet på samplingen i skopopptaket. Den setter det også i den svarte boksen, på
  samplingen nærmest samme øyeblikk.
  - De to opptakene kan ha ulike tider: den svarte boksen kan ha fortsatt gjennom en opplasting som
    skopopptaket startet etter. Runtimen regner derfor via tiden siden programmet startet
    (`time_ns − offset_ns`).
  - Har bufferet ikke lenger øyeblikket, settes notatet ikke der.
- Et utsnitt som lagres i den svarte boksen etterpå, har notatet med som N. Det gjelder også en lagring
  som venter på delen etter.
- Bare nye notater sendes. Endring og fjerning gjelder bare i Studio, og notater på en åpnet fil eller et
  opptak fra den svarte boksen blir i Studio. Redigeringsfeltet sier hvilket som gjelder.
- Går opptaket tapt, for eksempel fordi et nytt er startet fra en annen Studio, vises «The note did not
  reach the PLC: …». Notatet blir likevel i Studio.
- Uten evnen `user_notes` (runtime før v0.31.0) blir notatet i Studio, som før.
- Notatet kommer ikke tilbake fra runtimen ved neste lesing, fordi samplingen allerede er lest. Derfor
  blir det ingen dobbeltnotater.

**API v1.24:** `ScopeNote.kind` kan også være `note`. `recording` og `time_ns` er valgfrie, men
oppgis sammen. `raised` gjelder bare `alarm`. Evnen heter `user_notes`.

**Testet:**
- Runtime mot en kjørende kontroller: et notat på en sampling i skopopptaket havner der og i den svarte
  boksen ved samme tellerverdi, også når den svarte boksen har gått gjennom en opplasting og tidene
  derfor er forskjellige. Et ukjent opptak avvises, og et øyeblikk før bufferet gir ikke noe notat.
- Klienten: `note` med og uten tid, og avvisning av tid uten opptak og av `raised` på et notat.
- Adapteren over TLS: et notat på en lest sampling kommer tilbake i opptaket.
- Studio:
  - et nytt notat sendes med opptak og tid bare når runtimen har evnen;
  - endring, fjerning og notater på en fil sendes ikke;
  - en feil gir melding uten å stoppe opptaket.

## Hendelsesliste med hopp (Studio 0.999.143)

- Sidepanelet får en sammenleggbar del, **Events (n)**, når opptaket har hendelser. Den er lukket til
  du åpner den.
- Listen viser hendelsene i tidsrekkefølge, med merke, tid og tekst. Hele navnet og teksten vises når
  du holder over en rad.
- Lange lister rulles, og bare radene som vises tegnes, så tusenvis av hendelser går greit.
- Søkefeltet (**Search the events**) filtrerer på tekst, type og navn, uten forskjell på store og
  små bokstaver.
- Et klikk på en rad viser hendelsen midt i plottet:
  - spennet beholdes, og «Follow» slås av;
  - skopet går til y(t);
  - hendelsen tegnes med en hel, tykkere linje til du hopper til en annen.
- **◀** og **▶** hopper til forrige og neste hendelse fra midten av plottet, blant dem som passer søket.

**Testet:** tidsrekkefølge og søk på tekst og type; et klikk sentrerer med samme spenn, stopper
«Follow» og bytter til y(t); forrige og neste fra midten, også med søk, og ingen før den første.

## Alarmer fra Studios egen visu (Studio 0.999.144)

Studios egen visu er forhåndsvisningen **Live** i visu-designeren.

- Forhåndsvisningen følger nå med på alarmene i designets alarmlister med de samme reglene som
  HMI-gatewayen.
  - Alarmlisten viser aktiv, tilbakegått og kvittert, med tidspunkt.
  - **Acknowledge** i listen kvitterer alarmene den viser.
- Når en alarm går, går tilbake eller kvitteres, sender Studio en notis til runtimen
  (`runtime.scope.note {kind: "alarm", text}`).
  - Teksten er den samme som gatewayens, for eksempel «raised: Tank high (TANK.HIGH)» eller
    «acknowledged by Studio: …».
  - Runtimen stempler notisen ved den nyeste samplingen, så den blir A i skopets opptak og i den svarte
    boksen.
  - En alarm som går, sendes med `raised` når runtimen lagrer ved alarmer (v0.30.0). En svart boks med
    `on_alarm` lagrer da vinduet rundt.
- Alarmer som allerede er på når forhåndsvisningen går live, vises, men sendes ikke. Ellers ville de
  blitt sendt på nytt hver gang du slår på «Live», og kunne ha utløst lagringer i den svarte boksen.
- Studio sender ikke når PLS-ens egen HMI-gateway kjører, siden gatewayen sender alarmene selv. Det
  unngår doble merker.
- Notisene sendes over Studios forbindelse når den er ledig, før skopets egne lesinger.
- Alarmene følges bare mens forhåndsvisningen er åpen og live.

**Testet:**
- I designeren:
  - en alarm som er på ved start, vises uten notis;
  - en ny alarm og en som går tilbake, gir notiser i gatewayens form;
  - Acknowledge gir «acknowledged by Studio», og alarmlisten ser statusen.
- I runtime-panelet:
  - ingenting sendes uten forbindelse eller til en runtime uten notiser;
  - `raised` sendes bare når runtimen lagrer ved alarmer;
  - ingenting sendes mens PLS-ens HMI-gateway kjører.

## Filter på type i hendelseslisten (Studio 0.999.145)

- Under søkefeltet i **Events** er det en knapp for hver type opptaket har, med merke og antall, for
  eksempel `W 12`, `F 2`, `A 3` og `N 1`. Knappene står i merkenes rekkefølge.
- Et klikk utelater typen fra listen og fra **◀**/**▶**. Et nytt klikk viser den igjen. En utelatt type
  er grå, og **All** viser alle igjen.
- Typefilteret virker sammen med søket.
- Fra Studio 0.999.146 gjelder typefilteret også plottet (se under). **Show events** skjuler alle.

**Testet:** typene telles i merkenes rekkefølge, og utelatte typer forsvinner fra listen og fra forrige
og neste, også sammen med søket.

## Typefilteret også i plottet (Studio 0.999.146)

- En type du tar ut i **Events**, forsvinner også fra plottet:
  - merkene og linjene tegnes ikke;
  - de vises ikke i teksten når du holder over plottet;
  - et høyreklikk finner ikke notater som er tatt ut.
- **Show events** skjuler fortsatt alle merkene, uansett filter.
- Et klikk på en hendelse i listen viser typen dens igjen. **Add a note here…** viser notatene igjen,
  så det nye notatet synes.
- Filteret lagres ikke i opptaket. Fra Studio 0.999.147 huskes det i prosjektet (se under).

**Testet:** plottet viser de samme hendelsene som listen, ingen med «Show events» av, og et hopp til en
utelatt type viser typen igjen.

## Typefilteret huskes i prosjektet (Studio 0.999.147)

- Typene du har tatt ut, og om **Show events** er av, lagres i prosjektfilen. Hver PLS har sitt eget
  filter:

  ```toml
  [devices.scope]
  hidden_kinds = ["write", "force"]
  hide_events = false
  ```

- Feltet skrives bare når noe avviker fra standard: alle typer vises, og merkene er på.
- Eldre Studio-versjoner hopper over feltet, så prosjektet trenger ingen ny schema-versjon.
- Endrer du filteret, regnes prosjektet som endret, på samme måte som andre innstillinger.
- Søket i hendelseslisten huskes ikke.

**Testet:**
- Visningen gir ingenting for standard, og bare det som avviker ellers.
- Det leses tilbake, og TOML er tomt for standard.
- Prosjektfilen skriver `hidden_kinds` bare når det er satt, og leser den tilbake for PLS-en.

## Regnekanaler med uttrykk (Studio 0.999.148)

- Under **Operation** i regnekanalen finnes nå **expression**. Da skriver du en formel over kanalene
  før den, for eksempel:
  - `(MAIN.SUPPLY - MAIN.RETURN) * MAIN.FLOW * 4.19`
  - `MAIN.SPEED > 50 and not MAIN.FAULT`
- Hva en formel kan inneholde:
  - **Kanaler:** ved sti (`MAIN.A`, `MAIN.ARR[2]`), uansett store og små bokstaver. Andre navn,
    også tidligere regnekanaler, skrives i klammer: `{2 · (MAIN.A − MAIN.B)}`.
    **Insert a channel** setter inn navnet riktig skrevet.
  - **Ellers:** tall (`1.5e3`, `1_000`), `t` (sekunder på tidsaksen), `pi`, `TRUE` og `FALSE`.
  - **Regning:** `+ - * / % ^`. Skopets egne tegn `− × ÷ ·` fungerer også.
  - **Sammenligninger og logikk:** `< <= > >= = <>` gir 1 eller 0, og `and or xor not` (eller
    `&& || !`) kombinerer dem.
  - **Funksjoner:** `abs sqrt exp ln log sin cos tan round floor ceil sign`, `min`/`max` (to
    eller flere), `pow(x, y)`, `clamp(x, lo, hi)` og `if(c, a, b)`.
  - **Funksjoner med minne:** `der(x)` (endring per sekund), `delta(x)`, `prev(x)`, `integ(x)`
    (trapes over sekunder), `lowpass(x, tau)` (første ordens filter, tau i sekunder), `rising(x)`
    og `falling(x)`.
- En sammenligning eller logikk øverst i formelen gir en BOOL-kanal, som tegnes som et spor.
- Manglende verdier:
  - En verdi som mangler, gir ingen verdi.
  - `integ` hopper over hullet og fortsetter summen.
  - `der` regner fra siste verdi før hullet.
- Feil vises mens du skriver, og **OK** er da sperret. En formel som ikke lenger går, for eksempel
  fordi en kanal er fjernet, gir ingen verdier.
- Bytter du fra A op B til **expression**, starter formelen som det du hadde valgt, med gain og offset.
- Minnet følger med fra blokk til blokk mens opptaket går. Resultatet blir det samme som å regne alt
  ut på nytt.
- Uttrykket lagres i `.pscope` (`"op": "expr"`). Eldre Studio-versjoner kan ikke åpne filer med
  uttrykkskanaler.
- Lange navn på BOOL-spor kortes nå inn foran (`…MAIN.RUN`), så slutten synes.

**Testet:**
- Rekkefølge og prioritet, navn i klammer og indekser, funksjoner, sammenligninger og at feil navngis.
- Funksjonene med minne over hull.
- At kanalene vokser med blokkene likt med full utregning.
- BOOL-spor, lagring og åpning, og overgang fra A op B til uttrykk med de samme verdiene.

## Frekvens og RMS over tid (Studio 0.999.149)

- Fire nye funksjoner i uttrykkene regner over et glidende vindu av de siste `s` sekundene:

  | Funksjon | Gir |
  |---|---|
  | `avg(x, s)` | snittet; for en BOOL andelen TRUE |
  | `rms(x, s)` | RMS med snittet |
  | `std(x, s)` | RMS rundt snittet (AC-RMS), som for en sinus med amplitude A gir A/√2 |
  | `freq(x, s)` | stigende krysninger av vinduets snitt per sekund |

- `freq` har 10 % hysterese, så støy teller ikke. Hver krysning plasseres mellom de to samplingene den
  ligger mellom, som i markørstatistikken.
  - Krysningen rett før vinduet tas med, så et vindu på én periode gir likevel et svar.
  - Uten krysning i vinduet blir svaret 0, altså stoppet.
- **Høyreklikk på et kanalnavn i legenden** gir **Mean over time**, **RMS over time**, **AC RMS over
  time** og **Frequency over time**. Valget lager en regnekanal som `rms(MAIN.SPEED, 0.5)`.
  - Vinduet er like bredt som avstanden mellom markørene, eller 1 s uten markører.
  - ƒ endrer vinduet eller formelen.
- Hver funksjon har sitt eget vindu. Summene regnes fra et skift og legges sammen på nytt når et helt
  vindu har gått ut. Dermed mister en stor offset, som 1000 ± 4, ingen presisjon, heller ikke over
  lange opptak.
- En manglende verdi gir ingen verdi og tas ikke med i vinduet.

**Testet:**
- Snitt, RMS og AC-RMS på en sinus med offset 1000.
- Frekvensen med støy, ved skifte fra 2,5 til 5 Hz, på pulser og når pulsene stopper.
- 200 000 samplinger mot fasit.
- Kanalene fra høyreklikket, vinduet fra markørene, og at blokk for blokk gir det samme som full
  utregning.

## Spektrogram (Studio 0.999.150)

- **f(t)** ved siden av y(t), XY og FFT viser spekteret til én analog kanal over tid:
  - tid bortover, frekvens oppover;
  - styrken som farge fra mørk fiolett (svakt) til lys gul (sterkt);
  - en fargeskala i dB til høyre.
- Valgene står under verktøylinjen:
  - **Kanal:** de synlige analoge kanalene. Uten et gyldig valg brukes den første.
  - **Størrelse:** 64 til 4096 samplinger per spekter. Flere gir finere frekvenser, færre finere tider.
  - **Dynamikk:** 40, 60, 80 eller 100 dB under det sterkeste.
  - Linjen viser også Δf og Δt.
- Spektrene har Hann-vindu og overlapper med det halve.
  - Med mange samplinger i visningen spres de, så det blir høyst én per skjermpunkt.
  - Et spekter uten verdier står tomt. Enkelte manglende verdier teller som snittet, som i FFT.
- Tidsaksen er den samme som i y(t). Hjulet zoomer, et drag panorerer og et dobbeltklikk viser alt.
  Markørene A og B tegnes også.
- Pekeren viser tid, frekvens og nivå (dB og amplitude).
- Spekteret regnes ut på nytt bare når samplingene, visningen eller valgene endrer seg.
- Forhåndsvisningene (`ui_preview`) tegner nå også bilder, som spektrogrammet.

**Testet:**
- Et sveip fra 5 til 80 Hz med en fast tone på 60 Hz: sveipet stiger, og tonen er i hver kolonne.
- Et skifte fra 50 til 150 Hz, og at et hull gir tomme spektre.
- Halv overlapp, eller færre kolonner når de spres.
- Valg av kanal (ikke BOOL), at spekteret holdes mens ingenting endres, og fargene.

## Effekt og effektfaktor (Studio 0.999.151)

Effekt og effektfaktor regnes ut i Studio fra kurveformene til en spenning og en strøm. Begge må
være tatt opp i skopet. Det kan være analoge innganger, globale variabler eller felt i en
funksjonsblokk-instans. PLS-programmet endres ikke.

- Fire nye funksjoner i uttrykk, over et glidende vindu på `s` sekunder:

  | Funksjon | Gir |
  |---|---|
  | `power(u, i, s)` | aktiv effekt P, snittet av u·i |
  | `apparent(u, i, s)` | tilsynelatende effekt S = RMS(u) · RMS(i) |
  | `reactive(u, i, s)` | reaktiv effekt √(S² − P²), uten fortegn |
  | `pf(u, i, s)` | effektfaktor P / S, mellom −1 og 1 |

- Effektfaktoren og P blir negative når effekten går motsatt vei.
- Reaktiv effekt tar med overharmoniske. En strøm i fase med spenningen, men med tredje harmoniske,
  gir altså effektfaktor under 1.
- Vinduet bør holde hele perioder, f.eks. 0.2 s ved 50 Hz. Jo flere perioder, jo mindre feil gir en
  ufullstendig periode.
- Kurveformen må samples tett nok, minst rundt 20 ganger per periode, dvs. 1 ms ved 50 Hz. Er
  kanalene allerede RMS-verdier fra en målemodul, gir funksjonene ikke riktig P og effektfaktor, bare
  produktet. Mange målemoduler (f.eks. WAGO 750-494/495) regner ut P, Q, S og effektfaktor selv, og
  da tar du opp de verdiene direkte.
- **Snarvei:** høyreklikk på navnet til spenningskanalen i legenden og velg **Power with current ▸
  kanal**. Da kommer to regnekanaler, `power(...)` og `pf(...)`. Vinduet er spennet mellom
  markørene, eller ett sekund uten markører, som for snitt og RMS over tid.

**Testet:**
- 230 V og 10 A ved 50 Hz med 60° faseforskyvning gir P = 1150 W, S = 2300 VA, Q = 1992 var og
  effektfaktor 0,5. Det er det samme som `avg(u*i)` / (`rms(u)` · `rms(i)`).
- Motsatt retning gir −1. Tredje harmoniske gir 10/√125 og Q = 1150. Likestrøm gir produktet og
  effektfaktor 1, og ingen strøm gir ingen effektfaktor.
- Snarveien gir de to kanalene med vinduet fra markørene, og effektfaktoren holder seg mellom −1 og 1.

## Fortegn på reaktiv effekt og fasevinkel (Studio 0.999.152)

- `reactive(u, i, s)` har nå fortegn. Den er positiv når strømmen ligger etter spenningen
  (induktiv last, f.eks. en motor), og negativ når strømmen ligger foran (kapasitiv last).
- Ny funksjon `phase(u, i, s)` gir fasevinkelen φ mellom spenning og strøm i grader, fra −180 til
  180, positiv induktivt. cos φ er forskyvningsfaktoren, som ikke tar med overharmoniske. `pf`
  tar dem med.
- Slik virker det: sin φ regnes ut som −snitt(u′·i) / (RMS u′ · RMS i). Her er u′ stigningen til
  spenningen mellom to samplinger og i snittet av strømmen over det samme intervallet, så begge
  hører til samme øyeblikk. Ved sinusformet spenning faller overharmoniske i strømmen bort.
- Overharmoniske alene, uten faseforskyvning, gir fasevinkel 0 og positiv reaktiv effekt.
- Hver effektfunksjon bruker seks glidende vinduer.

**Testet:**
- 60° etter gir +60° og +1992 var, 30° foran gir −30° og −1150 var, og motsatt retning gir ±180°.
- Med sampling hver 1 ms (20 per periode) er fasevinkelen fortsatt innenfor 0,2°.
- Tredje harmoniske i fase gir 0°, og likestrøm gir 0° og 0 var.

## Frekvenszoom og logaritmisk akse i spektrogrammet (Studio 0.999.153)

- **Log f** i verktøylinjen gir en logaritmisk frekvensakse. Den starter ved første frekvens i
  spekteret (Δf), og hver dekade merkes med 1, 2 og 5, eller bare 1 når det blir for mange merker.
- **Zoom i frekvens:** Shift + hjul i plottet, eller hjulet over frekvensaksen. Frekvensen under
  pekeren blir stående.
- **Flytt:** et drag opp eller ned flytter frekvensene når du har zoomet. Det stopper ved 0 Hz og
  ved Nyquist-frekvensen. Et drag sideveis flytter tiden som før.
- **Tilbake:** **All frequencies** viser alle frekvensene igjen, og et dobbeltklikk viser hele tiden
  og alle frekvensene.
- Du kan ikke zoome smalere enn to frekvenstrinn.
- Bildet tegnes med én rad per skjermpunkt. Nivået mellom to frekvenstrinn blandes i dB, så en
  log-akse med få trinn nederst blir jevn og ikke trappete.
- Hvilket frekvensområde som vises og log-valget huskes ikke i prosjektet.

**Testet:**
- En zoom rundt 60 Hz holder 60 Hz på samme sted.
- En flytting stopper ved toppen, og en zoom ut til alt fjerner frekvensområdet.
- Det går ikke smalere enn to trinn.
- På log-aksen ligger midten på det geometriske snittet, og dekademerkene er riktige.
- Bildet har én rad per skjermpunkt.
- I forhåndsvisningen fra 20 til 100 Hz på log-akse ligger 60 Hz-tonen fast og sveipet stiger.

## Spektrogram mellom markørene (Studio 0.999.154)

- Når begge markørene er satt, regnes spektrogrammet bare mellom A og B, på samme måte som FFT.
  Uten markører brukes samplingene i visningen som før.
- Spektrene spres over strekningen mellom markørene, med høyst ett per skjermpunkt. Et smalt
  utsnitt får altså tettere spektre enn hele visningen.
- Utenfor A–B er plottet tomt. Tidsaksen, zoom og flytting virker som før.
- Infolinjen og meldingen om for få samplinger sier om samplingene er «between cursors A and B» eller
  «in view».

**Testet:** med markørene på 7 s og 3 s begynner det første spekteret 64 samplinger etter 3 s, og det
siste slutter innen 7 s. Det er høyst ett spekter per skjermpunkt, og sveipet ligger på 28 Hz ved 3 s.

## Effekt per overharmonisk (Studio 0.999.155)

- I FFT-visningen har sidepanelet en ny del, **Harmonic power**. Der velger du en spenning (U) og en
  strøm (I) blant de analoge kanalene.
- Grunnfrekvensen finnes fra spenningens nullgjennomganger. Så brukes de nyeste hele periodene:
  mellom markørene når begge er satt, ellers i visningen.
- For hver overharmoniske n regnes en Fourier-koeffisient nøyaktig på n · f₁. Det gir ikke lekkasje
  mellom overharmoniske slik et FFT-trinn kan gi.
- Tabellen viser n med frekvensen når du holder over, RMS av U og I, fasevinkelen φ (positiv når
  strømmen ligger etter), og aktiv effekt P og reaktiv effekt Q for hver overharmoniske.
- Grunnharmonisk vises alltid. En overharmonisk vises når den er over 0,5 % av grunnharmonisk.
- Summen Σ av P er den aktive effekten over periodene. Nederst står THD for spenning og strøm.
- Den høyeste overharmoniske må ligge minst en halv grunnfrekvens under halve samplingsfrekvensen.
  Ved 1 ms og 50 Hz betyr det til og med 9. overharmoniske. Tabellen går til og med 25.
- Uten to hele perioder, med færre enn 8 samplinger per periode eller med hull i dataene viser
  tabellen en forklaring i stedet for tall.

**Testet:**
- 230 V med 5 % femte harmoniske, og 10 A 30° etter med 3 A tredje og 2 A femte harmoniske, samplet
  hver 1 ms og ikke på hele perioder.
- Det gir 50,00 Hz og 61 perioder. P₁ = 1992 og Q₁ = 1150. Tredje harmoniske gir ingen effekt fordi
  spenningen mangler den, og femte gir 23 W.
- THD U blir 5 % og THD I √13/10. Summen av P er lik snittet av u·i.
- I skopet: 19 perioder i visningen og 5 mellom markørene. Resultatet holdes mens ingenting endres.
  Et hull gir ingen tabell.

## Valgene huskes i prosjektet, og tabellen kan kopieres (Studio 0.999.156)

- Prosjektfilen husker også for hver PLS:
  - log-aksen i spektrogrammet;
  - frekvensområdet som vises;
  - spenningen og strømmen valgt for effekt per overharmonisk.

  ```toml
  [devices.scope]
  spectrogram_log = true
  spectrogram_band = [20.0, 80.0]
  harmonic_u = "MAIN.U_L1"
  harmonic_i = "MAIN.I_L1"
  ```

- Et felt skrives bare når det avviker fra standard, så eldre Studio-versjoner leser filen som før.
- U og I lagres som stier, ikke som plass i listen. Valget står seg altså når kanaler flyttes eller
  legges til. Finnes ikke kanalen i opptaket, ber tabellen deg velge på nytt.
- Et frekvensområde med toppen under bunnen leses som ingen område.
- **Copy table** under tabellen legger alle overharmoniske på utklippstavlen som tabulatorseparert
  tekst, også de under 0,5 %. Tallene har full presisjon. Teksten har overskrift, summer og THD.
  Desimaltegnet er punktum, så et regneark med norsk oppsett kan trenge «Tekst til kolonner» eller
  en import med punktum som desimaltegn.

**Testet:**
- Valgene skrives til TOML og leses tilbake. Et frekvensområde opp ned blir ingen område, og standard
  skriver ingenting.
- Tabellteksten har 13 linjer: overskrift, ni overharmoniske, sum og to THD. Tallene leses tilbake
  til de samme verdiene.
- U og I finnes etter sti. En kanal som mangler, eller en BOOL, gir ingen tabell.

## Trefase effekt (Studio 0.999.157)

- **Three-phase** ved **Harmonic power** i FFT-visningen gir et valg av spenning mot nøytral (U) og
  strøm (I) for hver av L1, L2 og L3.
- Hver fase finner sin egen grunnfrekvens og regnes for seg over hele perioder.
- **Oversikten** har én rad per fase med U og I (RMS med overharmoniske), P, Q, S = U·I og
  effektfaktor. Σ-raden summerer P, Q og S, og effektfaktoren der er ΣP / ΣS.
- **Ubalanse** for U og I er det største avviket fra snittet av de tre, delt på snittet.
- Under oversikten velger du hvilken tabell over overharmoniske som vises: **L1**, **L2**, **L3**
  eller **Σ**, som summerer P og Q per overharmonisk over fasene.
- **Copy table** gir oversikten med summen og deretter overharmoniske for hver fase.
- Q er summen av Q per overharmonisk, med fortegn. Den er ikke det samme som √(S² − P²) fra
  `reactive()`, som også tar med forvrengning mellom overharmoniske.
- Det forutsetter fasespenninger mot nøytral, altså et firetrådsnett. Med bare linjespenninger
  (tretråd uten nøytral) blir effekten per fase feil, selv om summen kan bli riktig i spesielle
  tilfeller.
- Valgene for L2 og L3 og trefasevalget huskes i prosjektet (`three_phase`, `harmonic_u2`,
  `harmonic_i2`, `harmonic_u3`, `harmonic_i3`).
- Mangler et valg, ber delen om en spenning og en strøm for hver fase.

**Testet:**
- Tre faser på 10 Hz, 120° fra hverandre, med strømmer på 10, 8 og 12 A.
- Det gir P og Q per fase som ventet: ΣS = 6900, ubalanse I = 20 %, og 10 Hz i hver fase.
- Summen per overharmonisk stemmer med summen av P. Tabellteksten har riktig oppbygging.
- En fase som mangler, gir ingen sum. Valgene huskes i prosjektet.
- I enfasemodus brukes bare L1.
- Forhåndsvisningen viser at valgene og tabellene får plass i sidepanelet.

## Overharmoniske som søyler (Studio 0.999.158)

- **Harmonics as bars** i FFT-verktøylinjen bytter spekteret ut med søyler for overharmoniske fra
  **Harmonic power**.
- Hver orden har to søyler, spenning og strøm, i fargene til kanalene og i prosent av sin egen
  grunnharmoniske.
- Skalaen følger overharmoniske, med litt luft over den høyeste og minst 1 %. Grunnharmonisk når
  derfor over toppen og er merket «100 %».
- Øverst til høyre står kanalene med THD.
- Når du holder over en søyle, ser du orden, frekvens, U og I i prosent og som verdi, og P og Q.
- I trefase viser søylene fasen som er valgt i tabellen (L1, L2 eller L3), og L1 når Σ er valgt.
- Mangler valg av U og I, eller er det for få perioder, står det en forklaring i plottet.
- Valget huskes i prosjektet (`fft_bars`).

**Testet:**
- 5 % femte harmoniske i spenningen og 30 % tredje i strømmen gir søyler på 5 og 30 %, og skalaen
  går til 34,5 %.
- Bare grunnharmonisk gir 1 %.
- Søylene viser fasen fra tabellen, og L1 for Σ. Valget huskes i prosjektet.
- Forhåndsvisningen er sjekket i mørkt og lyst tema.

## Grenser fra EN 50160 over søylene (Studio 0.999.159)

- **EN 50160** dukker opp i FFT-verktøylinjen når **Harmonics as bars** er på. Det tegner grensen for
  hver overharmoniske i spenningen som en strek over U-søylen, til og med den 25.:

  | Orden | Grense (% av grunnharmonisk) |
  |---|---|
  | 2 | 2 |
  | 3, 7 | 5 |
  | 4 | 1 |
  | 5 | 6 |
  | 9, 19, 23, 25 | 1,5 |
  | 11 | 3,5 |
  | 13 | 3 |
  | 15, 21 | 0,5 |
  | 17 | 2 |
  | 6–24, partall | 0,5 |

- En U-søyle over grensen får rød kant. En linje i plottet sier om alle er innenfor, eller hvilke
  ordener som er over.
- THD for spenningen vises med grensen (≤ 8 %) og blir rød over den.
- Skalaen får plass til grensene. Når du holder over en søyle, ser du grensen for den ordenen.
- **Et øyeblikksbilde, ikke en måling etter standarden.** EN 50160 vurderer 10-minuttersmiddel
  over en uke (95 % av tiden). Skopet viser utsnittet i visningen eller mellom markørene.
- Grensene gjelder bare spenning. Grenser for strøm avhenger av utstyrsklassen og er ikke med ennå.
- Valget huskes i prosjektet (`fft_limits`).

**Testet:**
- Grensene er riktige for 1, 5, 15, 24 og 26.
- 5 % femte harmoniske er innenfor 6 %. Et sett med 6 % sjuende er over 5 %, og bare den markeres.
- Valget huskes i prosjektet. Forhåndsvisningen viser strekene over U-søylene.

## Overharmoniske over tid (Studio 0.999.160)

- To nye funksjoner i uttrykk:
  - `harm(x, n)` gir RMS av den n-te overharmoniske til x. n = 1 er grunnharmonisk.
  - `thd(x)` gir THD til x i prosent, til og med den 40. overharmoniske.
- Begge regnes i blokker på 10 perioder av x, som IEC 61000-4-7 gjør ved 50 Hz, altså 200 ms.
  Verdien holdes til neste blokk er ferdig, og kurven går derfor i trapp.
- Det er ingen verdi før første blokk. Et hull starter blokken på nytt.
- En orden over det samplingen tillater (en halv grunnfrekvens under halve samplingsfrekvensen) gir
  ingen verdi.
- Grunnfrekvensen finnes i hver blokk fra signalets egne nullgjennomganger.
- **Snarvei:** høyreklikk på et kanalnavn i legenden og velg **THD over time**. Det gir regnekanalen
  `thd(kanal)`.
- Med `thd(MAIN.U) > 8` får du en BOOL-kurve som viser når THD for spenningen er over grensen i
  EN 50160.
- Et signal uten perioder, som en likespenning, gir ingen verdi. Sjekken blir sjeldnere jo lenger
  blokken blir, så det koster ikke mer per sampling.

**Testet:**
- 230 V ved 50 Hz med 5 % femte harmoniske, som blir 10 % etter et halvt sekund.
- Det gir ingen verdi før 200 ms, deretter THD 5 % og så 10 %. harm(X, 5) gir 11,5 og så 23, og
  harm(X, 1) gir 230.
- Kurven har ett trinn per blokk.
- Et hull starter blokken på nytt. Den 12. ved 1 ms gir ingen verdi. Snarveien gir `thd(MAIN.SPEED)`.

## Ikoner i skopet (Studio 0.999.161)

- Knappene i skopet har fått egne linjeikoner foran teksten:

  | Ikon | Knapp |
  |---|---|
  | rød prikk | Record |
  | firkant | Stop |
  | pil mot strek | Follow |
  | hjørner | Fit |
  | to akser med ulike merker | Own scales |
  | stiplet strek med flagg | Cursor A og B |
  | bølge | y(t) |
  | ∞-figur | XY |
  | søyler | FFT |
  | rutenett i nyanser | f(t) |
  | mappe | Recording (meny) |
  | sylinder | Black box |
  | vindu med pil | Pop out |
  | stigende flanke | foran Trigger |
  | ƒ | Math channel |
  | fallende søyler | Harmonics as bars og Harmonic power |
  | strek over søyle | EN 50160 |

- Ikonene tegnes i kode som de andre ikonene i Studio (`scope_icons.rs`), uten font eller
  bildefiler. De får samme farge som teksten på knappen, så de følger temaet og markeringen.
- **Own scales**, **Harmonics as bars** og **EN 50160** er nå av/på-knapper i stedet for
  avkrysningsbokser, som Follow og markørene.
- Tegnene i tekstene er borte: «● Record», «■ Stop» og «↗ Pop out» heter nå Record, Stop og Pop out.

**Testet:**
- Alle ikonene tegner innenfor ruten sin, og knappen gir plass til ikon og tekst.
- Forhåndsvisningene er sjekket i mørkt og lyst tema og ved 2,5 × forstørrelse.

## Grupper i verktøylinjen og kanalkort (Studio 0.999.162)

- Verktøylinjen er delt i fem grupper, hver med en liten overskrift:
  - **Acquisition:** Record/Stop, task, «every» og buffer.
  - **Time:** Follow, tidsvindu og Fit.
  - **Cursors:** A og B.
  - **View:** y(t), XY, FFT, f(t) og Own scales.
  - **Recording:** File (menyen for å lagre, åpne og eksportere), Black box og Pop out.
- Menyen som het **Recording**, heter nå **File**, siden gruppen har det navnet.
- En gruppe som ikke får plass på resten av raden, begynner på en ny rad som en helhet. Den blir
  ikke delt midt i. Bredden huskes fra forrige bilde.
- Hver kanal i sidepanelet er nå et kort:
  - en fargestripe til venstre;
  - et øye for å vise eller skjule kanalen (stripen og verdien blir grå når den er skjult);
  - navn og type, og «math channel» for regnekanaler;
  - ƒ for å endre en regnekanal og × for å fjerne kanalen;
  - verdien ved markør A, eller den nyeste, stort i kanalens farge;
  - Min, Max og Mean for det som er i visningen, i tre kolonner. For en BOOL står andelen TRUE
    under Mean.
- Høyremenyen på navnet (snitt, RMS, frekvens, THD og effekt over tid) er som før.

**Testet:**
- En gruppe som ikke får plass, begynner på en ny rad.
- Forhåndsvisningene er sjekket i mørkt og lyst tema: verktøylinjen bryter mellom gruppene, og
  kortene får plass i sidepanelet.

## Tidslinje og infopanel (Studio 0.999.163)

- **Tidslinjen** ligger under plottet i y(t) og f(t) og viser hele opptaket fra første til siste
  sampling:
  - utsnittet i visningen som et felt i aksentfargen;
  - hendelsene som ruter i fargen til typen, og bare de typene filteret viser;
  - markørene A og B, og triggerpunktet (t = 0) som en rød trekant;
  - tidsmerker langs aksen.
- Et klikk på tidslinjen flytter visningen dit med samme bredde, og et drag flytter den. Follow
  slås da av, som ved panorering i plottet.
- Når du holder over en hendelse, ser du tid, type og tekst. Ellers ser du tiden der pekeren er.
- **Om opptaket** ligger øverst i sidepanelet og kan legges sammen. Det viser:
  - status (uvirksom, starter, tar opp, tar opp med trigger, stoppet);
  - filen opptaket ble åpnet fra og når den ble lagret, eller når opptaket startet (Studios
    klokke, UTC);
  - task;
  - samplingsperiode og -rate, regnet ut fra tidsstemplene, så den stemmer også for en åpnet fil;
  - antall samplinger, tapte i antall og prosent, og varighet;
  - trigger (kanal, flanke, nivå) og vinduer, når trigger er brukt;
  - antall hendelser og omtrentlig minnebruk.

**Testet:**
- Et klikk på tidslinjen sentrerer visningen og beholder bredden.
- Infopanelet viser status, 400 samplinger, varighet og 0 tapte. 100 tapte gir 20 %.
- Et lagret og åpnet opptak viser «Stopped», filen, lagringstid i UTC, 5 ms · 200 Hz og 13 kB.
- Forhåndsvisningene er sjekket i mørkt og lyst tema.

## Grenser fra IEC 61000-2-2 og IEC 61000-3-2 (Studio 0.999.164)

- Knappen **EN 50160** er byttet ut med to valg når **Harmonics as bars** er på:
  - **U-grenser:** ingen, EN 50160 eller IEC 61000-2-2.
  - **I-grenser:** ingen, eller IEC 61000-3-2 klasse A, B, C eller D.
- **IEC 61000-2-2** gir kompatibilitetsnivåene i offentlige lavspentnett, til og med den 50.:
  - 2: 2, 3: 5, 4: 1, 5: 6, 6 og 8: 0,5, 7: 5, 9: 1,5, 11: 3,5, 13: 3, 15: 0,4, 21: 0,3 %;
  - odde ordener fra 17 som ikke er multipler av 3: 2,27·17/h − 0,27;
  - odde multipler av 3 fra 27 til 45: 0,2;
  - partall fra 10: 0,25·10/h + 0,25;
  - THD ≤ 8 %.
- **IEC 61000-3-2** gir grenser for strømmen fra ett apparat opp til 16 A per fase:
  - **Klasse A** i ampere, f.eks. 3: 2,30, 5: 1,14, 7: 0,77 og 9: 0,40 A, og 0,15·15/h for odde
    ordener fra 15 og 0,23·8/h for partall fra 8.
  - **Klasse B:** 1,5 × klasse A.
  - **Klasse C (belysning)** i prosent av grunnharmonisk: 2: 2, 3: 30·λ, 5: 10, 7: 7, 9: 5, og 3
    for odde ordener fra 11. λ er effektfaktoren fra tabellen.
  - **Klasse D (PC-er og TV-er opp til 600 W)** i mA per watt: 3: 3,4, 5: 1,9, 7: 1,0, 9: 0,5,
    11: 0,35, og 3,85/h fra 13. P er den aktive effekten fra tabellen, og grensen er aldri høyere
    enn i klasse A.
- **Strømkanalen må være i ampere,** fordi klasse A, B og D er absolutte grenser.
- Grensen for strøm tegnes som en strek over I-søylen, og en søyle over grensen får rød kant. Én
  statuslinje per valg sier om alt er innenfor, eller hvilke ordener som er over.
- Når du holder over en søyle, ser du begge grensene, for strøm også i ampere.
- Tabellen og søylene går nå til og med den 50. overharmoniske, så langt samplingen tillater.
- Prosjektfilen lagrer `voltage_limits` og `current_limits`. Et prosjekt fra 0.999.159–163 med
  `fft_limits = true` åpnes med EN 50160.

**Testet:**
- Grensene i IEC 61000-2-2 er riktige for 5, 15, 17, 20, 25 og 27, og ingen for 1 og 51.
- Klasse A er riktig for 3, 10 og 21, og klasse B for 3.
- Klasse C med λ = 0,9 gir 27 % for den 3. Klasse D gir 0,34 A ved 100 W, men 2,30 A og ikke mer
  ved 1000 W. Uten effekt gir klasse D ingen grense.
- 3 A tredje harmoniske ved 10 A grunnharmonisk er over klasse A.
- Valgene huskes i prosjektet, og gamle prosjekter beholder EN 50160.
- Forhåndsvisningen er sjekket.

## Flimmer etter IEC 61000-4-15 (Studio 0.999.165)

- En flimmermåler for 230 V-lampen, som tar kurveformen til en spenning som inngang:
  1. Spenningen deles på sin egen RMS, et løpende middel over 27,3 s når så mye er tatt opp.
  2. Kvadrering.
  3. Høypass ved 0,05 Hz, Butterworth lavpass av 6. orden ved 35 Hz (42 Hz ved 60 Hz nett), og
     vektfilteret for lampe og øye med standardens konstanter.
  4. Kvadrering og middel over 300 ms. Det gir Pinst.
  5. Pst fra nivåene Pinst overskrider i 0,1 %, 0,7–1,5 %, 2,2–4 %, 6–17 % og 30–80 % av
     tiden, med standardens vekter. Plt = ∛(ΣPst³ / 12).
- Måleren kalibrerer seg selv: den kjører 8,8 Hz sinusmodulasjon på 0,25 % ved den samme
  samplingsraten og skalerer slik at Pinst = 1. Skalaen huskes per samplingstid.
- Tre funksjoner i uttrykk:
  - `pinst(u)` gir øyeblikksverdien. Den har ingen verdi de første 2 sekundene, mens filtrene
    og nivået setter seg.
  - `pst(u)` gir Pst over blokker på 10 minutter, holdt til neste blokk. `pst(u, 60)` gir en
    veiledende verdi over ett minutt.
  - `plt(u)` gir Plt fra de siste 12 Pst, altså etter to timer. `plt(u, s)` bruker blokker på s
    sekunder.
- 50 eller 60 Hz finnes fra de første 0,3 sekundene av signalet.
- Kurveformen må samples minst 8 ganger per periode, altså 2,5 ms ved 50 Hz. Sjeldnere sampling, eller
  et signal uten nettfrekvens, gir ingen verdi. Et hull i dataene starter måleren på nytt.
- **Snarvei:** høyreklikk på spenningskanalen og velg **Flicker over time (Pinst)** eller
  **Flicker severity (Pst, 10 min)**.
- **Bare 230 V-lampen.** Vektfilteret for 120 V-lampen er ikke med.

**Testet:**
- Rektangelendringer fra standardens tabell for Pst = 1 (230 V, 50 Hz) over 10 minutter: 7, 110
  og 1620 endringer i minuttet. Under utviklingen også 1, 2 og 39. Alle ga Pst mellom 0,999 og
  1,029.
- Sinusmodulasjon ved 8,8, 5 og 20 Hz gir Pinst = 1 innenfor 5 %. Dobbel endring gir fire ganger så
  høy Pinst. En jevn spenning gir 0.
- I uttrykk: Pinst ≈ 1 etter 2 s, Pst etter første blokk, ingen Plt før 12 blokker, ingen verdi
  ved 5 ms sampling, og et hull starter måleren på nytt.

## Grenser per kanal (Studio 0.999.166)

- Hver analog kanal kan ha en øvre og en nedre grense. De settes under **Limits** i høyremenyen
  på kanalnavnet: kryss av for **Upper** eller **Lower** og dra verdien. Startverdien er kanalens
  verdi nå.
- Grensene tegnes som stiplede linjer i kanalens farge, med «≤ verdi» eller «≥ verdi» til høyre.
  Skalaen tar dem med, så de alltid synes.
- Kanalkortet viser «Outside the limits … % of the time in view» i rødt, eller «Within the limits».
- Grensene lagres i opptaksfilen (`limits` per kanal, bare når satt).
- Snarveiene gir de vanlige grensene:
  - **THD over time:** ≤ 8 % (EN 50160, IEC 61000-2-2).
  - **Flicker severity (Pst):** ≤ 1.
- For Plt kan du sette grensen selv: 1 etter EN 50160 (nettet) eller 0,65 etter IEC 61000-3-3
  (utstyr).
- **Hvorfor IEC 61000-3-12 og 120 V-lampen venter:** grensene i 3-12 avhenger av
  kortslutningsforholdet Rsce og utstyrstypen, og 120 V-lampen har egne filterkonstanter og et eget
  referansepunkt. Ingen av dem kan sjekkes uten standardens tabeller, og en feil verdi gir feil
  resultat uten at det synes.

**Testet:**
- Over 75 på en sinus fra 0 til 100 er ⅓ av tiden. Med nedre grense 25 i tillegg blir det ⅔.
  Grenser utenfor verdiene gir 0 %.
- Grensene lagres og leses tilbake. En kanal uten grenser skriver ingenting.
- THD over time gir ≤ 8, Pst gir ≤ 1, og RMS gir ingen grense.
- Forhåndsvisningen viser linjen og kortet.

## Trace-objekter (Studio 0.999.192)

Et skopoppsett kan lagres i prosjektet som en *trace*, som Trace-objektet i CODESYS. Den hører til
PLS-en (bare enheter med Procerion-runtimen) og står i treet under enheten, i noden «Traces».

- **Opprett:** «Legg til objekt» → «Trace …», «+ Ny trace …» i treet, eller File → «Lagre oppsettet
  som trace…» i skopet. Dialogen i treet kan starte fra skopets oppsett nå eller fra et tomt oppsett.
- **Innhold** (`scope_trace::Trace`, lagret som `[[devices.traces]]`): navn, task, hver n-te kjøring,
  antall samplinger, visning (tid/XY/FFT/spektrogram), kanalene med regnekanaler, synlighet og
  grenser, triggeren (kanal etter sti, flanke, nivå, før-andel, vindu, enkelt) og visningsvalgene
  (`ScopeView`). Samplingene lagres ikke; de hører hjemme i `.pscope`-filer.
- **Åpne:** klikk i treet eller velg i trace-linjen øverst i skopet. Skopet tømmes og settes opp på
  nytt; kanaler som det siste bygget ikke har, utelates og nevnes i meldingen, men blir stående i
  tracen. Under et opptak kan en annen trace ikke åpnes.
- **Endringer:** tracen endres ikke av seg selv. Når skopets oppsett avviker, viser linjen
  «● endret» med «Lagre i trace» og «Tilbakestill» (henter tracen igjen). Valget «(ingen)» kobler
  skopet fra tracen.
- **Treet:** Åpne, Gi nytt navn …, Dupliser og Slett … (opptak lagret som filer blir værende).

Kode: `scope_trace.rs` (typer, navnesjekk), `Scope::trace`/`apply_trace`/`open_trace`/`new_trace`/
`trace_changed`/`trace_bar` i `scope.rs`, `traces.rs` (tre og dialoger), `RuntimePanel::open_trace`.

## Svart boks lettere å finne, og hjelpesiden SCOPE (Studio 0.999.204)

- Raden «Svart boks (på · ved alarmer / på / av)» under PLS-en i treet (under Traces) åpner skopet med
  panelet for svart boks (`Studio::open_black_box`, `Scope::show_black_box`).
- Alarmkonfigurasjonen viser om svart boks lagrer ved alarmer, med «Åpne svart boks …».
- Norsk menynavn er «Skop» (var «Omfang», som er brukt for variabelomfang i symbolpanelet).
- Hjelpesiden SCOPE (fire språk): opptak, trigger, analyse, hendelser, traces og svart boks.

## Skala, glatting og median i uttrykk (Studio 0.999.205)

Bakgrunn: en CO2-giver på 750-466 over Modbus TCP ga råverdier med trinn på 8 tellinger og
gjentatte korte dykk. Skopet kan nå vise slike kanaler i riktig enhet og glattet, uten at
opptaket endres.

- **Skala** (høyreklikk på kanalnavnet → «Skaler til en enhet»): `scope_filter::Scale {raw_low,
  raw_high, low, high, unit}`, rett linje gjennom to punkter, `inverse` for triggernivået
  (`Scope::raw_level`: PLS-en sammenligner med råverdier). Antall desimaler følger skalaens
  trinn (én rå telling), +1 for snitt/lavpass. Ikke for BOOL og TIME.
- **Glatting** (høyreklikk → «Glatt ut»): `Smoothing {filter: Median | Mean | Lowpass, seconds,
  show_raw}`. Median og snitt er sentrert (trinn kommer på riktig tid; de siste `reach` =
  vindu/2 samplingene regnes på nytt når nye kommer), lavpass er kausal (førsteordens, tidskonstant
  `seconds`). Vinduet regnes fra samplingsperioden, maks `MAX_WINDOW`. Hull forblir hull.
  Råkurven tegnes svakt bak (av/på).
- **Datamodell:** `Channel.values` er det som vises, og alt (plott, markører, statistikk, FFT,
  regnekanaler, CSV) bruker den. `Channel.raw` holder opptaket bare mens kanalen er skalert eller
  glattet (`apply_transform`, `transform_rows`, `fresh_samples`). `.pscope` og traces lagrer
  råverdiene med `scale`/`smoothing` (skip når None).
- **Uttrykk:** `median(x, s)` i regnekanaler (bakoverskuende, så et trinn kommer et halvt vindu
  senere; sortert vindu i `scope_expr::Window.sorted`).

Kode: `scope_filter.rs`, `scope.rs` (`scale_menu`, `smoothing_menu`, `Channel::text`),
`scope_expr.rs`, `scope_trace.rs`. Forhåndsvisning `scope-smoothed` i `ui_preview`.

Studio 0.999.206: menyen åpnes også med innstillingsknappen (glidebryterne) ved × på kanalkortet, ikke bare med høyreklikk på navnet (`channel_menu`, `scope_icons::icon_menu`).

## Auto, overskridelser og nivået i plottet (Studio 0.999.244, runtime v0.61.0, API v1.33)

- `ScopeTrigger.source`: `channel` (standard) eller `overrun`. Med `overrun` lagrer runtimen et
  utsnitt rundt den nyeste samplingen når den opptatte tasken overskrider syklusen sin (første
  overskridelse i en rekke, samme som !-merket; i én-tråds-modus teller skanneløkka). Kanal, flanke og
  nivå brukes ikke. Svart boks tar fortsatt bare kanaltriggere.
- `ScopeTrigger.auto`: har ingenting trigget på ett utsnitt (`window` samplinger) etter at triggeren
  ble klar, lagres et utsnitt likevel, som om det trigget nå. `ScopeData.reason` er `auto` eller
  `overrun` når utsnittet ikke kom av selve kanaltriggeren; Studio viser det i statuslinjen.
- Evnen `scope_auto`; uten den sender Studio ingen av feltene (en eldre runtime ville ignorert dem og
  trigget på kanalen).
- Nivålinjen vises i plottet mens en kanaltrigger settes opp (ikke under opptak) og kan dras;
  verdien rundes til ca. 1/200 av skalaen (1-2-5), og en linje utenfor skalaen venter i kanten.
- Kode: `crates/procerion-runtime/src/scope.rs` (`Recording::overran`, `armed_at`),
  `scan.rs` (`note_overrun`), `crates/studio/src/scope.rs` (`trigger_row`, `level_step`,
  nivålinjen i `plot_time`).

## Egne visninger og analyser fra pakker (Studio 0.999.357)

«Kurver» er skopet som før. Ved siden av står brukerens egne visninger som faner:

- **+ Visning** gir en tom visning, eller en som en installert analyse foreslår.
- En visning har paneler: skopets egne (kanaler over tid, XY, FFT, spektrogram, kanaler og markører,
  hendelser) og analysenes. **+ Panel** legger til. Dra et panel etter navnet for å dele, stable eller
  flytte, dra i kantene, og × tar det bort. **Denne visningen** gir nytt navn, dupliserer og sletter.
- **Kanaler og innstillinger**: kanalen til hver inngang og innstillingene. Kanaler foreslås ut fra
  navnene (`UL1`, `Nett_U_L1`, `IL1` …), én gang per visning og kanalsett.
- Opptaket, markørene og tiden i bildet er felles; en visning har sitt eget tidsvindu. Med A og B
  regner analysen mellom dem, med bare A på øyeblikket ved A, ellers på det nyeste i bildet. Klikk i
  analysens kurver over tid setter A.
- Lagres per PLS i prosjektet (`[[devices.scope_views]]`), og en trace husker visningen den ble lagret i
  (`view.board`). En trace importert fra en mal tar med visningen.

**Kraftanalyse** (`org.procerion.power`) foreslår visningene *Fasorer* og *Effektkvalitet*: fasordiagram,
pluss-, minus- og nullsekvens i egne skalaer, fasestørrelser (grunnharmonisk), sekvenskomponenter,
usymmetri og frekvens, effekt og forvrengning, overharmoniske med grensene fra EN 50160, og kurvene.
Grunnharmonisk tilpasses med minste kvadraters metode over hele perioder, og frekvensen måles.

- Tasken avgjør hva som kan ses: 1 ms gir 20 samplinger per periode ved 50 Hz og overharmoniske til
  omtrent 9. orden. Inngangskortet må være like raskt; mange kort filtrerer bort 50 Hz.
- Med en effektmålemodul velges *Kanalene holder: RMS-verdier*, og RMS-verdiene, eventuelt fasevinklene
  og frekvensen, gis som kanaler.
- Visningen gjelder ett øyeblikk. EN 50160 gjelder snitt på ti minutter over en uke, så dette er en
  pekepinn, ikke en verifisering.
- Uten maskinvare: `examples/st/PowerSignals.st` i en task på 1 ms.

Analysene er egne programmer i pakker; Studio tegner bare det de gir, se
[WRITING-AN-EXTENSION.nb.md](WRITING-AN-EXTENSION.nb.md#en-analyse-for-skopet). Kode: `scope_views.rs`,
`scope_analysis.rs` (prosessen), `scope_panels.rs` (tegningen), `extensions/power`.

### Effekt og energi, og impedans (Studio 0.999.359, pakken 0.2.0)

**Effekt og energi** viser P, Q og S over tid, effekttrekanten, spenninger og cos φ over tid, en tabell
per fase og energi inn og ut.

- P, Q, S og cos φ gjelder grunnharmonisk, så S² = P² + Q² og trekanten lukker seg. *Effekt og
  forvrengning* i visningen *Effektkvalitet* har verdiene med overharmoniske.
- Energien telles fra hver sampling i opptaket, uansett hva som vises, med de overharmoniske
  samplingene holder. Inn eller ut avgjøres per 200 ms. Tapte samplinger meldes som tid som ikke er
  telt, og fylles aldri inn. **Nullstill** begynner på nytt.
- **Tellerne varer så lenge som opptaket og analysen.** De er for en måling; et register som skal
  vare, hører hjemme i PLS-programmet.

**Impedans** viser grunnharmonisk Z = U/I i R/X-planet med banen gjennom tiden som vises, en tabell, og
|Z| og vinkelen over tid. Klikk på banen eller kurvene setter markør A.

- *Impedans for*: hver fase (fase–nøytral, uten kompensasjon for jordreturen) eller mellom faser.
- Hvert punkt regnes over *Perioder per punkt* (1 som standard). Rundt en brå endring blander et punkt
  før og etter, så banen mellom last og feil er vinduets, ikke nettets.
- *Referansesoner* er to firkanter etter rekkeviddene og linjevinkelen i innstillingene. De er noe å
  sammenligne med, ikke karakteristikken til et vern, og ingenting løser ut.
- En strøm under 1 % av den største som vises, gir ingen impedans.
- `Fault` = TRUE i `examples/st/PowerSignals.st` lager en kortslutning å prøve med.

### Nett uten nøytral (Studio 0.999.360, pakken 0.3.0)

For IT- og TT-nett med 230 V mellom fasene: sett *Nett* til *Uten nøytral* og velg spenningene mellom
fasene, 1-2, 2-3 og 3-1.

- To av spenningene og to av strømmene er nok: summen er 0, så den tredje følger av de to andre.
- Effekten regnes fra spenningene mot midtpunktet mellom de tre fasene. Summen av P og Q er riktig
  uansett hvor ujevn lasten er. Verdien per fase er bare en andel av den, for en last mellom to faser
  hører ikke til én av dem.
- Fasorene og spenningstabellene viser spenningene slik de er målt. Nullsekvensen kan ikke ses i
  spenninger mellom faser og vises som «–».
- Impedans mellom faser er den samme som med nøytral. Per fase er den mot midtpunktet.
- Med RMS-verdier fra en modul regnes strømvinklene fra fasespenningen mot midtpunktet, som ligger 30°
  etter spenningen mot neste fase i et balansert nett.
- Når spenning 1 heter noe som `UL1L2` eller `U12` og *Med nøytral* er valgt, sier analysen fra.
- Prøv det med `NoNeutral` = TRUE i `examples/st/PowerSignals.st`, og ta opp `UL1L2`, `UL2L3` og `UL3L1`.

### Gruppert meny og visningsmaler (Studio 0.999.361)

**+ Visning** er en meny i grupper etter fagområde: *Generelt* (tidsserie, FFT og spektrogram, XY, hendelser
og sammenligning), så fagområdene til analysene som er installert (*Prosessregulering*, *Kraftsystemer*) og
brukerens egne maler. Nederst: tom visning og import av en mal.

- **Denne visningen → Lagre som mal …** spør etter navn, fagområde (en gruppe som finnes, eller en ny), ikon og
  beskrivelse. Malen står så i menyen i alle prosjekter.
- Malen har panelene, oppsettet, analysene med innstillinger og navnene på variablene. På en annen PLS finnes en
  variabel igjen etter stien, eller etter navnet når bare én heter det. Resten foreslås ut fra de vanlige navnene
  eller velges under *Kanaler og innstillinger*.
- Malene er `.pscopeview`-filer (JSON) i `Documents/Procerion/Scope views` (eller `PROCERION_SCOPE_VIEWS`).
  **Importer visningsmal …** åpner en visning fra en fil og beholder en kopi der.

### Reguleringsanalyse (Studio 0.999.361, pakken org.procerion.control 0.1.0)

To visninger under *Prosessregulering*. Settpunkt og måling må velges; pådrag, P-, I- og D-delen og
innstillingen (Kp, Ti, Td) er valgfrie.

**PID-analyse** finner sprangene i settpunktet og viser det nyeste, eller det markør A står i: dødtid (til 2 % av
veien), stigetid 10–90 %, topp, oversving, innsvingning innenfor toleransen, avvik til slutt, IAE og pendling.

- *Før og nå* sammenligner med forrige sprang samme vei, også som kurver oppå hverandre. **Behold som før** holder
  ett sprang mens innstillingen endres, også inn i neste opptak. IAE sammenlignes per enhet av spranget over samme
  tid.
- Ta opp Kp, Ti og Td også, så sier hvert sprang hvilken innstilling det ble gjort med. En `TIME` vises i sekunder.
- Det som ikke kan leses ut av opptaket, er «–». En sløyfe som ikke er i ro før neste sprang, har ingen
  innsvingningstid.

**Sløyfekvalitet** trenger ikke sprang: andel av tiden innenfor toleransen, snitt-, RMS- og største avvik, pendling
med periode, og hvor mye pådraget beveger seg, snur og ligger ved en grense. Den passer til lange opptak av vanlig
drift.

- Analysen viser bare tall. Den foreslår ingen innstilling og skriver aldri til PLS-en.
- Uten anlegg: `examples/st/PidLoop.st` i en task på 100 ms. Kp 4 og Ti 20 s svinger inn på ca. 85 s, Kp 8 og Ti 12 s
  på ca. 14 s med 3 % oversving, og Kp 30 og Ti 8 s pendler.
- Feltene i analysen er sjekket mot regnede svar for første- og andreordens systemer, se `extensions/control/src/tests.rs`.

### Ventilasjonsanalyse (Studio 0.999.362, pakken org.procerion.hvac 0.1.0)

To visninger under *VVS og byggautomasjon*. Kanalene er temperatur og relativ fuktighet for uteluft, tilluft, avtrekk,
avkast og luften etter gjenvinneren, de to luftmengdene, effekten til de to viftene og trykkfallet over de to filtrene.
Alle er valgfrie, og et tall som mangler grunnlag, er «–».

**Fuktig luft** tegner punktene i aggregatet og veien mellom dem, som temperatur over vanninnhold (Mollier) eller
vanninnhold over temperatur, med linjer for lik fuktighet og entalpi. Ved siden av står vanninnhold, duggpunkt, entalpi
og våtkuletemperatur, og hva som skjer med luften fra punkt til punkt, med varme og vann når luftmengden er kjent.

- En fuktighet som ikke er målt, følger av punktet før så lenge ingenting kondenserer. Slike tall er merket ≈.
- *Lufttrykk* settes for stedet; 1013,25 hPa gjelder ved havnivå.

**Ventilasjonsaggregat** viser nå og over tid: virkningsgraden til gjenvinneren etter tilluften og etter avkastet, varmen
som er gitt og tatt, varme eller kjøling etter den, SFP (effekten til begge vifter over den største luftmengden),
tilluft mot avtrekk, og filtrene med grense og over luftmengden.

- Enhetene for luftmengde og vifteeffekt, og om luftmengden gjelder luftens egen tilstand eller standardluft
  (1,2 kg/m³), velges under *Kanaler og innstillinger*.
- Uten anlegg: `examples/st/AirHandlingUnit.st` i en task på 1 s. Endre `Efficiency`, `FilterDirt`, `FanSpeed` og
  `OutdoorMean` fra Watch.
- Formlene (Hyland-Wexler for metningstrykket) er sjekket mot tabellverdier, og aggregatet mot en dag regnet for hånd, se
  `extensions/hvac/src`.

### Mange hendelser på en gang (Studio 0.999.362)

- En variabel som skrives minst tjue ganger, og i snitt minst én gang i minuttet, er *gjentatt*. Skrivingene er korte
  streker øverst i plottet og står ikke i hendelseslisten. **Gjentatte n** i listen viser dem igjen, og søket finner dem
  uansett. Hold over en strek for å se hvilken variabel det er.
- Merker som ville stått oppå hverandre, tegnes som ett med antall, for eksempel `W ×9`. Enkelte skrivinger, forcer,
  alarmer og notater beholder den stiplede linjen.
- En `TIME` tegnes i sekunder ved siden av de andre kanalene på den felles aksen (før i nanosekunder, som flatet ut
  alle de andre kurvene).

## Hendelser og sammenligning (Studio 0.999.358)

**+ Visning → Hendelser og sammenligning** legger opptak av samme hendelse på én tidsakse: COMTRADE fra vern og
feilskrivere, lagrede skopopptak og det skopet har nå. Høyst åtte, og de lagres ikke i prosjektet.

- **COMTRADE:** revisjon 1991, 1999 og 2013, `.cfg` med `.dat` eller én `.cff`, ASCII, BINARY, BINARY32 og FLOAT32,
  primærverdier etter omsetningsforholdet i fila.
- **Justering** mot det første opptaket: etter klokkene (UTC når fila oppgir sonen), triggerne, kurveformen (endringen
  siden forrige periode først, så hele kurvene; likheten i %; krever samme faser og minst åtte samplinger per periode)
  eller for hånd.
- **Hendelsesrekkefølgen** samler triggere, digitale endringer, skopets hendelser og øyeblikk der RMS over én periode
  passerer grensene (standard U under 70 %, I over 200 %). Søk, hopp og CSV.
- **Åpne i skopet** viser et vernopptak som skopets eget, så markører, FFT og Kraftanalyse virker på det.
- PLS-ens opptak har ingen klokkeslett, og justeres med trigger, kurveform eller for hånd.

Kode: `comtrade.rs`, `records.rs`, `records_ui.rs`. Ekte filer: `real_records_are_read` (`PROCERION_COMTRADE`).

## Måleinstrumenter (Studio 0.999.371)

**+ Instrument** ved siden av kurvene kobler til et måleinstrument gjennom en utvidelse; målingene er kanaler med navnet
`<instrument>.<kanal>` og enhet. Med bare instrumenter trengs verken runtime eller bygg. Den raskeste kilden
bestemmer samplingene, de andre holder siste verdi. Klokkene stilles mot datamaskinens, og «Om opptaket» viser hvor langt fra
hverandre de kan være. Fra 0.999.372 har pakken også SCPI-instrument og Modbus-måler
(nettverk eller serieport), og «Åpne opptak…» leser CSV-filer fra loggere. Triggeren og svart boks går på PLS-en og trenger dens kanaler. Mer i
[den engelske siden](SCOPE.md#measuring-instruments-0999371).

## Videre (plan)

- **Flere fagområder** som analysepakker: VAV og aktuatorer, prosessidentifikasjon, varmekurve, hydronikk og varmepumpe. Flere av dem trenger mer enn de 16 kanalene et opptak har nå.
- **Klokkeslett på tidsaksen**, for opptak over timer og døgn, og **et anleggsbilde** med levende verdier som panel.
- **Sammenligning, videre:** PLS-ens klokkeslett i opptakene, så de kan justeres etter klokka mot vern, og eksport til
  COMTRADE.
- **Svart boks, videre:** eksport av et opptak fra PLS-en rett til fil, og lagring bare for alarmer
  med en viss alvorlighet.
- **Hendelser, videre:** notater som kan endres også på PLS-en, og alarmer fra `procerion-visu` uten
  gateway.
- **Analyse, videre:** grenser for strøm over 16 A (IEC 61000-3-12) og flimmer for 120 V-lampen.
  Begge venter på standardens tabeller, siden verdiene ikke kan sjekkes uten dem.
