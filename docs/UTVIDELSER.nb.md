# Utvidelser og manuell lokal installasjon

English: [UTVIDELSER.md](UTVIDELSER.md).

Åpne **Verktøy → Utvidelser**, eller velg Utvidelser i prosjekttreet.
Den tidligere runtime-pakkelisten er erstattet av en samlet oversikt med søk,
detaljer, enhetsmodeller og erklærte editor-capabilities.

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

## Browse og forhåndsvisning

1. Velg **Bla gjennom …** og finn `package.toml` i en egen pakkemappe. En filsti kan
   også limes inn og leses med **Forhåndsvis**.
2. Les navn, ID, versjon, status, modeller, språk, objekter og FBD-blokker.
3. Åpne fillisten for å se alle filer som vil kopieres. Manglende adapter for
   vertsoperativsystemet vises, men en ufullstendig/metadatapakke kan fortsatt installeres.
4. For en pakke med adapterdeklarasjoner kreves valg av tillit til kilden. Denne
   prototypen verifiserer ikke signatur eller utgiver.
5. Velg **Installer pakke**. Oversikten oppdateres når kopieringen er ferdig.

Første versjon bruker dagens runtime-manifest med skjema 1. ZIP og filendelsen
`.procerion-package`, produksjonsskjema 2 og App Store er fortsatt planlagt.
Det er ikke støtte for generelle pluginroller som compiler/debug ennå.

En ufarlig metadata-demo finnes under
`examples/packages/org.procerion.catalog-demo/package.toml`.

## Hva som faktisk installeres

Alle vanlige filer under manifestets mappe tas med, også dokumentasjon og binærfiler.
Velg derfor en egen pakkemappe, ikke et helt repository eller en prosjektrot.
Forhåndsvisningen leser et begrenset øyeblikksbilde i bakgrunnen. Installering bruker
disse samme byteverdiene, selv om kildefilene senere endres. Pakken publiseres ved
mappebytte etter at filene er kopiert.

Studio installerer i pakkemappa di: `Documents/Procerion/Packages/<pakke-ID>` i
hjemmemappa, eller mappa i `PROCERION_PACKAGES`. **Pakkemappa mi** åpner den. Pakkene som
følger med Studio, blir liggende i `packages/` ved siden av Studio og leses først; en pakke i
mappa di kan ikke erstatte en av dem (den utelates med en advarsel). Eksisterende ID-er og
mapper overskrives ikke, og det er én installert versjon per ID; for å installere en ny
versjon sletter du først pakkens mappe i pakkemappa. HMI-gatewayen finner en pakke ved siden
av seg selv først, så i pakkemappa di.

For å lage en pakke selv, se [WRITING-AN-EXTENSION.nb.md](WRITING-AN-EXTENSION.nb.md).

Grenser: 512 filer, 64 MiB, 1024 fil-/mappeelementer og 12 undermappenivåer.
Manifestet begrenses til 2 MiB. Lenker/junctions og executable-stier utenfor pakken
avvises. Katalogen ignorerer skjulte staging-mapper. Dette er ikke en OS-sandbox
eller en komplett produksjonsinstallatør; signering og avhengighetskontroll gjenstår.

Installasjon starter ingen adapter, runtime eller PLC-operasjon. **Åpne tilkobling**
åpner bare innstillingene; tilkobling skjer ved brukerens neste eksplisitte handling.
Eksisterende instanser får ikke nye profiler i det stille av en katalogoppdatering.

## Funksjonsstøtte

Pakkens editor-capabilities vises som erklæringer, ikke som bevis på compiler-,
deploy- eller debug-støtte. Planlagte/metadatapakker uten operativ adapter blir ikke
automatisk tilgjengelige som kjørbare enheter i Add Device. Selve IDE-en har fortsatt
egne grenser for implementerte editorfunksjoner.

App Store, oppdatering og avinstallasjon vises deaktivert med forklaring. Ingen
katalogtjeneste kontaktes. Prosjektlåsing, flere versjoner og globalt pakkelager
kommer senere; se [pakkedesign](PAKKER-OG-APP-STORE.md).

## Verifisering

Tester dekker installasjon av forhåndsvist innhold, avvisning av overskriving,
ugyldige ID-er/stier, størrelsesgrenser og utelatelse av staging-mapper.
GUI-testen renderer forhåndsvisning uten å starte adapter eller installasjon.
`--show-extensions` åpner oversikten for visuell kontroll.
