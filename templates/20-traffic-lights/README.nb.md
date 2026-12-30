# Trafikklys i et kryss

English: [README.md](README.md)

Et helt Procerion Runtime-prosjekt for signalene i et kryss: hovedvei, egne felt for venstresving, sidevei og to
gangfelt. Det grønne følger trafikken, buss og ambulanse går først, og en vakt får signalene til å blinke ved feil. En
modell flytter hver bil, så alt kjører på datamaskinen uten maskinvare, i virkelig tid.

Det er et eksempel å lære av. Det er ikke laget for en virkelig vei: se slutten av siden.

## Prøv det uten PLS

**Et opptak:** lag prosjektet, åpne skopet og velg **Fil → Åpne opptak …**. Opptakene ligger i mappa
`templates/20-traffic-lights/recordings` der Studio er installert. Velg en visning på fanene over kurvene:

| Opptak | Hva som skjedde | Visning |
| --- | --- | --- |
| `signals.pscope` | Fem minutter med vanlig trafikk: alle signalene, og bilene som står stille | Signals |
| `greens.pscope` | De samme minuttene: hovedveien har grønt i 13 til 40 sekunder, etter hva sløyfene ser | Greens |
| `people.pscope` | Folk trykker på knappen og venter. En som trykker mens det grønne blinker, er for sen og huskes til neste gang | People |
| `bus-and-ambulance.pscope` | En buss holder det grønne på hovedveien i 10 sekunder til og kjører rett gjennom. En ambulanse får grønt på sideveien og taper 5 sekunder | Priority |
| `relay-sticks.pscope` | Et relé henger, og fotgjengerne over hovedveien har grønt hele tiden. Når hovedveien også får grønt, blinker signalene etter 0,5 sekunder | Conflict |
| `rush-by-traffic.pscope` | En time med rush der det grønne følger trafikken | Waiting |
| `rush-fixed-times.pscope` | Den samme timen med faste tider | Waiting |
| `day.pscope` | Et helt døgn, med blinkende signaler fra 23:00 til 05:30 | Waiting over traffic |
| `demonstration.pscope` | Hele demonstrasjonen | Signals |

Åpne visningen **Compare waiting** og legg til de to rushtimene med **Legg til opptak …** for å se dem på samme akse. De
samme bilene og fotgjengerne kommer i begge:

| Ventetid i snitt | Etter trafikken | Faste tider |
| --- | --- | --- |
| En bil | 18,4 s | 21,2 s |
| En bil på sideveien | 20,3 s | 26,2 s |
| En fotgjenger | 23,0 s | 35,5 s |

**Programmet:** trykk **Simuler** og åpne visualiseringen **Junction** med ekte data. Åpne **Map** også: den viser krysset
ovenfra, med hver bil. Demonstrasjonen starter av seg selv, og en runde tar 10 minutter: lite trafikk, vanlig trafikk,
rush, buss, ambulanse, brutt sløyfe, mørke røde lamper, et relé som henger, og natt. Slå den av på siden **Traffic** og
velg trafikk og feil selv.

## Slik er det bygd opp

| Task | Program | Språk | Hva det gjør |
| --- | --- | --- | --- |
| Control, 100 ms | `PlantModel` | ST | Modellen, i stedet for inngangsmodulene dine |
| | `Demand` | FBD | Hvem som venter, og om hvert grønt kan slutte |
| | `Mode` | SFC | Blinker, gult, rødt, kjører, og avslutter for natta |
| | `Stage` | SFC | Hvilken vei som har grønt: hovedvei, venstresving, sidevei |
| | `Groups` | ST | De fem signalgruppene, og tiden mellom dem |
| | `Lamps` | Ladder | Feil, knapper, og hver lampe |
| | `Monitor` | ST | Følger med på lampene som virkelig lyser |
| Supervision, 1 s | `Demo` | SFC | Demonstrasjonen, ett trinn per scene |
| | `Main` | ST | Klokka, og hvor lenge biler og fotgjengere venter |
| | `Limits` | FBD | Lange køer, lang venting, sløyfa; også alarmene |

Slik virker det:

- **En fase bare ber om grønt.** `Stage` sier hvilken vei som bør ha grønt. En signalgruppe (`FB_SignalGroup`) begynner
  når `FB_Intergreen` sier at alle som krysser den, har hatt rødt i 2 sekunder. En feil i sekvensen gir et grønt som
  ikke kommer, ikke to grønne samtidig.
- **Det er grønt så lenge det kommer biler** (`FB_GreenTime`). Det slutter når sløyfene ikke har sett en bil på 2,5
  sekunder. Det er aldri kortere enn minste tid, og ikke lenger enn største tid etter at noen andre begynte å vente. Når
  ingen venter, har hovedveien grønt.
- **Fotgjengere** får 7 sekunder grønt, og så grønt som blinker så lenge det tar å gå over: 7 sekunder for sideveien og 11
  for hovedveien. Bilene ved siden av beholder sitt grønne til gangfeltet har rødt.
- **En buss** på hovedveien holder på det grønne, eller får det tidligere, i høyst 20 sekunder. **En ambulanse** på
  sideveien avslutter de andres grønne så snart minste tid er gått, men aldri tiden fotgjengerne trenger.
- **En brutt sløyfe** skal ikke la noen vente for alltid: sideveien får da 12 sekunder grønt i hver runde.
- **Vakta** leser strømmen i lampene, ikke hva programmet vil, og har sin egen liste over hvem som krysser hvem. To grønne
  som krysser hverandre i 0,3 sekunder, eller en rød lampe som er mørk i ett sekund, får signalene til å blinke til noen
  tilbakestiller feilen.
- **Om natta** slutter det grønne på vanlig måte før signalene blinker, og morgenen begynner med gult og så rødt for alle.

Blokkene kan brukes i andre prosjekter: `FB_SignalGroup`, `FB_Intergreen`, `FB_GreenTime` og `FB_ConflictMonitor`.
`FB_LaneModel`, `FB_WalkModel`, `FB_Random` og `FC_DayTraffic` er bare til simuleringen.

Prosjektet har også fem alarmer (engelsk og norsk), seks tester (**Feilsøking → Testbehandler …**) og en svart boks som tar
vare på minuttet rundt en feil på PLS-en.

## Med et annet kryss

1. Ta `PlantModel` ut av tasken, og skriv et program som fyller `Sens` fra inngangene dine. Gi `Out` til utgangene.
   Ventetidene og **Map** kommer fra modellen, og er tomme uten den.
2. Fjern `Demo`.
3. Endre `FC_Conflict` for dine signalgrupper, og lista i `FB_ConflictMonitor` for seg: den ene skal ikke kopieres fra
   den andre.
4. Regn ut tidene for krysset ditt: gult etter farten, tiden mellom to grønne etter hvor langt siste bil må kjøre, og det
   blinkende grønne etter hvor langt folk må gå.

**Signaler på en vei** skal lages og godkjennes etter veimyndighetens regler. Virkelige signalanlegg har en konfliktvakt i
maskinvare utenom programmet, overvåker hver lampe og er testet for det. Et program i en vanlig PLS, også dette, må ikke
være det eneste som holder to grønne fra hverandre. For en modelljernbane, en skoleklasse, en gårdsplass med bommer eller
en byggeplass bak gjerde er det et godt sted å begynne, etter din egen vurdering av faren.

## Laget gjennom MCP-serveren

Prosjektet er laget slik en KI-assistent lager et: hvert program, diagram, bilde, alarm og test er skrevet gjennom
`procerion-cli mcp`, og så sjekket, bygd, testet og simulert på samme måte (se `docs/MCP.nb.md`). Kildene ligger i `src/`:

- `*.st`, `mode.json`, `stage.json` og `demo.json` (SFC), `demand.json` og `limits.json` (FBD), `lamps.json` (Ladder):
  programmene
- `setups.mjs`: HMI, alarmer, tracer, skopvisninger, svart boks, tester og opptak
- `make.mjs`: lager `TrafficLights.procerion` og opptakene på nytt:

      node templates/20-traffic-lights/src/make.mjs
