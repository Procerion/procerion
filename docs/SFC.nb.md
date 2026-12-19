# SFC · første editor (Studio 0.999.125)

English: [SFC.md](SFC.md).

Opprett et Program via «Add object» og velg «Sequential Function Chart (SFC)». SFC er tillatt
på alle mål som tar ST, fordi Studio oversetter diagrammet til vanlig ST før bygging, slik som
for Ladder. STruC++ har ikke SFC.

## Modell

- **Trinn** har et navn, kan være initialtrinn (nøyaktig ett), og har aksjoner.
- **Aksjoner** har en kvalifikator og et mål: en BOOL-variabel eller ST-kode.

  | Kvalifikator | Virkning |
  |---|---|
  | N | Mens trinnet er aktivt |
  | S | Settes når trinnet er aktivt, blir stående til en R (bare variabel) |
  | R | Nullstilles når trinnet er aktivt (bare variabel); R vinner over S |
  | P1 | Én gang når trinnet blir aktivt |
  | P0 | Én gang etter at trinnet er blitt inaktivt |
  | L | Mens trinnet er aktivt, høyst tiden |
  | D | Mens trinnet er aktivt, etter tiden |
  | SD | Settes tiden etter at trinnet ble aktivt, også om det er forlatt; til en R (bare variabel) |
  | DS | Settes når trinnet har vært aktivt i tiden; til en R (bare variabel) |
  | SL | Settes når trinnet blir aktivt, nullstilles tiden senere, også om det er forlatt; eller av en R |

  En variabel som drives av N, L, D, P1 eller P0, blir TRUE mens minst én av aksjonene holder.
  En variabel kan ikke både drives og settes/nullstilles (S, R).
- **Overganger** går fra ett eller flere trinn til ett eller flere trinn, med en BOOL-betingelse
  i ST. Fra flere trinn: alle må være aktive (samtidig konvergens). Til flere trinn: alle blir
  aktive (samtidig divergens). Flere overganger fra samme trinn er en alternativ forgreining.
  Den første i listen som slår til, vinner.
- I betingelser og aksjonskode kan du skrive `Trinn.X` (aktiv) og `Trinn.T` (tid aktiv) som i
  CODESYS. Det blir `Trinn_X` og `Trinn_T` i den genererte koden.

## Kjøring hver syklus

1. Trinntid: en TON per trinn (`IN := Trinn_X`), så `Trinn.T` teller mens trinnet er aktivt og
   starter på null når det blir aktivt igjen. Et trinn som går tilbake til seg selv, fortsetter
   å telle.
2. Aksjonene til trinnene kjøres.
3. `Trinn_Xp := Trinn_X` (for P1 og P0).
4. Overgangene vurderes på de aktive trinnene, i prioritert rekkefølge. Deretter deaktiveres
   kildetrinnene og aktiveres måltrinnene.

Generert tilstand i en egen `VAR`-blokk: `Trinn_X`, `Trinn_Xp`, `Trinn_T`, `ProcerionSfcTimer_Trinn`
og `ProcerionSfcFireN`. Navn som begynner med `ProcerionSfc`, er reservert, og
`Trinn_X`/`Trinn_Xp`/`Trinn_T` kan ikke deklareres selv. Tilstanden følger ikke RETAIN. Etter
omstart står diagrammet i initialtrinnet.

SD og SL har egen timer per aksjon (`ProcerionSfcActN_Run`/`_Timer`), så de virker videre etter
at trinnet er forlatt. En R på samme variabel avbryter en ventende SD eller SL.

## Editoren

- **Diagramvisning** (standard, Studio 0.999.127):
  - Trinnene står i rader etter avstand fra initialtrinnet, i overgangenes prioriterte rekkefølge.
    Trinn ingen overgang når, kommer sist.
  - Greiner står side om side. Samtidig divergens og konvergens tegnes med doble linjer. En
    alternativ forgreining får greinene under målene sine, nummerert etter prioritet.
  - Overganger tilbake tegnes som hopp («→ Trinn»).
  - Flere overganger fra samme rad forskyves nedover, så betingelsene ikke kolliderer.
- **Kolonnevisning** (valg ved siden av «Diagram»):
  - Hvert trinn er en boks; initialtrinnet har dobbel ramme.
  - Aksjonene står til høyre for trinnet.
  - Under trinnet står overgangene som går ut fra det, med betingelse og mål («→ Trinn», «‖» for
    flere). Det er hopp som i CODESYS, så diagrammet trenger ingen linjer på kryss og tvers.
- **Verktøylinje:**
  - «+ Trinn» legger til et trinn og en overgang dit fra valgt trinn.
  - «+ Overgang» legger til en overgang fra valgt trinn.
  - Flytt opp/ned endrer rekkefølgen på trinnene eller prioriteten på overgangene.
  - Slett fjerner valgt trinn eller overgang.
- **Egenskapspanelet:**
  - For et trinn: navn, initialtrinn, kommentar og aksjoner (kvalifikator, variabel eller kode,
    tid).
  - For en overgang: betingelse, fra-trinn og til-trinn, og kommentar.
- **Problemer** står over diagrammet og i prosjekttreet. Bygget stopper på det første.
- **Taster** (Studio 0.999.132), når ingen tekstboks har fokus og ingen meny er åpen:

  | Tast | Virkning |
  |---|---|
  | ↓ / ↑ | Langs diagrammet: fra et trinn til overgangen ut, og videre til neste trinn; ↑ tilbake |
  | ← / → | Naboen i samme rad, eller neste alternative grein fra samme trinn |
  | Alt+↑ / Alt+↓ | Flytt det valgte; en overgang bytter prioritet med neste grein fra samme trinn |
  | Delete | Slett valgt trinn eller overgang |
  | Insert | Nytt trinn etter det valgte, med en overgang dit |
  | Enter | Åpne et makrotrinn |
  | Esc | Ut av makrotrinnet, med det valgt (bare inne i en makro) |

  Tastene står også i hjelpeteksten når ingenting er valgt. Pilknappene i verktøylinjen bytter nå
  også prioritet med neste grein fra samme trinn, ikke med neste overgang i listen.
- Et aktivt trinn online har ● foran navnet, ikke bare grønn farge. I lyse tema kan utvalget også
  være grønt.
- **Angre og gjør om** (knapper, Ctrl+Z og Ctrl+Y når ingen tekstboks har fokus). Endringer innen
  et sekund, for eksempel skriving, blir ett steg. Historikken holdes til Studio lukkes.
- **Online:** med «Show online values» på lyser aktive trinn grønt med trinntiden over boksen, i
  begge visninger. Verdiene er `Trinn_X` og `Trinn_T` fra Watch, for den valgte instansen.

## Testet

- `sfc::tests` sjekker oversettelse, problemer, omskriving av `Trinn.X`/`.T` og redigering.
- `the_generated_program_runs_on_the_procerion_runtime` (`--ignored`) bygger et diagram med
  samtidig divergens/konvergens, alternativ forgreining, N, P1, S og R med STruC++ via
  `procerion-runtime build`, og kjører det 100 sykluser.
- `project::tests::an_sfc_program_builds_and_roundtrips` sjekker bygg og lagring/åpning.
- `sfc_ui::tests` gjengir editoren hodeløst.

## Testet i fase 2

- `sfc::tests::stored_timed_qualifiers_run_on_their_own_timers_and_r_cancels_them`.
- Den native kjøringen har nå SL og SD med. `Late` blir satt av SD i ekte kjøring.
- `sfc_ui::tests` dekker rader og greiner, angre og gjør om (samlede endringer), aktive trinn
  online og kolonnevisningen.
- `sfc_ui::svg_preview` (`--ignored`, `PROCERION_SFC_SVG=fil`) skriver editoren som SVG, for å se
  på den uten vindu, for eksempel rasterisert med Edge `--headless --screenshot`.

## PLCopen XML (Studio 0.999.128)

**Eksport:** «Fil → Export PLCopen XML (native SFC)…» med et SFC-program åpent. Filen er TC6 2.01
og har med programmet og kildeavhengighetene, slik som eksporten av FBD og LD.

- Trinn med initialtrinn, kommentar og en aksjonsblokk med aksjonene. Kvalifikator og `duration`
  er med; en variabel blir `reference`, kode blir inline ST.
- Overganger med betingelsen som inline ST og `priority` i rekkefølgen fra Studio.
- Et trinn med flere overganger ut får en `selectionDivergence`. En overgang fra flere trinn får
  en `simultaneousConvergence`, og en overgang til flere trinn får en `simultaneousDivergence`.
  Et trinn med flere overganger inn får en `selectionConvergence`.
- En overgang tilbake til samme eller en tidligere rad blir `jumpStep`, som i diagrammet.
- Posisjonene er grove. Andre verktøy tegner oppsettet på sin måte.

**Import:** «Fil → Import PLCopen XML…» tar nå også en `PROGRAM` med `<SFC>`-kropp. Importen
følger koblingene:

- Kildetrinnene til en overgang finnes bakover gjennom `selectionDivergence` og
  `simultaneousConvergence`.
- Måltrinnene finnes framover gjennom `simultaneousDivergence`, `selectionConvergence` og
  `jumpStep`.
- Prioriteten er `priority`. Uten den går venstre gren foran høyre, slik IEC 61131-3 sier, og
  ellers gjelder rekkefølgen i filen.
- Betingelser kan være inline ST, en navngitt overgang i POU-en (`<transitions>`, ST) eller en
  BOOL-variabel (`reference`), også negert.
- Aksjoner kan være inline ST, en navngitt aksjon i POU-en (`<actions>`, ST), som blir kode, eller
  en BOOL-variabel. `P` blir P1, og uten kvalifikator er det N.
- Følgende avvises med melding og hoppes aldri over:
  - kommentarer, konnektorer og FBD-/LD-elementer i diagrammet;
  - makrotrinn uten innhold (`body`) eller med annet enn SFC inni;
  - betingelser i FBD/LD;
  - IL-kropper;
  - kvalifikatoren DL;
  - indikatorvariabler;
  - negerte trinn;
  - SFC i funksjoner (en `FUNCTION` har ikke minne til diagrammet).
- Diagrammet må kunne bygges, slik at problemlisten er tom, før importen godtas.

**Testet:**
- `plcopen_sfc::tests` dekker rundtur (eksport → import gir samme diagram) og import i stilen
  andre editorer skriver (tomme `formalParameter`, rekkefølge etter posisjon, navngitte
  aksjoner/overganger, `selectionConvergence` før `jumpStep`). De dekker også avvisninger og
  tidsliteraler.
- De eksporterte filene er validert mot `tc6_xml_v201.xsd` med .NET `XmlSchemaSet`, og en
  ødelagt fil blir avvist.
- SFC-programmene i Beremiz' eksempler og tester er importert lokalt, ikke lagt i repoet:
  - `CounterSFC` gir tre trinn, fire overganger og riktig prioritet, venstre før høyre.
  - Trafikklyset avvises, fordi det har kommentarer og FBD-blokker i diagrammet.
- `plcopen_sfc::tests::import_a_file` (`--ignored`, `PROCERION_PLCOPEN_SFC=fil`) prøver en fil
  fra et annet verktøy.

## SFC i funksjonsblokker (Studio 0.999.129)

Velg «Function Block» og «Sequential Function Chart (SFC)» i «Add object». Deklarer grensesnittet
med `VAR_INPUT` og `VAR_OUTPUT`, og lokale variabler med `VAR`.

- Diagrammet blir en `FUNCTION_BLOCK` i ST. Tilstanden er instansminne, så hver instans kjører sitt
  eget diagram fra sitt eget initialtrinn.
- Blokken kalles fra et ST-program, for eksempel `Unit(Start := TRUE);`. Fra Studio 0.999.130 er den
  også en prosjektblokk i FBD, med inngangene og utgangene sine som pinner (etter «Oppdater
  prosjektblokker»). LD har ingen egne funksjonsblokker.
- Bygget tar med alle SFC-funksjonsblokkene til enheten. Stopper ett av diagrammene på et problem,
  stopper bygget med navnet på blokken.
- Med «Show online values» viser editoren trinnene til den instansen som er valgt.
- PLCopen-eksporten og -importen tar `pouType="functionBlock"` med SFC-kropp. Beremiz' `CounterSFC`
  er en funksjonsblokk og kan nå importeres som det. Eksporteres et program som bruker en
  SFC-blokk, kommer blokken med som generert ST. Bare blokken du eksporterer selv, skrives som
  diagram.

**Testet:**
- `sfc::tests::a_chart_builds_as_a_function_block_but_not_as_a_function`.
- `source_bundle::tests::sfc_function_blocks_build_with_the_program_and_a_broken_one_stops_the_build`.
- `plcopen_sfc::tests::a_function_block_chart_exports_and_reimports_as_a_function_block`. Filen er
  validert mot `tc6_xml_v201.xsd`.
- `sfc::tests::two_function_block_instances_run_their_own_charts` (`--ignored`) bygger to
  instanser med STruC++ og kjører dem 100 sykluser på runtimen. Instansen med `Start := TRUE` går
  rundt, den andre blir stående i `Init`.

## Makrotrinn (Studio 0.999.130)

Et makrotrinn har sitt eget diagram inni seg. Kryss av for «Macro step» i egenskapene til et trinn
uten aksjoner. Trinnet får da to trinn inni, `<Navn>Start` og `<Navn>Done`. Åpne makroen med
«Open macro step» eller ved å dobbeltklikke på trinnet. Stien over diagrammet («Chart › Navn») tar
deg tilbake.

- Makroen går inn i initialtrinnet sitt. Overgangene etter makrotrinnet venter på slutt-trinnet,
  som er det ene trinnet inni uten overganger ut.
- `Makro.X` er TRUE mens et av trinnene inni er aktivt. `Makro.T` er tiden makroen har vært aktiv.
- Makrotrinn kan ligge inni makrotrinn.
- Trinnavn er unike i hele diagrammet, også inni makroene. Derfor kan `Trinn.X` skrives hvor som
  helst.
- Et makrotrinn har ingen egne aksjoner, og det kan ikke være initialtrinn. Det er slik i IEC
  61131-3, og PLCopen har heller ikke plass til det.
- Tegnet som en trinnboks med en linje oppe og en nede.
- Ved bygging flates diagrammet ut (`Chart::flatten`). Trinnene inni blir vanlige trinn, og
  `Makro_X` regnes ut som ELLER av dem først i hver syklus.
- PLCopen: `macroStep` med eget `<SFC>` i `<body>`, begge veier.

## Dra og slipp (Studio 0.999.130)

- Dra et trinn i diagramvisningen for å flytte det. Plasseringen lagres som en forskyvning fra
  oppsettet, i et rutenett på 10 px, så resten av oppsettet følger med når diagrammet endres.
- Dra fra håndtaket nede til høyre på et trinn og slipp på et annet trinn for en ny overgang. Den
  blir valgt, så du kan skrive betingelsen.
- «Auto layout» setter flyttede trinn tilbake.
- Flyttingen er med i angre og gjør om, og i posisjonene i PLCopen-eksporten. Importen bruker sitt
  eget oppsett.

**Testet:**
- `sfc::tests::a_macro_step_expands_into_its_steps` og
  `macro_steps_need_one_entry_one_final_step_and_no_actions`.
- `sfc::tests::a_macro_step_runs_on_the_procerion_runtime` (`--ignored`) bygger med STruC++ og kjører
  100 sykluser. Sekvensen går rundt, ett trinn er aktivt om gangen, og `Work_X` følger trinnene
  inni.
- `plcopen_sfc::tests::macro_steps_round_trip_as_macro_steps_with_their_own_chart`, også med nøstet
  makro. Filen er validert mot `tc6_xml_v201.xsd`.
- `sfc_ui::tests::a_macro_step_opens_to_the_steps_inside_it` og
  `steps_are_dragged_on_a_grid_and_a_handle_drags_out_a_transition`, som sender ekte pekerhendelser
  til editoren.
- `user_fb::tests::an_sfc_function_block_is_a_project_block_for_fbd`.

## Tilbakestilling (Studio 0.999.210)

Diagrammet kan ha et BOOL-uttrykk som tilbakestilling (feltet «Reset» i egenskapene når ingenting er
valgt, bare i det øverste diagrammet), som SFCInit i CODESYS. Mens uttrykket er TRUE er bare
initialtrinnet aktivt: de andre trinnene settes FALSE først i syklusen (før makrotrinn og trinntider),
ventende SD/SL stoppes, og ingen overgang slår til (`AND NOT ProcerionSfcReset` på hver). Initialtrinnet
kjører aksjonene sine, også P1 når det blir aktivt igjen, og trinnene som forlates kjører P0. Variabler
satt med S beholder verdien. `Trinn.X` kan brukes i uttrykket. PLCopen har ingen tilbakestilling, så
eksporten avviser et diagram med en.

Lagring: `Step` og `Action` har vanlige verdier før tabellene (`comment`/`offset` før `actions`/`body`,
`time_ms` før `target`). Før 0.999.210 kunne et trinn med både aksjoner og kommentar, eller en tidsatt
aksjon, ikke lagres i prosjektfilen.

Oppsettet: en samtidig konvergens legges under det siste av trinnene sine (før under det første), og et
trinn alene i raden som bare følger ett trinn, står i samme kolonne som det. En gren ved siden av en
parallell gren beholder dermed kolonnen sin.

**Testet:** `sfc::tests::a_reset_puts_the_chart_back_to_its_initial_step`,
`a_chart_with_comments_timed_actions_and_macro_steps_is_saved`, `a_reset_runs_on_the_procerion_runtime`
(`--ignored`), `sfc_ui::tests::a_convergence_goes_below_the_longest_branch`. Malen «Home brewery (SFC)»
(`templates/13-brewing-sfc`, `template_brewing_sfc.rs`) bruker alt dette, og
`the_brew_day_runs_on_the_procerion_runtime` (`--ignored`) brygger gjennom alle trinnene, med Abort og Hold.

## Neste

## SFC-blokker i Ladder (Studio 0.999.211)

Et Ladder-nettverk kan kalle en funksjonsblokk i prosjektet, skrevet i ST eller tegnet i SFC, i tidtakerens
plass (én boks per nettverk: blokk, tidtaker eller teller). `Rung.block` (`ladder_blocks::LdBlock`, Ladder-skjema 13):
`type_name`, `instance` (tom = egen `ProcerionLdState_N<n>_Block` i tilstands-VAR), `power_in` (BOOL-inngang,
tom = EN: kallet ligger i `IF strøm THEN … END_IF`), `power_out` (BOOL-utgang, tom = ENO = strømmen inn),
`inputs` (konstant eller deklarert variabel) og `outputs` (variabel, kopieres etter kallet). Grensesnittet leses
fra blokkens deklarasjoner (`ladder_blocks::parse`, registeret oppdateres i `sync_device_settings`); bygget trenger
det ikke. PLCopen LD (0.999.213): boksen blir en `<block>` med `instanceName` (boks uten instans får `PLCopenLdBlock_<n>` i eksportens deklarasjoner), strømmen på EN eller BOOL-inngangen, verdier som `inVariable`, VAR_IN_OUT under `inOutVariables`, kopierte utganger som `outVariable` uten `executionOrderId`, og spolen leser ENO eller BOOL-utgangen; importen (`plcopen_ld::block_rung`) gjør det samme tilbake. Flere bokser i serie (0.999.214, skjema 14): `Rung.more_blocks` etter `block` (maks `ladder_blocks::MAX_BOXES` = 4, `Rung::boxes()`), hver får strømmen boksen foran gir; generert instans `_Block`, `_Block2` …; i PLCopen kobles neste boks' strømpinne til forrige boks' utgang. Søk, «Rebind variable», prosjektrapporten og Git-sammenligningen tar med boksene (0.999.215), og «Variables…» per nettverk deklarerer pinnenes variabler med pinnens type (0.999.216). En boks med feil tegnes rød med problemene som verktøytips (0.999.217, `ladder_blocks::pin_problems`): variabel av annen type enn pinnen, pinne blokken ikke har lenger, VAR_IN_OUT uten variabel, strømpinne som ikke er BOOL, eller blokk som ikke finnes i prosjektet. Funksjoner (FUNCTION) kan også stå i boksen (0.999.218): ingen instans, alle innganger må ha verdi (eller strømmen på en BOOL-inngang), kallet `R := F(a, b);` med argumentene i deklarasjonsrekkefølge, resultatet i nettverkets egen variabel av resultattypen (`_Block`) og utgangen `OUT` (kopieres, eller driver spolene når resultatet er BOOL). PLCopen LD avviser funksjonsbokser foreløpig. Online (0.999.212) står verdien til hver radvariabel til venstre for boksen og utgangen som driver spolene til høyre (`Document::online_paths` gir Watch instansmedlemmet, `include_online(.., extra)`). Native test
`ladder::tests::function_blocks_in_ladder_run_on_the_procerion_runtime` (`--ignored`).

## Neste

- Ingen planlagte SFC-steg. Mulig: navngitte aksjoner som deles mellom trinn.
