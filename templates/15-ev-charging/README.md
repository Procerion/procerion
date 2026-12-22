# EV charging with spot prices (OCPP)

Norsk: [README.nb.md](README.nb.md)

A complete Procerion Runtime project that charges an electric car in the cheapest
hours before it must be ready. The PLC fetches today's and tomorrow's spot prices,
plans the hours for the energy the car still needs, and gives the charger its
current limit over OCPP 1.6: the full current in a planned hour, 0 A (a pause)
otherwise. It opens with a ready HMI, alarms and a trace.

## The recipe

```
hvakosterstrommen.no ──HTTP──▶ data source Prices ──▶ FB_PRICE_SERIES (Prices)
                                                            │
             EnergyNeeded, ReadyHour, MaxCurrentA ──▶ FB_PRICE_OPTIMIZER (Plan)
                                                            │ Charge
charger ◀──OCPP 1.6 (ws://PLC:8887/CP1)── OCPP central system ◀── Ev1_LimitA
```

1. **Prices.** The data source `Prices` fetches
   `https://www.hvakosterstrommen.no/api/v1/prices/{date:YYYY/MM-DD}_{PriceArea}.json`
   every hour for two days (today and tomorrow) and joins the two answers into one
   series. `{date:…}` is the date in Norwegian time (the time zone of the source),
   and `{PriceArea}` is the variable `PriceArea` in Main (`NO1` … `NO5`), so the
   price area is changed in the program, not in the address. Tomorrow's prices
   come at about 13:00; until then the series has only today. The start, end and
   price of each hour go into `Prices` (`FB_PRICE_SERIES`), which checks the
   series and gives the price now.
2. **Plan.** `Plan` (`FB_PRICE_OPTIMIZER`) picks the cheapest hours between now
   and the next `ReadyHour` (07:00) for the energy still missing:
   `EnergyNeeded` minus what the car has taken in this session, at
   `Phases × 230 V × MaxCurrentA`. Hours at or below `ChargeBelow` are always
   taken, hours above `MaxPrice` never. The plan is made again whenever the
   prices, the time or a setting change.
3. **Charging.** In a planned hour `Ev1_LimitA` is `MaxCurrentA`, otherwise 0 A.
   The OCPP central system on the PLC sends the limit to the charger as a
   charging profile. A charger that waits for a start gets one remote start per
   plug-in.
4. **Local time** comes from the price series: its first hour starts at local
   midnight, so summer time follows without a setting. Before the first series
   `UtcOffsetMinutes` is used.

`Mode` is 0 off, 1 cheapest hours, 2 charge now. Without prices (no internet,
or the series has run out) the car charges at once when `ChargeWithoutPrices`
is TRUE.

## Put it to work

1. Start → **EV charging with electricity prices** → Create project.
2. Add the PLC: the device **Charging** is a Procerion Runtime (PFC200 or a PC).
   The PLC needs a route to the internet and a DNS server.
3. Set `PriceArea` in Main (or on the HMI settings page), and the charger's
   `MaxCurrentA` and `Phases`.
4. Open **OCPP central system** under the device (Extension on the PLC) and give
   it a password: a secret name in the setup, and the password saved under
   **Secrets on the PLC**. Without a password anyone on the network who knows
   the charger's id can act as it. Keep the chargers on a network of their own;
   the central system has no TLS.
5. In the charger's OCPP settings set the central system to
   `ws://<the PLC's address>:8887/CP1` (charge point id `CP1`, the same
   password). For a Vestel/Malmbergs EVC04 this is in its web configuration.
6. Build and upload. Studio installs the OCPP extension on the PLC when it is
   missing.
7. Open the visualization **Charging**, or the HMI gateway on the PLC.

The data source can be tried before anything is uploaded: **Data sources →
Prices → Fetch now from Studio** fetches from your PC and shows the values the PLC would
write.

## What is in the project

| Part | Content |
| --- | --- |
| Program | `Main` (100 ms task `ChargeTask`) |
| Library | Energy Prices 0.1.0 (`FB_PRICE_SERIES`, `FB_PRICE_OPTIMIZER`) |
| Data source | `Prices`: two days from hvakosterstrommen.no, every hour |
| OCPP | One charger `CP1`, the standard variables `Ev1_*` |
| HMI | Pages Charging (state, price now, power, session, next start, ready at, planned hours and cost, mode, energy, ready hour), Settings and Alarms |
| Alarms | No prices (10 min), charger offline (2 min), the plan cannot give all the energy before the car must be ready |
| Trace | Charging: power, current limit, price now and Charge |

## Notes

- The prices are spot prices without grid tariff and taxes. With `ChargeBelow`
  and `MaxPrice` the plan can be adjusted to your own price.
- Tomorrow's file gives 404 until it is published; the source then keeps the
  days it has and fetches again in the next hour.
- The plan is per hour. A car that is plugged in during a planned hour starts
  at once; one plugged in after the last planned hour charges in the cheapest
  hours of the next night.
- Several chargers, or a limit from the main fuse, can be added with
  `FB_EV_POWER_ALLOCATION` from the library Energy EV.

## Sources

`src/Main.st` is the source of the program. `EvCharging.procerion` is generated
from it by the test `template_ev_charging.rs` in Studio; see `templates/README.md`.
The test `the_cheapest_hours_are_charged_on_the_procerion_runtime` runs the
program on the runtime with a fixed price series and checks the plan.
