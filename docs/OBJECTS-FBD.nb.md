# Objekter, språk og målprofiler

English: [OBJECTS-FBD.md](OBJECTS-FBD.md).

FBD har nå palett til høyre, egenskapsfane og sorterbare networks. Se
[Toolbox og networks](NETWORKS-TOOLBOX.md) for oppdatert betjening og filformat.

Høyreklikk **Applikasjon → Legg til objekt / Add Object → POU**. Samme valg
finnes under Prosjekt og direkte under applikasjonen. Velg navn, POU-type og
implementasjonsspråk. Navn må være unike innenfor samme enhet, uten hensyn til
store/små bokstaver. `Main` er reservert. Nye objekter har egne dokumentfaner,
tekstbuffere og FBD-diagrammer per enhet. Den opprinnelige Main-demoen er fortsatt
felles; komplett prosjektmodell og prosjektlagring er ikke implementert.

## Hva første versjon kan gjøre

- ST: Program, Function block og Function med valg av returtype.
- GVL og DUT: egne ST-maler og teksteditorer, uten semantisk kobling til andre POUs.
- FBD: Program med BOOL-inngang/-utgang, AND, OR og NOT. Flytt blokker i toppfeltet,
  klikk utgangsport og deretter inngangsport for å koble. Høyreklikk inngangen for
  å fjerne koblingen. Velg en blokk for navn, inngangsverdi og sletting.
- Lokal, valgfri BOOL-forhåndsvisning viser signalverdier. Ukoblede innganger er
  FALSE. Tilbakekobling, flere drivere, feil porter og manglende blokker avvises.
- «Lagre diagram» og «Åpne diagram» bruker versjonert TOML med stabile blokk-ID-er,
  posisjoner, verdier og eksplisitte koblinger. Import valideres før gjeldende
  diagram erstattes; maks. 2 MiB, 512 blokker og 1024 koblinger.

Variabeldeklarasjonene i FBD-visningen er foreløpig uavhengige av diagrammets
BOOL-blokker. Diagramfilen lagrer **bare diagrammet**, ikke POU-navn, type,
deklarasjoner eller hele prosjektet. Full prosjektlagring mangler fortsatt.
FBD har foreløpig ikke undo/redo, IEC-kompilering, generelle funksjonsblokker,
timer-/tellerblokker, task-kjøring, PLC-debugging eller PLCopen XML-import/eksport.
TOML-formatet er Procerions eget og er ikke en CODESYS-fil.

LD, SFC, CFC og øvrige viste objekteditorer er planlagt og derfor grået ut.
FBD for Function block og Function er også deaktivert i denne første versjonen.

## Deklarative capabilities

Hver `[[devices]]` i runtime-pakkens `package.toml` kan ha:

```toml
[devices.editor]
languages = ["st", "fbd"]
objects = ["pou", "gvl", "dut"]
fbd_blocks = ["input", "and", "or", "not", "output"]
development_only = true
```

IDE-en bruker snittet av **implementerte editorfunksjoner** og **modellens
erklærte støtte**. Manglende capabilities betyr ingen tillatelser; navn som
«SAIA», «EAGLE» eller «OpenPLC» gir aldri støtte automatisk. Menyvalg/språk/blokker
uten støtte blir deaktivert med forklaring. Opprettelse kontrolleres også i
modellaget. Eksisterende dokumenter uten kompatibel profil vises skrivebeskyttet.
Ingen SAIA-/EAGLE-modell er erklært kjørbar eller støttet av denne endringen.

API-testserverens profil og det enhetsløse, lokale arbeidsområdet er merket som
utviklingsprofiler og åpner alle editorfunksjonene som er implementert ovenfor.
OpenPLC v4-profilen har foreløpig ST/POU-redigering. Dette bekrefter ikke at den
kan kompilere eller kjøre disse objektene. Adapterens runtime-operasjoner har
fortsatt egne kontroller. Et manifest kan ikke aktivere compiler, deploy eller
debugging som ikke finnes. API-testserveren utfører ingen ST/FBD/PLC-kode.

For nye profiler må faktisk modell, firmware, biblioteker og verifiserte funksjoner
ligge til grunn. Utvid blokkskjema og bibliotekmetadata når typer og generelle
funksjonsblokker implementeres; BOOL-blokklisten er første avgrensede versjon.

## Verifisering

Automatiske tester dekker avvisning av ukjente profiler, forskjell mellom
OpenPLC- og testprofil, unike navn per enhet, diagramlagring/gjenåpning,
topologisk BOOL-evaluering, ulovlige koblinger, sykler og sletting av blokker.
GUI-et har også en rendertest for FBD og objektdialogen.

Start med `--show-fbd` for et lokalt demonstrasjonsdiagram. Det oppretter ingen
runtime-tilkobling. `--preview-capture <absolutt PNG-sti>` kan brukes sammen med
dette for et bilde av programmets eget vindu.


### GUI v0.289.0 – FBD-feil i samme Messages-panel som Ladder

FBDs lokale kontroller for manglende inngangskoblinger, variabelbindinger,
flere skrivere, Execute og støttede timer-/tellerverdier vises nå i Messages.
Kilder viser objekt, nettverk og blokk. Klikk velger blokken, åpner Properties
og ruller til den med eksisterende navigasjon basert på stabile ID-er.
Deklarasjonsfeil åpner riktig linje i deklarasjonseditoren. Struktur- og
genereringsfeil uten entydig blokkmål peker til diagrammet.

Den gamle kontrollisten og strukturfeilen over FBD-diagrammet er fjernet;
felles Error-antall inkluderer både LD og FBD på aktiv enhet. Kontroller
bufres til diagram eller deklarasjoner endres. Utdaterte rader avvises ved
kildeendring. Blokkfeil fra deaktiverte nettverk tas ikke med; et diagram
uten aktive blokker kan fortsatt ha en generell genereringsfeil. Lokale
kontroller erstatter ikke kompilatorens kontroll.


### GUI v0.300.0 – prosjekt-FB med flere utganger og REAL-porter

Prosjektblokker skrevet i ST kan nå ha 1–16 VAR_OUTPUT-porter og opptil 16 VAR_INPUT-porter. BOOL, INT, DINT og REAL støttes i grensesnittet. Hver utgang tegnes med eget navn og kan kobles uavhengig; ledninger lagrer valgt kildeport, og kodegenereringen kaller hver FB-instans én gang per scan og leser utgangene separat. IN/OUT-blokker kan velges som DINT/REAL for typede variablebindinger; eksisterende aritmetikk og konvertering er fortsatt begrenset til de tidligere støttede typene. Numerisk kjøring kontrolleres med compiler/runtime, ikke lokal BOOL-forhåndsvisning.

Eldre diagrammer uten kildeport bruker fortsatt utgang 0. Utvidede grensesnitt og ledninger bevares ved lagring, kopiering og Undo. Eksplisitt tilbakekobling og innsetting/fjerning av NOT beholder valgt kildeport. Oppdater paletten med Refresh project blocks; eksisterende instanser med endret ST-grensesnitt må fortsatt opprettes på nytt. VAR_IN_OUT og sammensatte porttyper gjenstår. FB_PumpControl med Enable:BOOL, Pressure/Setpoint:REAL og PumpRunning/Alarm:BOOL er analysert og bygget med installert STruC++ uten runtime-opplasting.


### GUI v0.301.0 – oppdater eksisterende prosjekt-FB

Etter Refresh project blocks kan en plassert prosjekt-FB oppdateres fra blokkegenskapenes Update interface-knapp. Forhåndsvisningen viser nytt grensesnitt, antall bevarte koblinger og hvilke koblinger som vil fjernes. Innganger og utganger matches etter navn (uten hensyn til store/små bokstaver) og eksakt datatype, slik at endret portrekkefølge bevarer signalene. Endrede/fjernede porter kobles fra fremfor å bli rettet mot en annen port. Blokk-ID, navn, posisjon og øvrige blokker beholdes. Nye eller frakoblede innganger må kobles før bygging. Ett Undo gjenoppretter gammelt grensesnitt og koblinger. Apply er blokkert ved skrivebeskyttelse, endret diagram eller utdatert analysert grensesnitt. Endringer anvendes kun på den valgte instansen etter gjennomgått forhåndsvisning.


### GUI v0.303.0 – REAL- og DINT-konstanter i FBD

Ubundne IN-blokker av typen REAL og DINT har egne tallfelt i egenskapene. REAL støtter desimalpunkt, negative verdier og eksponentnotasjon; DINT dekker -2147483648 til 2147483647. Ugyldige, ikke-endelige og for store/små tall avvises før kompilering med klikkbar melding på riktig blokk. REAL normaliseres til 32-bit flyttall i den genererte koden. En tom verdi bruker tidligere standardverdi, og eldre INT-diagrammer beholder format og verdier. Konstanter bevares ved lagring/åpning. Variabelbinding overstyrer en lagret konstant, slik at gamle konstantutkast ikke blokkerer bundne signaler. Negativ REAL, eksponentnotasjon og begge DINT-grensene er bygget med installert compiler uten runtime-opplasting. Dette utvider konstanter og I/O, ikke REAL/DINT-aritmetikk eller lokal numerisk simulering.


### GUI v0.304.0 – REAL-regning og sammenligninger i FBD

ADD, SUB, MUL, DIV og EQ/NE/LT/LE/GT/GE kan nå velges som REAL i blokkegenskapene når blokken er frakoblet. Blokkoverskriften viser REAL; alle numeriske innganger krever samme type, og sammenligninger gir fortsatt BOOL. ADD/MUL beholder støtte for 2–16 innganger. REAL-DIV tester nevneren før divisjonen og returnerer 0.0 ved null; INT beholder sin eksisterende null-/INT_MIN-beskyttelse. Det skjer ingen implisitt blanding med INT eller DINT. En kjede med REAL-konstanter, alle fire regneoperasjoner og sammenligning er kompilert med installert compiler, uten runtime-opplasting. Tester dekker porttyper, lagring, signaltypevalg og generert divisjonskontroll. REAL-overflow/metning og lokal numerisk simulering er ikke utvidet i denne endringen; DINT-aritmetikk og flere konverteringer gjenstår.


### GUI v0.305.0 – INT/REAL-konvertering i FBD

Konverteringsdialogens søkbare typevalg inkluderer REAL og støtter INT_TO_REAL og REAL_TO_INT i tillegg til BOOL/INT. INT til REAL er eksakt for hele INT-området. REAL til INT bruker den installerte STruC++-compilerens avrunding til nærmeste heltall, med halve verdier bort fra null. En eksplisitt kontroll krever -32768.5 < IN < 32767.5 før konvertering; verdier som avrundes utenfor INT-området, NaN og uendelig gir 0. Dialogen forklarer regelen. Blokkene har I→R/R→I-symboler, korrekte porttyper og samme plasseringsforhåndsvisning som øvrige konverteringer. Målprofilen må erklære støtte; OpenPLC-profilene og utviklingsprofilen er oppdatert. Tester dekker plassering, porttyper, lagring og generert grensekontroll. Begge konverteringer er kompilert lokalt med installert compiler uten runtime-opplasting; dette er ikke en ny LAB-verifisering. DINT-konverteringer og BOOL/REAL direkte gjenstår.


### GUI v0.306.0 – INT/DINT-konverteringer

Konverteringsdialogen inkluderer DINT og støtter INT_TO_DINT og DINT_TO_INT. Utvidelse fra INT til DINT er eksakt. Innsnevring beholder verdier i det inklusive INT-området -32768 til 32767 og gir 0 utenfor området; kontrollen genereres før DINT_TO_INT-kallet. Blokkene har I→D/D→I-symboler, eksplisitte porttyper og samme plasseringsforhåndsvisning. Felles portmetadata brukes for konverteringssymboler, utgangstype og kildeport ved plassering. Utviklingsprofilen og OpenPLC-kapasitetene er oppdatert. Tester dekker alle seks støttede konverteringspar ved plassering, lagring og generert grensekontroll. Begge nye konverteringer er kompilert med installert compiler uten runtime-opplasting. Direkte DINT/REAL- og BOOL/DINT-konverteringer gjenstår.


GUI v0.307.0: FBD Conversion supports DINT ↔ REAL. REAL to DINT checks the binary32 range before conversion and returns 0 for out-of-range or non-finite values. The dialog explains rounding and possible precision loss for large DINT values.


GUI v0.308.0: FBD comparisons EQ, NE, LT, LE, GT and GE support DINT inputs directly. The type selector offers DINT for comparisons, blocks display their DINT type, and mixed input types are rejected. DINT arithmetic remains a separate development step.


GUI v0.309.0: DIV supports DINT with integer truncation toward zero. Generated code checks division by zero and DINT_MIN / -1 before evaluation; either case returns 0. Properties explain the rule and block replacement rejects unsupported signal types. DINT ADD/SUB/MUL remain pending.


GUI v0.310.0: ADD and SUB support DINT. Operands are widened to LINT before calculation; the result is checked against the DINT range before narrowing, and overflow returns 0. ADD supports 2–16 inputs. Properties explain the policy. DINT MUL remains pending.


GUI v0.311.0: MUL supports DINT with 2–16 inputs. Inputs are multiplied from IN1 onward using LINT intermediates, with DINT range checks before each further multiplication and before narrowing. Any intermediate or final overflow makes the output 0. Properties explain this order-dependent overflow policy. ADD/SUB/MUL/DIV now all support DINT; runtime hardware verification remains pending.


GUI v0.312.0: FBD MIN/MAX select the lowest/highest of 2–16 inputs for INT, DINT and REAL. All inputs require the same type. Sequential comparisons retain the earlier input on equality; REAL NaN on IN1 is retained, later NaN inputs are ignored, and infinities compare normally. Properties document this behavior. OpenPLC and offline profiles declare both blocks.


GUI v0.313.0: FBD LIMIT supports INT, DINT and REAL with named MN/IN/MX inputs. It clamps IN between MN and MX; reversed bounds return 0. For REAL, NaN bounds return 0, NaN IN is retained, and infinities compare normally. Properties explain the policy. All three inputs require connections of the same type.


GUI v0.314.0: FBD SEL selects IN0 when BOOL guard G is FALSE and IN1 when TRUE. Data inputs and OUT support BOOL, INT, DINT and REAL with strict matching types. Properties explain the guard and type choice; BOOL selection supports local preview. All three inputs require connections.


GUI v0.315.0: FBD MUX selects among 2–16 data inputs using zero-based INT selector K. Data inputs IN0…IN15 and OUT support BOOL, INT, DINT and REAL with strict matching types. Invalid K returns 0/FALSE. Input count excludes K; local preview is disabled because the selector is numeric. Port labels share block metadata across canvas, missing-input list and wire details.


GUI v0.316.0: FBD MOD supports INT and DINT integer remainders. Generated code checks zero divisors and signed minimum MOD -1 before evaluation; either case returns 0. Type selection excludes REAL, arithmetic block replacement checks type support, and properties explain the policy.


GUI v0.317.0: FBD ABS supports INT, DINT and REAL with one IN port and matching OUT type. INT_MIN and DINT_MIN return 0, checked before ABS to prevent integer overflow. REAL uses the compiler ABS operator. Properties explain the integer policy; BOOL and mixed-type connections are rejected.


GUI v0.318.0: FBD SQRT supports REAL with one IN and matching OUT. Negative inputs return 0.0, checked before SQRT evaluation. Placement defaults to REAL and the type selector excludes integer/BOOL types; explicit conversion is required. Properties document the domain policy.


GUI v0.319.0: Missing FBD connections now report the actual input name and expected type (for example MUX K (INT), SEL G (BOOL), or LIMIT MN (REAL)). Live Messages and build validation share this wording; each missing input remains a separate clickable finding on its block. The message template supports English, Norwegian, German and French.
