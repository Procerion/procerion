# Numeriske FBD-signaler · GUI v0.210.0

English: [FBD-NUMERISKE-SIGNALER.md](FBD-NUMERISKE-SIGNALER.md).

Første støttede numeriske porttype er INT, et signert 16-bits heltall.
Området er -32768 til 32767. ADD og MUL støtter 2–16 INT-innganger. SUB bruker to innganger.
EQ, NE, LT, LE, GT og GE sammenligner INT og gir BOOL. DINT, REAL, øvrige
regneoperasjoner og konverteringsblokker er fortsatt planlagt.

## Prøv eksemplet

Opprett eller åpne et FBD-program. Bruk FBD-editorens Open diagram og velg
`examples/fbd/int-signal.toml`. Diagrammet har en INT-konstant med verdi 42
koblet til en INT-utgang, uten fysisk I/O. Bygg programmet for å kontrollere
generert ST. Opplasting til runtime er en separat brukerhandling.

## Opprett selv

1. Legg inn vanlige IN- og OUT-blokker fra paletten.
2. Velg en frakoblet blokk og åpne egenskapene. Sett Signal type til INT.
3. Angi heltallsverdien på IN-blokken, og sett også OUT-blokken til INT.
4. Koble blokkene. Like typer kreves; BOOL/INT krever en fremtidig eksplisitt
   konverteringsblokk. Invertering er bare tillatt for BOOL.

Signaltype kan bare endres når blokken er frakoblet. Endringen inngår i
FBD-historikken og kan angres. Ved typebytte fjernes eksisterende variabelbinding.

For variabelbinding kan deklarasjonsfeltet for eksempel inneholde:

```iecst
VAR
    Result : INT;
END_VAR
```

Velg deretter Result i INT OUT-blokkens variabelliste. VAR_EXTERNAL med INT
støttes også, forutsatt at variabelen finnes i applikasjonens globale deklarasjoner.
Listen filtreres på porttype. Hver variabel kan bare ha én OUT-skriver i diagrammet.

Eksplisitt tilbakekobling mellom INT-porter bruker verdien fra forrige scan,
med startverdi 0. Lokal BOOL-forhåndsvisning deaktiveres ved numeriske signaler;
bruk runtime Watch for faktiske kjøreverdier.

## Lagring og verifikasjon

Type og INT-konstant lagres i blokkens `signal_type` og `int_value`. Gamle
BOOL-diagrammer leses med BOOL som standard, og standardfeltene utelates ved
lagring. Eldre GUI-versjoner kan avvise diagrammer som bruker de nye feltene.

Tester dekker lagring/gjenlesing, typefeil, invertering, binding, ST-generering
og valg/angre i egenskapspanelet. En separat integrasjonstest bygger et INT-FBD
med lokal kompilator og kontrollerer INT-typen i debugkartet. Dette er ikke
bekreftelse på kjøring eller scan-timing på fysisk PLS.

## ADD

Åpne `examples/fbd/int-add.toml` for 20 + 22 → ADD → INT OUT.
Blokken finnes under Math operators i paletten, bruker INT på alle porter
og viser et plussymbol. Antall innganger kan settes til 2–16 i egenskapene.
Alle innganger må kobles før bygg; hver kobling krever samme type.

Eksemplet er bygget med installert compiler, og generert kode er kjørt lokalt
med `scripts/int-add-native-harness.cpp`. Resultatet var 42 i tre manuelle scans.
Det er ikke en runtime-, sanntids- eller fysisk I/O-test. Overflow/underflow er
ikke spesifisert som en ferdig støttet funksjon; hold testverdier og mellomresultater
innenfor INT-området. Automatisk overflow-diagnostikk gjenstår.

Den avgrensede compilerintegrasjonstesten kjøres med PROCERION_TEST_ROOT satt
til repo-roten og Cargo-testfilteret
`fbd_compile::tests::real_compiler_builds_int_add_example -- --ignored --exact --nocapture`.
Testen skriver INT_ADD_PACKAGE med ZIP-stien. For separat kjøretest kan pakken
pakkes ut til en tom testmappe og kjøres gjennom `scripts/run-native-check.mjs`
med testmappen, `scripts/int-add-native-harness.cpp` og PROCERION_CXX satt til en
lokalt installert C++17-kompilator. Hjelperen bygger og kjører bare lokal kode.

## SUB og MUL

SUB beregner IN1 − IN2; rekkefølgen er viktig. MUL multipliserer 2–16 innganger.
Alle porter er INT. Regneblokkene kan byttes til hverandre i egenskapene; ved
bytte til SUB fjernes koblinger til innganger utover de to første, som ved andre
portreduksjoner. Endringen kan angres.

Åpne `examples/fbd/int-math.toml` for (20 + 22 − 2) × 3 → 120. Dette eksemplet
er kompilert og den genererte koden er kjørt lokalt i tre manuelle scans med
`scripts/int-math-native-harness.cpp`, med 120 som resultat hver gang. Ingen
PLS, nettverk, fysisk I/O eller sanntidsplanlegger inngår i testen. Samme
INT-område og begrensning rundt overflow gjelder som for ADD.

## INT-sammenligninger med BOOL-resultat

Comparisons i paletten inneholder EQ (=), NE (<>), LT (<), LE (<=), GT (>) og
GE (>=). Hver blokk har IN1 og IN2 av type INT og OUT av type BOOL. Resultatet
kan kobles direkte til BOOL OUT eller en logisk operator; kobling til INT OUT
avvises. Inngangenes rekkefølge er viktig for LT/LE/GT/GE.

`examples/fbd/int-compare.toml` viser alle seks. Eksemplet er compilerverifisert,
og generert kode er kjørt lokalt med (20,22), (22,22), (-5,-2) og
(32767,-32768). Alle seks resultatene ble kontrollert i hvert tilfelle gjennom
`scripts/int-compare-native-harness.cpp`. Dette er ingen PLS-/sanntidstest.

Compilerintegrasjonstesten heter
`fbd_compile::tests::real_compiler_builds_int_comparison_example` og skriver
INT_COMPARE_PACKAGE. Den separate kjøretesten bruker samme pakkeutpakking og
native-hjelper som regneeksemplene.

## Eksplisitt konvertering mellom BOOL og INT

Conversions i paletten har BOOL_TO_INT og INT_TO_BOOL. BOOL_TO_INT tar én BOOL
og gir INT 0 eller 1. INT_TO_BOOL tar én INT og gir FALSE for 0, TRUE for alle
andre verdier. Dette er den dokumenterte oppførselen for Procerions blokker;
verdien 2 blir altså TRUE, og et negativt tall blir også TRUE.

Åpne `examples/fbd/int-bool-conversion.toml` for INT → BOOL → INT. I eksemplet
blir -2 først TRUE og deretter 1. Ingen automatisk konvertering settes inn på
vanlige ledninger. Blokkene har faste porttyper og én inngang.

Compilerintegrasjonstesten heter
`fbd_compile::tests::real_compiler_builds_bool_int_conversions`; separat lokal
kjøretest bruker `scripts/int-bool-native-harness.cpp`. BOOL-forhåndsvisningen
er deaktivert også når BOOL_TO_INT er eneste numeriske blokk.
