# Utvidelser i Studio

English: [UTVIDELSER.md](UTVIDELSER.md).

Åpne **Online → Utvidelser** i båndet, eller velg Utvidelser i prosjekttreet. Siden viser de
installerte pakkene og dem i katalogen som kort, med søk, kategorier og en egen side for hver: hva
den gjør, hvor i Studio den finnes, versjoner, lisens og innhold.

Katalogen (`extensions.json` i siste utgivelse av `procerion-extensions`) hentes når siden åpnes, og
brukes bare når den er signert med en nøkkel Studio kommer med. En nedlastet pakke må ha størrelsen
og SHA-256 katalogen oppgir. Ingenting om brukeren eller prosjektet sendes. Den kan slås av i
Innstillinger → Utvidelser, og `PROCERION_EXTENSION_CATALOG` gir en annen adresse.

En utvidelse kan inneholde adaptere, verktøy (egne programmer med eget vindu) og
innhold. Se [INTEGRASJONER.md](INTEGRASJONER.md) for begrepene og planen.

**Verktøy** fra en installert utvidelse åpnes med **Verktøy → Åpne i …** når en enhet av
riktig modell er valgt, eller fra tilkoblingssiden til enheten. For enheter som ikke kan ha
program (for eksempel CentraLine EAGLE) viser prosjekttreet «Tilkobling og verktøy» med
adressen og verktøyene. Studio starter verktøyet med enhetens adresse, navn og språk, aldri
med passord.

## Tekster på flere språk

En pakke skriver navn, kategori og beskrivelse på sitt eget språk i de vanlige feltene, og kan
legge til tekster per språk i `i18n`-tabeller. Studio viser teksten for valgt språk (`en`, `nb`,
`de`, `fr`) og faller tilbake til de vanlige feltene når et språk mangler:

```toml
name = "Example runtime"

[i18n.nb]
name = "Eksempel-runtime"

[[devices]]
id = "box"
name = "Box"
category = "Test environment"
description = "For testing."

[devices.i18n.nb]
category = "Testmiljø"
description = "For testing."

[[tools]]
id = "admin"
name = "Admin"
description = "Device settings."

[tools.i18n.nb]
description = "Enhetsinnstillinger."
```

Språkkoden er 2–5 små bokstaver (eller bindestrek), høyst 16 språk og 2000 tegn per tekst. Pakkene
som følger med Studio, har engelsk i de vanlige feltene og norsk, tysk og fransk i `i18n`.

## Fra fil

**Fra fil** installerer en zip med én pakkemappe, eller mappa til en `package.toml`. Navn, ID, versjon,
utgiver og alle filene vises før noe kopieres. En pakke med egne programmer krever at du bekrefter at
du stoler på kilden: Studio kan ikke se hvem som har laget en pakke fra en fil.

## Hva som faktisk installeres

Alle vanlige filer under manifestets mappe tas med, også dokumentasjon og binærfiler. Velg derfor en
egen pakkemappe, ikke et helt repository. Installeringen bruker nøyaktig de bytene som ble vist, og
pakken kommer på plass ved mappebytte når alle filene er skrevet.

Studio installerer i pakkemappa di: `Documents/Procerion/Packages/<pakke-ID>` i hjemmemappa, eller
mappa i `PROCERION_PACKAGES`. En ny versjon erstatter den installerte, som kommer tilbake hvis den nye
ikke kan legges på plass. **Fjern …** sletter pakkens mappe der og ingenting annet; det prosjekter har
satt opp for utvidelsen, blir stående i dem.

Pakkene som følger med Studio, ligger i `packages/` ved siden av Studio. En nyere versjon i mappa di
brukes i stedet for en av dem, unntatt runtimene Procerion og OpenPLC, som hører til den Studio de kom
med. HMI-gatewayen finner en pakke ved siden av seg selv først, så i pakkemappa di.

For å lage en pakke selv, se [WRITING-AN-EXTENSION.nb.md](WRITING-AN-EXTENSION.nb.md).

Grenser: 512 filer, 256 MiB, 1024 fil-/mappeelementer, 12 undermappenivåer og et manifest på høyst
2 MiB. Lenker/junctions og stier utenfor pakken avvises. Dette er ikke en OS-sandbox: programmene i en
pakke kjører med dine rettigheter når du bruker den.

Installasjon starter ingen adapter, runtime eller PLC-operasjon. **Åpne tilkobling**
åpner bare innstillingene; tilkobling skjer ved brukerens neste eksplisitte handling.
Eksisterende instanser får ikke nye profiler i det stille av en katalogoppdatering.

## Funksjonsstøtte

Pakkens editor-capabilities vises som erklæringer, ikke som bevis på compiler-,
deploy- eller debug-støtte. Planlagte/metadatapakker uten operativ adapter blir ikke
automatisk tilgjengelige som kjørbare enheter i Add Device. Selve IDE-en har fortsatt
egne grenser for implementerte editorfunksjoner.

Prosjektlåsing, flere versjoner ved siden av hverandre og tillatelser kommer senere; se
[pakkedesign](PAKKER-OG-APP-STORE.nb.md).

## Verifisering

Tester dekker installasjon av forhåndsvist innhold, avvisning av overskriving,
ugyldige ID-er/stier, størrelsesgrenser og utelatelse av staging-mapper.
GUI-testen renderer forhåndsvisning uten å starte adapter eller installasjon.
`--show-extensions` åpner oversikten for visuell kontroll.
