---
title: Utvidelser og innstillinger
category: studio
keys:
---
Utvidelser gir visninger i skopet, tjenester på PLS-en (som Home Assistant eller et sentralsystem for elbilladere), verktøy og enheter. Innstillingene for Studio selv er samlet i ett vindu.

## Utvidelser

Åpne siden med **Online → Utvidelser** i båndet, eller i prosjekttreet. Listen til venstre viser alle, de installerte, de med oppdatering, eller én kategori; søket leter i navn og beskrivelser. Trykk på et kort for å lese hva utvidelsen gjør, og hvor i Studio du finner den etterpå.

- **Installer** og **Oppdater** laster ned utvidelsen og tar den i bruk med en gang. Studio kontrollerer at katalogen er signert av Procerion, og at pakken er den katalogen oppgir.
- **Fra fil** installerer en pakke du har fått på en annen måte: en zip, eller en mappe med `package.toml`. Studio kan ikke se hvem som har laget en slik pakke, så det spør om du stoler på kilden når den har egne programmer.
- **Fjern …** står på siden til en utvidelse du har installert. Det prosjekter har satt opp for den, blir stående i dem, og en som kjører på en PLS, fortsetter der.
- En utvidelse som følger med Studio, kan ikke fjernes, men en nyere versjon fra katalogen brukes i stedet. Runtimene Procerion og OpenPLC følger Studio.

Uten nett viser siden de installerte utvidelsene og katalogen fra forrige gang.

## Innstillinger

**Ctrl+,** eller knappen **Innstillinger** øverst til høyre åpner innstillingene på denne datamaskinen: språk, hva Studio starter med, tema, zoom og bånd, løpende kontroll av ST, assistenten, utvidelser, modulkatalogen og hvor Studio legger filene sine. En endring gjelder med en gang.

Innstillinger som hører til et prosjekt eller en PLS, står i prosjekttreet, ikke her.

Se også [[GETTING_STARTED]], [[LAYOUT]] og [[ASSISTANT]].
