# FBD-variabler og angre/gjør om · GUI v0.164.0

English: [FBD-VARIABLER-OG-ANGRE.md](FBD-VARIABLER-OG-ANGRE.md).

Deklarasjonsfeltet er nå koblet til FBD-byggingen. Feltet støtter en eller flere VAR- og VAR_EXTERNAL-seksjoner og binding av BOOL IN/OUT til deklarerte BOOL-variabler. Øvrige lokale datatyper kan deklareres, men er ikke tilgjengelige i BOOL-listen. Compiler kontrollerer ST-syntaks og typer ved bygging.

## Bruk

Åpne Variable declarations · BOOL bindings og skriv for eksempel:

```iecst
VAR
    Enable : BOOL := TRUE;
    Lamp : BOOL;
END_VAR
```

Velg BOOL IN-blokken, åpne Properties i paletten og velg Enable i BOOL variable-listen. Velg Lamp på BOOL OUT. Diagrammet viser variabelnavnet under blokken. Internal signal fjerner bindingen og bruker den eksisterende interne verdien.

En bundet inngang leser variabelen når blokken beregnes. En bundet utgang skriver den beregnede BOOL-verdien til variabelen. Networks utføres i synlig rekkefølge; et senere network kan lese verdien som et tidligere network har skrevet i samme skann. Bruk eksplisitt Feedback for én skannforsinkelse. Binding innebærer ikke fysisk I/O eller online forcing.

Bindinger til ukjente variabler eller andre typer avvises. To BOOL OUT-blokker kan ikke skrive samme variabel. Genererte interne variabelnavn er reservert. Hele deklarasjonsfeltet følger med ST-byggingen, og variablene kan leses i Watch etter opplasting. Statisk lokal forhåndsvisning deaktiveres ved binding.

## Angre og gjør om

Undo diagram og Redo diagram står over FBD-verktøylinjen. De dekker blokkinnsetting, flytting, sletting, navn, koblinger, parametere, bindinger og network-endringer. En sammenhengende muse-dragging grupperes som én endring. Inntil 32 tidligere diagramtilstander beholdes i minnet. Historikken lagres ikke i prosjektfilen. Teksteditorens angre/gjør om er fortsatt separat fra diagramhistorikken.

Prosjekt og diagramfiler lagrer bindinger i et nytt valgfritt binding-felt. Gamle filer får tom binding og beholder eksisterende oppførsel.

Tester dekker variabeloppdagelse med kommentarer, typekontroll, flere skrivere, generert lesing/skriving og gjenoppretting av blokk med koblinger etter sletting. Et program med bundne variabler er prøvekompilert gjennom GUI-byggjobben; faktisk kjøring mot runtime gjenstår å bekrefte.


## Delte BOOL-signaler mellom ST og FBD

Opprett en GVL på samme enhet med:

```iecst
VAR_GLOBAL
    SharedInput : BOOL := FALSE;
    SharedOutput : BOOL := FALSE;
END_VAR
```

I FBD-programmets deklarasjoner skriver du:

```iecst
VAR_EXTERNAL
    SharedInput : BOOL;
    SharedOutput : BOOL;
END_VAR
```

Velg SharedInput for BOOL IN og SharedOutput for BOOL OUT. Med en NOT-blokk
mellom dem skriver diagrammet den inverterte verdien. Lokale VAR-seksjoner kan
brukes sammen med VAR_EXTERNAL. Eksterne deklarasjoner kan ikke ha startverdier;
startverdien settes i GVL. Navn kan ikke deklareres både lokalt og eksternt i
samme program. Compileren kontrollerer at den globale variabelen finnes og har
riktig type. Dette er programvariabler, ikke fysisk I/O-mapping.

I en task med kallene Producer, Diagram og Consumer kan Producer skrive
SharedInput, Diagram behandle den og Consumer lese SharedOutput i samme scan.
Flyttes Consumer foran Diagram, leser den forrige beregnede verdi. Andre
rekkefølger kan derfor gi annen oppførsel.

`--show-shared-signals` åpner en lokal demonstrasjon med GVL, to ST-programmer
og et FBD-diagram med disse bindingene. Den starter eller kobler ikke til PLS.
Den samme modellen brukes av en valgfri, isolert kjøretest som oversetter FBD
gjennom IDE-ens faktiske generator, bygger C++ og kjører seks manuelle scans i to
kallrekkefølger. Se OFFLINE-TASK-TEST.md. Faktisk runtime-/sanntidskjøring av dette
oppsettet gjenstår å bekrefte.
