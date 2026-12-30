# Behovsstyrt ventilasjon

English: [README.md](README.md)

Et komplett Procerion Runtime-prosjekt for ventilasjonen i en skole: et aggregat med roterende
varmegjenvinner, varmebatteri og kjølebatteri, og fire soner som får den luften de trenger etter CO₂ og
temperatur. En modell står for aggregatet, kanalene, rommene og menneskene, så alt kjører på PC-en uten
maskinvare. Det er også laget for å prøve skopets analyser av ventilasjon og regulering.

Et mindre aggregat som er tegnet helt i FBD, finner du i [Ventilasjonsaggregat (FBD)](../12-ventilation/README.md).

## Prøv det uten PLS

**Et opptak:** opprett prosjektet, åpne skopet og velg **Fil → Åpne opptak …**. Opptakene ligger i
mappen `templates/17-demand-ventilation/recordings` der Studio er installert. Velg en visning på fanene
over plottene:

| Opptak | Hva som skjedde | Visninger å se på |
| --- | --- | --- |
| `winter-day.pscope` | 24 timer ved −5 til −11 °C: 456 kWh gjenvunnet, 64 kWh fra varmebatteriet, 14 kWh til viftene | Air handling unit, Moist air, Fans and filters |
| `summer-day.pscope` | 24 timer med opptil 28,5 °C: kjøling om dagen, og kjølig natteluft gjennom bygget rundt kl. 22 til 23 | Moist air, Air handling unit |
| `zones-winter-day.pscope` | Kl. 06 til 18: CO₂ under 960 ppm i alle sonene, med mer luft bare der folk er | Zones |
| `wheel-fault.pscope` | Reima på gjenvinneren ryker: tilluften faller til 15 °C før varmebatteriet har tatt over | Air handling unit |
| `frost.pscope` | Uten varmt vann og gjenvinner ved −12 °C: vannet faller under 7 °C, og aggregatet stopper | Plott |
| `temperature-steps.pscope` | Settpunktet for tilluften opp og ned 3 °C med to innstillinger: det er i ro etter 32 s med forsterkning 2 og 7 s med 5 | Supply temperature |
| `demonstration.pscope` | Hele demonstrasjonen, én verdi i sekundet | Day |

De to døgnene begynner og slutter kl. 14:30. **Compare days** legger opptak på samme tidsakse: **Legg til
opptak …** og velg vinterdøgnet og sommerdøgnet.

**Programmet:** trykk **Simuler** og åpne visualiseringen **Ventilation** med ekte data. Demonstrasjonen
starter selv kl. 06:24 en vintermorgen. Bygget går 60 ganger så fort som klokka, så en skoledag tar ti
minutter, men viftene, batteriene og regulatorene går i sin virkelige fart. En runde har en vinterdag med
ødelagt gjenvinner, tette filtre, brannalarm og frostfare, og så en sommerdag med kjøling og nattkjøling;
den tar 22 minutter. Slå den av på siden **Plant**, og still været, feilene og farten selv. I skopet velger
du en trace (Air handling unit, Zones, Supply temperature, Duct pressure eller Day) og trykker opptak.

Visningene trenger utvidelsene **Ventilasjonsanalyse** og **Reguleringsanalyse**. De følger med
installasjonen, og ligger også under **Utvidelser**.

## Slik er det bygd opp

| Task | Program | Språk | Hva det gjør |
| --- | --- | --- | --- |
| Control, 100 ms | `PlantModel` | ST | Modellen, i stedet for inngangsmodulene dine |
| | `ZoneControl` | ST | Luft, spjeld og radiator for hver sone, og kanaltrykket de trenger |
| | `Regulation` | FBD | Vifter, tilluftstemperatur og frostsikring |
| | `Sequence` | SFC | Start, stopp, røykavtrekk og froststopp |
| Supervision, 1 s | `Demo` | SFC | Demonstrasjonen, ett trinn per scene |
| | `Main` | ST | Tider, settpunkter, nattkjøling, energi og nøkkeltall |
| | `Limits` | FBD | Filtre, gjenvinner, tilluft, CO₂ og vifteeffekt mot grensene; også alarmene |

Slik regulerer det:

- **Luft etter behov.** CO₂ fra 600 til 950 ppm, eller et rom fra 22,5 til 24,5 °C, tar en sone fra minste til
  største luftmengde. Spjeldet holder luftmengden uansett kanaltrykk.
- **Ikke mer trykk enn nødvendig.** Settpunktet for kanaltrykket går ned til det mest åpne spjeldet står på
  80–90 %. Da bruker viftene langt mindre når det er få folk.
- **Én regulator for tilluften,** med utgangen i tur og orden: kjøling, så gjenvinneren, så varme. Da varmer og
  kjøler den aldri samtidig.
- **Frost:** kaldt vann fra varmebatteriet åpner ventilen. Under 7 °C i 5 s stopper aggregatet, og det står til det
  blir tilbakestilt på siden **Settings**.
- **Brann:** tilluftsviften stopper, og avtrekksviften går for fullt til alarmen er over og tilbakestilt.

Blokkene kan brukes i andre prosjekter:

- `FB_VavZone`: en sone med CO₂, temperatur, mengderegulering av spjeldet og radiator.
- `FB_PressureReset`: kanaltrykket etter det mest åpne spjeldet.
- `FB_PI`: PI-regulering med grenser og startverdi.
- `FB_Split`: én del av utgangen til en regulator, for en sekvens.
- `FC_WaterContent`, `FC_RelativeHumidity`, `FC_SaturationPressure`: fuktig luft.
- `FB_FanModel`, `FB_UnitModel`, `FB_ZoneModel`: bare for simuleringen.

De globale variablene `Air`, `Cmd`, `Unit`, `Order` og `Figures` er strukturer, og `Zones` er en tabell av
strukturer. HMI, skop og Watch når medlemmene direkte, for eksempel `AIR.T_SUP` og `ZONES[1].CO2`.

Prosjektet har også sju alarmer (engelsk og norsk), seks tester (**Debug → Testbehandler …**) og en svart
boks som tar vare på de ti minuttene rundt en frost- eller brannstopp på PLS-en.

## Med et virkelig anlegg

1. Ta `PlantModel` ut av tasken, og skriv et program i stedet som fyller `Air`, CO₂, temperatur og luftmengde
   for hver sone, og `Hour` fra klokka i PLS-en. Gi `Cmd`, spjeldene og radiatorene til utgangene dine.
2. Fjern `Demo`, og la `Scene.Fire` komme fra brannalarmanlegget.
3. Still minste og største luftmengde for hver sone i `ZoneControl` etter prosjekteringen, og still inn sløyfene på
   siden **Settings**, med visningen Supply temperature eller Duct pressure ved siden av.
4. Visningene **Sensors** og **Air balance** er for innregulering: sammenlign følerne med en referanse, mål
   luftmengden i hver ventil, og lag en rapport.

Programmet er et eksempel å lære av og begynne med. Frosttermostaten, brannspjeldene og røykavtrekket i et
virkelig bygg lages og godkjennes etter reglene som gjelder der, og virker uten programmet i PLS-en.

## Laget gjennom MCP-serveren

Prosjektet er laget slik en AI-assistent lager et: hvert program, diagram, bilde, alarm og test er skrevet
gjennom `procerion-cli mcp`, og så kontrollert, bygd, testet og simulert på samme måte (se `docs/MCP.nb.md`).
Kildene ligger i `src/`:

- `*.st`, `sequence.json` og `demo.json` (SFC), `regulation.json` og `limits.json` (FBD): programmene
- `setups.mjs`: HMI, alarmer, tracer, skopvisninger, svart boks, tester og opptak
- `make.mjs`: lager `DemandVentilation.procerion` og opptakene på nytt:

      node templates/17-demand-ventilation/src/make.mjs
