---
title: Prosjektrapporter
category: studio
keys:
---
Rapporten beskriver prosjektet slik det er i Studio akkurat nå: prosjektinformasjon, kontrollere, I/O, tasks, objekter, biblioteker og det programmet tar med seg til PLS-en. Den åpnes fra siden Prosjektinformasjon → «Eksporter rapport …».

## Formater

- **HTML** og **PDF**: lesbar rapport med innholdsfortegnelse. «med kilde og diagrammer» tar også med ST-koden og FBD-/LD-diagrammene.
- **JSON**: hele øyeblikksbildet med eksakt tekst, for videre behandling.
- **Markdown**: inventarliste som kan versjoneres.
- **I/O-adresser CSV**: én rad per kanal i enhetsvisningen med stasjon, modul, kanal, adresse, type og variabelen programmet har på adressen.
- **I/O-mapping CSV**: de eldre OpenPLC-kanalene med Modbus-adresser.

## Hva rapporten viser

- **Øyeblikksbilde**: Studio-versjon, tidspunkt, SHA-256 av prosjektet, om ulagrede endringer er med, og Git-commiten prosjektfila står på (med grein, og om fila er endret siden).
- **I/O-adresser**: hver stasjon (PLS-ens egne moduler, koblere og feltenheter) med adressene enhetsvisningen regner ut og variabelen som er deklarert på adressen i Main, en GVL eller et program.
- **Oppsett på PLS-en**: alarmer, oppskrifter, symbolkonfigurasjon, PLS-tjenester (Modbus-server, statusside, RTU), HMI på PLS-en, traces og svart boks.

## Merknader

- Rapporten bygger på prosjektet, ikke på det som kjører. Den leser ikke modulene på anlegget.
- Passord, HMI-nøkkelen og andre hemmeligheter kommer aldri med. Innbygde dokumenter nevnes bare med navn.
- Se også [[DEVICE_VIEW]] og [[PROJECT_GIT]].
