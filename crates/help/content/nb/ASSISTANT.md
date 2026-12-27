---
title: Assistenten
category: studio
keys:
---
Assistenten er en chat i Studio som hjelper deg gjennom hele prosjektet: planlegging, I/O-mapping, ST-kode, byggefeil, opplasting og testing. Den bruker Claude fra Anthropic eller en lokal modell i Ollama.

## Komme i gang

- Åpne den med Vis → Assistent, eller Spør assistenten … på samme fane.
- Trykk Innstillinger i panelet og lim inn en API-nøkkel fra Anthropic. Den lagres i systemets nøkkelring, aldri i prosjektet. Miljøvariabelen ANTHROPIC_API_KEY brukes hvis den er satt.
- Vil du at ingenting skal forlate maskinen, velg Tjeneste → Ollama (lokal modell) i Innstillinger og en modell som støtter verktøy, for eksempel qwen3:14b. Ollama trenger ingen nøkkel.
- Skriv et spørsmål og trykk Enter. Shift+Enter gir ny linje.

## Hva den kan

- Lese hjelpesidene og eksemplene, og svare med de samme knappenavnene som Studio viser.
- Foreslå en prosjektmal fra startsiden og lese README og kilder, så du kan starte fra et program som virker.
- Lese prosjektet: enheter, objekter, ST-kilder, FBD og Ladder, og feil og advarsler fra ST-kontroll og bygg.
- Kontrollere et forslag med samme kontroll som Kontroller ST før du ser det, uten å endre prosjektet.
- Prøvebygge med den ekte kompilatoren for kontrolleren din, et forslag eller prosjektet slik det er, for å finne det Kontroller ST ikke ser. Ingenting lastes opp, og ditt eget siste bygg blir stående.
- Lese Watch-verdiene og se hvilke variabler som er forcet, mens du tester. Den kan ikke skrive eller force.
- Foreslå en endring i Main eller et ST-objekt. Du ser endringen linje for linje og velger Bruk endringen eller Avvis. En endring du bruker, kan angres med Ctrl+Z.

## Det den ikke kan

- Lagre, beholde et bygg, laste opp, force eller starte og stoppe kontrolleren. Det gjør du selv (Bygg, Last opp bygg og start).
- Endre FBD og Ladder.

## Personvern

- Med Claude sendes spørsmålene dine og det assistenten leser, til Anthropic. Med Ollama på denne maskinen forlater ingenting maskinen. Passord og nøkler sendes aldri.
- Samtalen lagres lokalt per prosjektfil i .studio/assistant, så du kan fortsette neste gang. Ny samtale sletter den.
- Slår du av La assistenten lese prosjektet og meldingene, ser den bare hjelpen og det du skriver.
- Se også [[GETTING_STARTED]] og [[WATCH]].
