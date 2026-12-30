# Vannbåren varme med varmepumpe

English: [README.md](README.md)

Et komplett Procerion Runtime-prosjekt for varmesentralen i en boligblokk med 16 leiligheter: en
bergvarmepumpe på 30 kW, en elkjel med tre trinn til de kaldeste dagene, en akkumulatortank, en kurs med
radiatorer, en kurs med gulvvarme, og varmtvann. En modell står for anlegget, huset og tappingen, så alt kjører
på PC-en uten maskinvare.

## Prøv det uten PLS

**Et opptak:** opprett prosjektet, åpne skopet og velg **Fil → Åpne opptak …**. Opptakene ligger i
mappen `templates/18-hydronic-heating/recordings` der Studio er installert. Velg en visning på fanene
over plottene:

| Opptak | Hva som skjedde | Visning å se på |
| --- | --- | --- |
| `winter-day.pscope` | 24 timer ved −3 til −9 °C: 644 kWh fra varmepumpa og 93 kWh fra kjelen | Heat source |
| `heating-curve.pscope` | Et døgn fra −16 til 14 °C: temperaturen på vannet mot været, med en egen linje for natta | Heating curve |
| `hot-water.pscope` | Et døgn med dusjing kveld og morgen, og legionellaprogrammet om natta | Hot water |
| `cars-and-cold.pscope` | Elbilene lader mens det er −14 °C ute: kjelen holder igjen, og den høyeste timen blir 49,6 kW mot grensen på 50 | Power |
| `heat-pump-fault.pscope` | Varmepumpa står i to timer, og kjelen tar over | Heat source |
| `valve-steps.pscope` | Settpunktet for radiatorene ned og opp 6 °C med to innstillinger av shuntventilen: opp tar det 301 s med forsterkning 2 og 27 s med 5 | Radiators |
| `demonstration.pscope` | Hele demonstrasjonen, én verdi i sekundet | Day |

**Programmet:** trykk **Simuler** og åpne visualiseringen **Heating** med ekte data. Demonstrasjonen starter
selv kl. 05:30 en vintermorgen. Huset og tankene går 60 ganger så fort som klokka, så en dag tar rundt 20
minutter, men shuntventilene, pumpene og regulatorene går i sin virkelige fart. En runde tar 24 minutter:
morgendusj, en radiatorpumpe som stopper, ødelagt uteføler, en lekkasje, en shuntventil som henger, elbiler som
lader, varmepumpa som stopper, natt med legionellaprogram, og en sommerdag. Slå den av på siden **Plant**, og
still været, feilene og farten selv.

Visningene **Radiators** og **Floor heating** trenger utvidelsen **Reguleringsanalyse**. Den følger med
installasjonen, og ligger også under **Utvidelser**.

## Slik er det bygd opp

| Task | Program | Språk | Hva det gjør |
| --- | --- | --- | --- |
| Control, 100 ms | `PlantModel` | ST | Modellen, i stedet for inngangsmodulene dine |
| | `Demand` | ST | Hva huset trenger: varmekurver, tanken, varmtvann, kjeltrinn |
| | `Circuits` | FBD | Shuntventil og pumpefart for de to kursene |
| | `Pumps` | Ladder | Pumpene, og sperrene som stopper anlegget |
| | `HeatSource` | SFC | Start og stopp av varmepumpa, og treveisventilen til varmtvannet |
| Supervision, 1 s | `Demo` | SFC | Demonstrasjonen, ett trinn per scene |
| | `Main` | ST | Energi, COP, og mosjonering av pumpene om sommeren |
| | `Limits` | FBD | Trykk, varmtvann, rom og effekt mot grensene; også alarmene |

Slik styrer det:

- **Varmekurven** regnes fra anleggets dimensjonerende punkt (50 °C til radiatorene og 35 °C til gulvet ved
  −20 °C ute) og rettes litt etter romtemperaturen. Om natta er rommene 1 °C kaldere.
- **Tanken** er bare 3 °C varmere enn den varmeste kursen. Hver grad mindre gir varmepumpa bedre COP.
- **Pumpene** går så fort at vannet blir 8 °C kaldere i radiatorene og 5 °C i gulvet.
- **Gradminutter:** kjelen får ett trinn til for hver 120 °C·min tanken har vært for kald. Et kort dropp starter
  ingenting.
- **Effektgrensen** gjelder middelet i klokketimen, slik nettleien regner. `FB_PowerGuard` anslår hva timen ender
  på, og sier hvor mange kjeltrinn det er plass til.
- **Varmtvann** går først. En gang i uka blir hele tanken over 65 °C i en halv time.
- **Kompressoren** går minst 10 minutter og hviler minst 10 minutter.
- **Feil:** uten uteføler brukes middelet av det siste døgnet. For lite vann, alarm fra varmepumpa og for varmt
  gulv står til det blir tilbakestilt på siden **Settings**.

Blokkene kan brukes i andre prosjekter: `FC_HeatingCurve`, `FB_DegreeMinutes`, `FB_PowerGuard`, `FB_Compressor`,
`FB_OutdoorSensor` og `FB_PI`. `FB_TankModel`, `FB_HeatPumpModel`, `FB_CircuitModel` og `FB_RoomModel` er bare for
simuleringen.

De globale variablene `Water`, `Radiators`, `FloorHeat`, `Cmd`, `Order` og `Figures` er strukturer. HMI, skop og
Watch når medlemmene direkte, for eksempel `RADIATORS.T_FLOW`, og Ladder bruker dem som kontakter og spoler
(`Water.HpAlarm`, `Cmd.FloorPump`).

Prosjektet har også ni alarmer (engelsk og norsk), seks tester (**Debug → Testbehandler …**) og en svart
boks som tar vare på de ti minuttene rundt et stopp på PLS-en.

## Med et virkelig anlegg

1. Ta `PlantModel` ut av tasken, og skriv et program i stedet som fyller `Water`, temperaturene og målerne for
   kursene, og `Hour` fra klokka i PLS-en. La `PlantSeconds` stå på 0,1. Gi `Cmd`, ventilene og pumpefarten til
   utgangene dine.
2. Fjern `Demo`.
3. Still varmekurvene etter prosjekteringen, og effektgrensen etter nettleien, på siden **Settings**. Still inn
   shuntventilene med visningen Radiators ved siden av.

Programmet er et eksempel å lære av og begynne med. Sikkerhetsventil, ekspansjon, overkoktermostat og
blandeventil for varmtvann lages og godkjennes etter reglene som gjelder der, og virker uten programmet i PLS-en.
Det samme gjelder temperaturene mot legionella: følg kravene for bygget.

## Laget gjennom MCP-serveren

Prosjektet er laget slik en AI-assistent lager et: hvert program, diagram, bilde, alarm og test er skrevet
gjennom `procerion-cli mcp`, og så kontrollert, bygd, testet og simulert på samme måte (se `docs/MCP.nb.md`).
Kildene ligger i `src/`:

- `*.st`, `heatsource.json` og `demo.json` (SFC), `circuits.json` og `limits.json` (FBD), `pumps.json` (Ladder):
  programmene
- `setups.mjs`: HMI, alarmer, tracer, skopvisninger, svart boks, tester og opptak
- `make.mjs`: lager `HydronicHeating.procerion` og opptakene på nytt:

      node templates/18-hydronic-heating/src/make.mjs
