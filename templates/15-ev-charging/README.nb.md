# Elbillading med spotpriser (OCPP)

English: [README.md](README.md)

Et komplett Procerion Runtime-prosjekt som lader elbilen i de billigste timene før
den skal være klar. PLS-en henter spotprisene for i dag og i morgen, planlegger
timene for energien bilen mangler, og gir laderen strømgrensen over OCPP 1.6:
full strøm i en planlagt time, ellers 0 A (pause). Prosjektet har ferdig HMI,
alarmer og en trace.

## Oppskriften

```
hvakosterstrommen.no ──HTTP──▶ datakilden Prices ──▶ FB_PRICE_SERIES (Prices)
                                                            │
             EnergyNeeded, ReadyHour, MaxCurrentA ──▶ FB_PRICE_OPTIMIZER (Plan)
                                                            │ Charge
lader ◀──OCPP 1.6 (ws://PLS:8887/CP1)── OCPP-sentralsystem ◀── Ev1_LimitA
```

1. **Priser.** Datakilden `Prices` henter
   `https://www.hvakosterstrommen.no/api/v1/prices/{date:YYYY/MM-DD}_{PriceArea}.json`
   hver time for to dager (i dag og i morgen) og slår svarene sammen til én serie.
   `{date:…}` er datoen i norsk tid (kildens tidssone), og `{PriceArea}` er
   variabelen `PriceArea` i Main (`NO1` … `NO5`), så prisområdet endres i
   programmet, ikke i adressen. Morgendagens priser kommer ca. kl. 13; før det har
   serien bare i dag. Start, slutt og pris for hver time går til `Prices`
   (`FB_PRICE_SERIES`), som sjekker serien og gir prisen nå.
2. **Plan.** `Plan` (`FB_PRICE_OPTIMIZER`) velger de billigste timene fra nå til
   neste `ReadyHour` (kl. 07) for energien som mangler: `EnergyNeeded` minus det
   bilen har fått i denne økten, med `Phases × 230 V × MaxCurrentA`. Timer på eller
   under `ChargeBelow` tas alltid, timer over `MaxPrice` aldri. Planen lages på
   nytt når prisene, tiden eller en innstilling endres.
3. **Lading.** I en planlagt time er `Ev1_LimitA` lik `MaxCurrentA`, ellers 0 A.
   OCPP-sentralsystemet på PLS-en sender grensen til laderen som en ladeprofil.
   En lader som venter på start, får én fjernstart per tilkobling av bilen.
4. **Lokal tid** kommer fra prisserien: første time starter ved midnatt lokal tid,
   så sommertid følger uten innstilling. Før første serie brukes `UtcOffsetMinutes`.

`Mode` er 0 av, 1 billigste timer, 2 lad nå. Uten priser (ikke internett, eller
serien er brukt opp) lader bilen straks når `ChargeWithoutPrices` er TRUE.

## Ta den i bruk

1. Start → **Elbillading med strømpriser** → Opprett prosjekt.
2. Enheten **Charging** er en Procerion Runtime (PFC200 eller PC). PLS-en må nå
   internett og ha en DNS-server.
3. Sett `PriceArea` i Main (eller på HMI-ets innstillingsside), og laderens
   `MaxCurrentA` og `Phases`.
4. Åpne **OCPP-sentralsystem** under enheten (Utvidelse på PLS-en) og gi det et
   passord: et hemmelighetsnavn i oppsettet, og passordet lagret under
   **Hemmeligheter på PLS-en**. Uten passord kan alle på nettet som kjenner
   laderens id, opptre som den. Hold laderne på et eget nett; sentralsystemet har
   ikke TLS.
5. I laderens OCPP-innstillinger settes sentralsystemet til
   `ws://<PLS-ens adresse>:8887/CP1` (ladepunkt-id `CP1`, samme passord). På en
   Vestel/Malmbergs EVC04 er det i webkonfigurasjonen.
6. Bygg og last opp. Studio installerer OCPP-utvidelsen på PLS-en når den mangler.
7. Åpne visualiseringen **Charging**, eller HMI-gatewayen på PLS-en.

Datakilden kan prøves før noe lastes opp: **Datakilder → Prices → Hent nå fra Studio**
henter fra PC-en og viser verdiene PLS-en ville skrevet.

## Innhold

| Del | Innhold |
| --- | --- |
| Program | `Main` (100 ms task `ChargeTask`) |
| Bibliotek | Energy Prices 0.1.0 (`FB_PRICE_SERIES`, `FB_PRICE_OPTIMIZER`) |
| Datakilde | `Prices`: to dager fra hvakosterstrommen.no, hver time |
| OCPP | Én lader `CP1`, standardvariablene `Ev1_*` |
| HMI | Sidene Lading (tilstand, pris nå, effekt, økt, neste start, klar kl., planlagte timer og kostnad, modus, energi, klar-time), Innstillinger og Alarmer |
| Alarmer | Ingen priser (10 min), laderen frakoblet (2 min), planen gir ikke all energien før bilen skal være klar |
| Trace | Charging: effekt, strømgrense, pris nå og Charge |

## Merknader

- Prisene er spotpriser uten nettleie og avgifter. Med `ChargeBelow` og `MaxPrice`
  kan planen tilpasses egen pris.
- Morgendagens fil gir 404 til den er publisert; kilden beholder da dagene den
  har og henter igjen neste time.
- Planen er per time. En bil som kobles til i en planlagt time, starter straks; en
  bil som kobles til etter siste planlagte time, lader i de billigste timene neste
  natt.
- Flere ladere, eller en grense fra hovedsikringen, kan legges til med
  `FB_EV_POWER_ALLOCATION` fra biblioteket Energy EV.

## Kilder

`src/Main.st` er programmets kilde. `EvCharging.procerion` lages av testen
`template_ev_charging.rs` i Studio; se `templates/README.md`. Testen
`the_cheapest_hours_are_charged_on_the_procerion_runtime` kjører programmet på
runtimen med en fast prisserie og sjekker planen.
