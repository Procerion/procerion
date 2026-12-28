---
title: Kom i gang
category: studio
keys:
---
Fra et tomt prosjekt til et program som kjører på kontrolleren: skriv programmet, kontroller det, bygg det, last det opp og følg verdiene.

## Steg

- Lag et prosjekt fra en mal på startsiden, for eksempel Procerion Runtime. Malen legger til kontrolleren og programmet `Main`.
- Åpne `Main (PRG)` i prosjekttreet og skriv programmet i strukturert tekst. Flere programmer, funksjonsblokker, FBD og Ladder legges til med Legg til objekt.
- Kontroller ST sjekker syntaks og typer uten å bygge. Feil og advarsler vises under Meldinger og markeres i editoren.
- Koble til kontrolleren på enhetens runtime-side (adresse, bruker og passord). Passordet lagres ikke i prosjektfilen.
- Bygg kompilerer programmet for kontrolleren. Last opp bygg og start sender det og starter det. Bygg og last opp (Ctrl+F7) gjør begge deler på én gang når en PLS er tilkoblet.
- Åpne Watch for å se verdiene: Les verdier løpende (bare lesing) eller Les én gang.

## Merknader

- Trykk F1 i ST-editoren på et nøkkelord eller en standardblokk for å få hjelpesiden, se [[PROGRAM]] og [[FUNCTION_BLOCK]].
- Verdier kan overstyres for testing, se [[WATCH]].
- Kurver for hver syklus, traces og svart boks på PLS-en: [[SCOPE]].
- En ny enhet (kontroller eller I/O-kobler) legges til med Legg til enhet …
- I/O mappes i enhetsvisningen, se [[DEVICE_VIEW]]; KNX i [[KNX_SETUP]].
- Operatørpaneler: [[HMI]]. Versjoner og deling med Git: [[PROJECT_GIT]].
- Står du fast, spør assistenten: [[ASSISTANT]].
- Ordne panelene og gå tilbake til standardoppsettet: [[LAYOUT]].
- Lag dine egne maler og del dem: [[TEMPLATES]].
- Utvidelser og innstillingene i Studio: [[EXTENSIONS]].
- Rapporter over prosjektet, I/O-adressene og oppsettet på PLS-en: [[REPORTS]].
- Verdier PLS-en henter fra webtjenester (priser, vær): [[DATA_SOURCES]].
