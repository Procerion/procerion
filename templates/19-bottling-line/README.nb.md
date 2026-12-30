# Tappelinje

English: [README.md](README.md)

Et komplett Procerion Runtime-prosjekt for en linje på en juicefabrikk: en fyller med fire dyser, en korkemaskin, en
kontrollvekt, en utstøter som tar ut de dårlige flaskene, og en kassepakker. Den lager rundt 60 halvlitere i minuttet.
En modell flytter hver flaske langs linja, så alt kjører på PC-en uten maskinvare, i virkelig tid.

## Prøv det uten PLS

**Et opptak:** opprett prosjektet, åpne skopet og velg **Fil → Åpne opptak …**. Opptakene ligger i mappen
`templates/19-bottling-line/recordings` der Studio er installert. Velg en visning på fanene over plottene:

| Opptak | Hva som skjedde | Visning å se på |
| --- | --- | --- |
| `fillings.pscope` | Fem fyllinger: porter, fotoceller, dyser, og hver ventil som lukker til sin egen tid | Filling |
| `caps.pscope` | Gode korker, én som ble skrudd skjevt på, og én flaske uten kork | Torque over angle |
| `nozzle-clogs.pscope` | Dyse 3 mister 14 %: ventilen går fra 2,18 til 2,54 s, og én flaske vrakes. Når dysa er renset, gir den for mye til linja har lært på nytt: 15 vrakes | Weights |
| `rejected.pscope` | En dårlig flaske fra vekta til kassen for vrak | Reject |
| `not-rejected.pscope` | Det samme med en utstøter som henger: linja stopper | Reject |
| `tank-steps.pscope` | Settpunktet for nivået opp og ned 10 % med to innstillinger: 21 % oversving, og ingen | Buffer tank |
| `order.pscope` | En ordre på 2400 flasker på 47 minutter med fire stopp: OEE 82,6 % | Efficiency |
| `demonstration.pscope` | Hele demonstrasjonen | Line |

**Programmet:** trykk **Simuler** og åpne visualiseringen **Bottling** med ekte data. Åpne **Board** også: den er laget
for en stor skjerm over linja, og viser hver flaske på vei. Demonstrasjonen starter selv, og en runde tar 10 minutter:
en dyse som tettes, en skjev kork, tomt for kasser, tomt for flasker, tomt for korker, et vern som åpnes, en utstøter som
henger, nødstopp midt i en fylling, og bytte til literflasker og tilbake. Slå den av på siden **Plant**, og lag feilene
selv.

Visningen **Buffer tank** trenger utvidelsen **Reguleringsanalyse**. Den følger med installasjonen, og ligger også under
**Utvidelser**.

## Slik er det bygd opp

| Task | Program | Språk | Hva det gjør |
| --- | --- | --- | --- |
| Control, 10 ms | `PlantModel` | ST | Modellen, i stedet for inngangsmodulene dine |
| | `Tracking` | ST | Kjenner hver flaske, lukker ventilene, veier og vraker |
| | `Drives` | Ladder | Det som stopper linja, båndene, hornet og lystårnet |
| | `Line` | SFC | Start, stopp, holdt av en feil, bytte av flaske |
| | `Filler` | SFC | Fire flasker inn, dyser ned, fyll, opp, ut |
| | `Capper` | SFC | Hold fast, skru til et moment, slipp |
| | `Packer` | SFC | Løfter seks flasker i en kasse |
| | `Flows` | FBD | Nivået i buffertanken, og myk fart på båndene |
| Supervision, 100 ms | `Demo` | SFC | Demonstrasjonen, ett trinn per scene |
| | `Main` | ST | Flasketypen, ordren, årsaker til stopp, OEE |
| | `Limits` | FBD | Tett dyse, tank, venting; også alarmene |

Slik virker det:

- **Hver flaske huskes.** Flaskene kan ikke gå forbi hverandre, så `FB_BottleTrack` er en kø: hvilken dyse som fylte
  flasken, hvor lenge, og om korken er god. Kontrollvekta tar ut den første.
- **Vekta lærer opp dysene.** `FB_NozzleFlow` deler innholdet i en flaske på hvor lenge dens egen ventil var åpen. Da
  gjør det ingenting at flasken veies et halvt minutt senere: en regulator som bare så på siste vekt, ville begynt å
  svinge.
- **Nivået** presser mer eller mindre juice gjennom dysene, og åpningstiden rettes for det.
- **En god kork** er stram etter 0,94 til 1,45 omdreininger. Stram for tidlig er en skjev kork, aldri stram er ingen kork.
  Tre gale på rad stopper linja.
- **Utstøteren** følger hvor langt båndet har gått, ikke tid, så et stopp underveis gjør ingenting. Fotocellen i
  vrakkassen må se flasken. Gjør den ikke det, stopper linja: en dårlig flaske på vei til en kunde er verre enn et stopp.
- **Etter nødstopp** slippes flaskene som ikke ble fylt ferdig, ut og vrakes.
- **OEE** er tilgjengelighet × ytelse × kvalitet. Hvert stopp har en årsak, og siden **Efficiency** viser hvor tiden ble
  av. Stopp fra operatøren er planlagt og teller ikke.
- **Fire flasketyper:** tre ligger i programmet, og den fjerde fylles ut fra oppskriftene, som ligger på PLS-en.
  Oppskrifter lastes på en PLS eller med **Simuler**, ikke i et opptak laget med `procerion-cli simulate`.

Blokkene kan brukes i andre prosjekter: `FB_BottleTrack`, `FB_NozzleFlow`, `FB_RejectTrack`, `FB_Checkweigher`,
`FB_Oee`, `FB_StopBook`, `FB_PI` og `FB_Ramp`. `FB_CapperModel` og `FB_Random` er bare for simuleringen.

Prosjektet har også ni alarmer (engelsk og norsk), seks tester (**Debug → Testbehandler …**) og en svart boks som tar
vare på de tjue sekundene rundt en feil på PLS-en.

## Med en virkelig linje

1. Ta `PlantModel` ut av tasken, og skriv et program som fyller `Sens` fra inngangene dine. Gi `Cmd` til utgangene dine.
   Bildet av flaskene på **Board** kommer fra modellen, og er tomt uten den.
2. Fjern `Demo`.
3. Mål avstanden fra enden av vekta til utstøteren, og gi den til `Rejects` i `Tracking` (0,4 m her).
4. Still vekt, moment og fart for flaskene dine i `GVL_Line`. `ChangeTime` er 20 sekunder her; et virkelig bytte tar mye
   lengre tid, og bør avsluttes når et menneske sier fra.

Programmet er et eksempel å lære av og begynne med. Nødstopp, vern og sikker avlufting lages og godkjennes etter reglene
for maskiner, med sikkerhetsrelé eller sikkerhets-PLS: kontaktene i `Drives` forteller bare programmet at de har slått
til. Vekt på ferdigpakket mat har egne regler.

## Laget gjennom MCP-serveren

Prosjektet er laget slik en AI-assistent lager et: hvert program, diagram, bilde, alarm og test er skrevet gjennom
`procerion-cli mcp`, og så kontrollert, bygd, testet og simulert på samme måte (se `docs/MCP.nb.md`). Kildene ligger i
`src/`:

- `*.st`, `line.json`, `filler.json`, `capper.json`, `packer.json` og `demo.json` (SFC), `flows.json` og
  `limits.json` (FBD), `drives.json` (Ladder): programmene
- `setups.mjs`: HMI, alarmer, oppskrifter, tracer, skopvisninger, svart boks, tester og opptak
- `make.mjs`: lager `BottlingLine.procerion` og opptakene på nytt:

      node templates/19-bottling-line/src/make.mjs
