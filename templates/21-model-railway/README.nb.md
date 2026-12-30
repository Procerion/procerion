# Modelljernbane

English: [README.md](README.md)

Et komplett Procerion Runtime-prosjekt for en digital modelljernbane (DCC): to tog går rundt i en ring med en stasjon med
to spor og en planovergang. De følger etter hverandre fra blokk til blokk, venter på sporveksler og bommer, og kjører hjem
når banen stenger. Programmet snakker med en sentral som bruker Z21 LAN-protokollen (Roco/Fleischmann Z21, og andre som
tilbyr den, for eksempel YaMoRC YD7001).

En simulert sentral og bane er bygd inn, så alt går på datamaskinen. **Det er ikke prøvd på en ekte bane ennå.** Prøver du
det, så fortell oss gjerne hvordan det gikk.

## Prøv uten jernbane

**Programmet:** lag prosjektet, trykk **Simuler** og åpne visualiseringen **Map** med ekte data. Den viser banen ovenfra,
med begge togene. Demonstrasjonen starter av seg selv, og et døgn tar omtrent 12 minutter: banen åpner, noen kjører
godstoget for hånd, en vogn blir borte, sporveksel og bommer henger, en skrunøkkel faller på skinnene, det blir kveld, og
togene kjører hjem. Slå den av på siden **Railway** i visualiseringen **Railway**, og velg feilene selv på siden **Faults**.

**Et opptak:** åpne skopet og velg **Fil → Åpne opptak …**. Opptakene ligger i mappa `templates/21-model-railway/recordings`
der Studio er installert. Velg en visning på fanene over kurvene:

| Opptak | Hva som skjedde | Visning |
| --- | --- | --- |
| `speed.pscope` | Hva togene får beskjed om, og hvordan rampen følger etter. Persontoget står 12 sekunder ved plattformen | Speed |
| `blocks.pscope` | Hvor hvert tog er. De to linjene har aldri samme nummer samtidig | Blocks |
| `lost-carriage.pscope` | En vogn står i vestre kurve i 90 sekunder: begge togene venter, og kjører videre | Blocks |
| `points-stick.pscope` | Den østre sporvekselen går ikke over. Etter tre forsøk kommer det en alarm, og signalet er fortsatt rødt | Points |
| `crossing.pscope` | Lamper, klokke, bommer, og først da et tog | Crossing |
| `handset.pscope` | Noen kjører i 65 %. Der toget må vente, stopper programmet det | Handset |
| `short-circuit.pscope` | Strømmen går, og togene starter rolig der de sto etter kvittering | Power |
| `demonstration.pscope` | Hele døgnet | Blocks |

## Slik er det bygd

| Task | Program | Språk | Hva det gjør |
| --- | --- | --- | --- |
| Control, 20 ms | `Layout` | ST | Den simulerte banen. Gjør ingenting med en ekte |
| | `Connection` | ST | Meldingene til og fra sentralen |
| | `Service` | SFC | Strøm på, finn togene, kjør, hjem igjen; hva som skjer etter en feil |
| | `Dispatch` | ST | Tilbakemelding, blokker, de to togene og lokomotivene |
| | `Ways` | FBD | De to sporvekslene og planovergangen |
| | `Lamps` | Ladder | Signaler, bommer, klokke, fløyte og lys: PLS-ens egne utganger |
| Supervision, 0,5 s | `Demo` | SFC | Demonstrasjonen, ett trinn per hendelse |
| | `Main` | ST | Tall og tekster til bildene |
| | `Limits` | FBD | De sju alarmene |

Blokkene kommer fra biblioteket **Model railway**. Slik virker det:

- **En blokk er for ett tog.** Ringen er delt i sju blokker. Et tog reserverer den neste før det kjører inn (`FB_BLOCKS`),
  og gir fra seg den bak når siste vogn er ute. Får det ikke neste blokk, bremser det og stopper ved føleren nær enden av
  sin egen.
- **Sporveksler og bommer holder igjen en blokk.** Blokken med sporvekselen holdes til den ligger riktig, slik en kontakt
  på den sier, og blokken med planovergangen til bommene er nede.
- **En mistet vogn** holder blokken sin opptatt. Ingen tog slipper inn, heller ikke det som mistet den.
- **En håndkontroll** kan kjøre et tog så lenge veien er fri. Der toget må vente, tar programmet over.
- **Etter en kortslutning** eller stopp beholder togene blokkene sine, og kjører videre når noen har kvittert.
- **Uten kontakt** med sentralen kjører togene videre i farten de hadde: slik virker sentralene. Programmet kan ikke
  stoppe dem da. Når kontakten er tilbake, stopper det alle togene og ber deg sette dem hjem.

Prosjektet har også sju alarmer (engelsk og norsk), tre tester (**Feilsøking → Testbehandler …**) og en svart boks som
tar vare på minuttet rundt et stopp.

## Med en ekte jernbane

**Du trenger ingen PLS for å prøve første gang.** Simuler kjører programmet på PC-en, og PC-en kan snakke med sentralen.
Senere kan en PLS med Procerion Runtime (v0.98.0 eller nyere) gjøre det alene.

Du trenger:

- En sentral med nettverksport og Z21 LAN-protokollen. En *z21 start* må låses opp for nettverket først.
- Ett eller to lokomotiver med dekoder. Et nytt har som regel adresse 3: to må ha forskjellige nummer.
- For automatisk kjøring: tilbakemeldingsmoduler på sentralens R-Bus, S88 eller LocoNet, og spor delt i blokker.

Begynn i det små:

1. **Bare biblioteket.** Lag et tomt prosjekt, legg til biblioteket Model railway fra bibliotekkatalogen, og bruk `Main.st`
   der: ett lokomotiv, én sporveksel, ett stykke spor. Sett inn adressen til sentralen din; en Z21 har 192.168.0.111 fra
   fabrikken, og PC-en må være i samme nett.
2. **Dette prosjektet.** Slå av demonstrasjonen, sett `StationAddress` og `Simulated := FALSE` i `GVL_Railway`, og adressene
   til togene på siden **Railway**. Ha en hånd på stoppknappen til sentralen.
3. **Tilpass til sporet ditt.** Endre rutene og følerne i `Dispatch`, og sporvekslene i `Ways`. Tilbakemeldingene er
   nummerert slik:

| Modul | Innganger |
| --- | --- |
| 1 | 1 til 7: blokkene (spor A, spor B, østre veksel, østre kurve, rettstrekket med planovergang, vestre kurve, vestre veksel) |
| 2 | 1 til 5: nær enden av spor A, spor B, østre kurve, rettstrekket og vestre kurve |
| 2 | 6 og 7: vestre og østre veksel ligger mot spor A. 8: bommene er nede |

Uten kontakter på sporvekslene setter du `UseContact` til FALSE i `Ways`. Uten føler på bommene setter du `UseSensor` til
FALSE. Sporet der et tog venter, må være lengre enn toget, og føleren så langt fra enden at toget rekker å stoppe.
Tilbakemeldingen må se den siste vogna også: den trenger en lampe, eller en aksel med motstand.

Går en annen sporveksel enn den du ville, fire nummer unna, setter du `TurnoutShift` på sentralen til 4.

Dette er en leke i beste forstand, og **ikke et sikkerhetssystem**. Stoppknappen er den på sentralen eller håndkontrollen.

## Laget gjennom MCP-serveren

Prosjektet er laget slik en AI-assistent lager et: hvert program, diagram, bilde, alarm og test er skrevet gjennom
`procerion-cli mcp`, og så kontrollert, bygd, testet og simulert på samme måte (se `docs/MCP.md`). Kildene ligger i `src/`:

- `*.st`, `service.json` og `demo.json` (SFC), `ways.json` og `limits.json` (FBD), `lamps.json` (Ladder): programmene
- `setups.mjs`: HMI, alarmer, tracer, skopvisninger, svart boks, tester og opptak
- `make.mjs`: lager `ModelRailway.procerion` og opptakene på nytt:

      node templates/21-model-railway/src/make.mjs

Z21 er et varemerke for Modelleisenbahn GmbH; YaMoRC og LocoNet tilhører eierne sine.
