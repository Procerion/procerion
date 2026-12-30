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
- Med Claude: lage og endre hele prosjektet. Den arbeider på et utkast, en kopi av prosjektet slik det er åpent i Studio, og kan skrive ST, tegne FBD, Ladder og SFC, lage operatørbilder (HMI), alarmer, oppskrifter, traces og tester, legge til PLS og biblioteker og sette opp taskene.
- Kontrollere, bygge, teste og simulere utkastet på PC-en din før den viser deg noe. Ingenting lastes opp, og ditt eget siste bygg blir stående.
- Vise alt som ett forslag, med det som er nytt, endret og fjernet. Klikk på en endret ST-kilde for å se den linje for linje. «Ta inn i prosjektet» legger det inn, «Ta tilbake» fjerner det igjen så lenge du ikke har endret prosjektet etterpå, og «Avvis» kaster utkastet.
- Lese feil og advarsler, Watch-verdiene og hvilke variabler som er forcet, mens du tester. Den kan ikke skrive til PLS-en eller force.
- Med en lokal modell i Ollama: lese prosjektet, kontrollere og prøvebygge ST, og foreslå en endring i Main eller ett ST-objekt om gangen. «Bruk endringen» setter den inn, og Ctrl+Z angrer.

## Greit å vite

- Et forslag er ikke lagret: lagre prosjektet når du har tatt det inn. Er du tilkoblet PLS-en, kobles den fra når du tar inn forslaget; programmet på PLS-en endres ikke.
- Endrer du prosjektet mens assistenten arbeider, sier kortet det før du tar inn forslaget.
- Vil du prøve programmet uten PLS, tar du inn forslaget og trykker Simuler.

## Det den ikke kan

- Lagre, laste opp, force eller starte og stoppe kontrolleren. Det gjør du selv.
- Sette opp I/O-moduler, koblere og KNX. Det gjør du i Enhetsvisningen.

## Personvern

- Med Claude sendes spørsmålene dine og det assistenten leser, til Anthropic. Med Ollama på denne maskinen forlater ingenting maskinen. Passord og nøkler sendes aldri.
- Samtalen lagres lokalt per prosjektfil i .studio/assistant, så du kan fortsette neste gang. Ny samtale sletter den.
- Slår du av La assistenten lese prosjektet og meldingene, ser den bare hjelpen og det du skriver.
- Se også [[GETTING_STARTED]] og [[WATCH]].
