# Strømkvalitet i en tavle

English: [README.md](README.md)

Et komplett Procerion Runtime-prosjekt som måler strømkvaliteten i en hovedtavle på 230/400 V:
kurvene hvert millisekund, og ut fra dem spenninger, strømmer, effekt, overharmoniske, ubalanse,
energi og spenningshendelser. En modell står for nettet og anlegget, så alt kjører på PC-en uten
maskinvare. Det er også laget for å prøve skopet.

## Prøv det uten PLS

**Et opptak:** opprett prosjektet, åpne skopet og velg **Fil → Åpne opptak …**. Opptakene ligger i
mappen `templates/16-power-quality/recordings` der Studio er installert. Velg en visning på fanene
over plottene:

| Opptak | Hva som skjedde | Visninger å se på |
| --- | --- | --- |
| `motor-start.pscope` | En motor på 37 kW starter direkte: 210 kVA, og spenningen faller til 88 % | Power and energy, Waves |
| `harmonics.pscope` | En omformer mens kondensatorene er inne: 8,6 % forvrengning, 7. over EN 50160 | Power quality, Frequencies, Voltage against current, Phasors |
| `voltage-dip.pscope` | L2 faller til 63 % i 400 ms | Voltage event, Phasors |
| `short-circuit.pscope` | Kortslutning mellom L2 og nøytral, ca. 1000 A og 0,15 Ω | Impedance, Voltage event |
| `sequence.pscope` | Hele demonstrasjonen, ti verdier i sekundet | Slow values |

**Compare events** legger flere opptak på samme tidsakse: **Legg til opptak …** og velg dippen og
kortslutningen.

**Programmet:** trykk **Simuler** og åpne visualiseringen **Switchboard** med ekte data. Demonstrasjonen
starter selv og går rundt på 131 s: vanlig last, motorstart, kondensatortrinn, en omformer med
overharmoniske, ubalanse, dipp, spenningsstigning, avbrudd, flimmer, soleksport og kortslutning. Slå den
av på siden **Plant**, og still lastene og nettspenningen selv. I skopet velger du en trace (Waves,
Voltage event, Motor start eller Day log) og trykker opptak.

Visningene med visere, overharmoniske, effekt og impedans trenger utvidelsen **Kraftanalyse**
(`org.procerion.power`). Den følger med installasjonen, og ligger også under **Utvidelser**.

## Slik er det bygd opp

| Task | Program | Språk | Hva det gjør |
| --- | --- | --- | --- |
| Fast, 1 ms | `Measurement` | ST | Kurvene, RMS per periode, verdiene over ti perioder og spenningshendelser |
| Slow, 100 ms | `Demo` | SFC | Demonstrasjonen, ett trinn per scene |
| | `Main` | ST | Energi, kondensatorbatteriet, hendelseslisten og tilstanden |
| | `Limits` | FBD | Forvrengning, ubalanse, effektfaktor og strøm mot grensene; også alarmene |

Blokkene kan brukes i andre prosjekter:

- `FB_PowerMeter`: RMS, aktiv og reaktiv effekt, effektfaktor, cos φ, forvrengning, 5. og 7.
  overharmoniske, ubalanse og frekvens fra seks kurver, over ti perioder.
- `FB_PeriodRms`: RMS av siste periode, ny for hver prøve.
- `FB_VoltageEvents`: dipper (under 90 %), spenningsstigninger (over 110 %) og avbrudd (under 5 % i
  alle faser) med dybde og varighet, og 2 % hysterese.
- `FB_CapacitorBank`: fire trinn, ett om gangen, og ut med en gang når spenningen er borte.
- `FB_EnergyMeter`: kjøpt og solgt energi, og høyeste time.
- `FB_GridModel`: nettet og anlegget; bare for simuleringen.

De globale variablene `Power` og `Plant` er strukturer. HMI, skop og Watch når medlemmene direkte, for
eksempel `POWER.THDU`.

Prosjektet har også åtte alarmer (engelsk og norsk), fem tester (**Debug → Testbehandler …**) og en
svart boks som beholder 3 s rundt hver spenningshendelse på PLS-en.

## Med ekte målinger

1. Slå av `Simulation` i `Measurement`, og fyll `UL1`…`IL3` der med volt og ampere fra
   inngangsmodulene. Ta ut `Demo` og `FB_GridModel` når du ikke trenger dem lenger.
2. Hver fase må være en ny prøve hvert millisekund. Vanlige analoginnganger er filtrert og for
   trege til dette; bruk innganger for kurver, eller en effektmålermodul som gir ferdige verdier, og
   skriv dem da til `Power`.
3. Still grensene på siden **Plant**: hovedsikringen og forvrengningen.

Med 1 ms er det 20 prøver per periode, så overharmoniske vises til og med den 9. Måleren er laget for å lære
og for å følge med på et anlegg. Den er ikke et klasse A-instrument etter IEC 61000-4-30, og EN 50160
vurderes over en uke med 10-minuttersverdier, ikke i ett øyeblikk. Den beskytter ingenting: en
kortslutning brytes av sikringene.

Kondensatorbatteriet i modellen har med vilje ikke reaktorer: sammen med omformeren kommer det i
resonans, og forvrengningen øker av kondensatorene som skulle hjelpe.

## Laget gjennom MCP-serveren

Prosjektet er laget slik en AI-assistent lager et: hvert program, diagram, bilde, hver alarm og test er
skrevet gjennom `procerion-cli mcp`, og så kontrollert, bygd, testet og simulert på samme måte (se
`docs/MCP.md`). Kildene ligger i `src/`:

- `*.st`, `demo.json` (SFC) og `limits.json` (FBD): programmene
- `setups.mjs`: HMI, alarmer, tracer, skopvisninger, svart boks og tester
- `make.mjs`: lager `PowerQuality.procerion` og opptakene på nytt:

      node templates/16-power-quality/src/make.mjs
