# KNX i Procerion

English: [KNX.md](KNX.md).

Procerion snakker KNX over **KNXnet/IP** (åpen standard): tunneling til et KNX IP-interface eller
en KNX IP-router, eller routing (multicast `224.0.23.12`, port 3671) mellom KNX IP-routere. Alt er
egen kode, skrevet fra de offentlige protokollbeskrivelsene.

WAGO-modulene 753-646/753-1646 bruker WAGOs «Mailbox 2.0», og KNX-delen av den er ikke beskrevet
offentlig. Direkte bruk av modulene er et eget prosjekt senere (ROADMAP). Ifølge manualen kan
753-1646 bare brukes på WAGO-kontrollere (750-8xxx), ikke på feltbuskoblere som 750-362; Studio
viser den bare som et byteområde i «I/O-adresser».

## Deler

- `crates/knx` (`procerion-knx`): adresser, cEMI-telegrammer, datatyper (DPT), KNXnet/IP-rammer,
  tunnelforbindelsen som tilstandsmaskin uten I/O, UDP-klienter og labverktøyet `procerion-knx`.
- `crates/knx-gateway` (`procerion-knx-gateway`): gatewayen mellom KNX og signalbussen, som egen
  prosess på PLS-en.

## Gatewayen

Gatewayen eier én inngangsgruppe på signalbussen (eier `edge.knx`) og leser én utgangsgruppe som
en annen prosess eier, normalt runtimen. Eiernavnet bruker `edge.<instans>` fordi eierlisten i
bussformat v1 er låst; gatewayen er likevel en egen prosess, ikke en del av edge-gatewayen.

- **KNX → buss:** GroupValueWrite og GroupValueResponse på en konfigurert gruppeadresse blir
  signalverdien i inngangsgruppen, publisert med en gang. Gruppen oppfriskes hver `period_ms` og
  får kvaliteten `Bad` når KNX-forbindelsen er nede (verdiene beholdes).
- **Buss → KNX:** utgangsgruppen leses hvert 20. ms. Når et signal endrer seg, skrives det til
  gruppeadressen. Ved oppstart og etter ny oppkobling skrives alle utganger. Ingenting skrives
  når gruppen ikke er `Good` (aldri skrevet, dårlig eller utdatert).
- `read_at_start` sender GroupValueRead ved oppkobling. `answer_reads` svarer på
  GroupValueRead på en utgangsadresse med siste skrevne verdi. `repeat_s` skriver verdien på nytt
  med fast intervall.
- Datatypen (`dpt`) bestemmer bytene på KNX; signalets IEC-type bestemmer verdien på bussen.
  1.x til `BOOL` (eller tall), 5.001 som 0–100 (%), 9.x og 14.x til `REAL`, 7/8/12/13 til
  heltall, 16.x til `STRING`, 10/11/232 som rå bytes til `UDINT`/`DWORD`.

```json
{
  "bus": { "dir": "/dev/shm/procerion-bus/main", "layout": "bus.json" },
  "knx": { "tunnel": "192.168.1.50" },
  "input_group": "KnxIn",
  "inputs": [
    { "signal": "RoomTemp", "address": "1/1/1", "dpt": "9.001", "read_at_start": true },
    { "signal": "Window", "address": "1/1/2", "dpt": "1.019" }
  ],
  "output_group": "KnxOut",
  "outputs": [
    { "signal": "Light", "address": "2/0/1", "dpt": "1.001", "answer_reads": true },
    { "signal": "Setpoint", "address": "2/0/2", "dpt": "9.001", "repeat_s": 600 }
  ]
}
```

`"knx": {"routing": "0.0.0.0"}` bruker routing i stedet (grensesnittets IPv4-adresse, eller
`0.0.0.0`). Stier er relative til konfigurasjonsfilen. `procerion-knx-gateway --config FIL
[--create]`; `--create` lager bussområdene fra layouten (lab uten supervisor).

## Oppsett i Studio (0.985.0)

En enhet med Procerion-runtimen har en **KNX**-rad i prosjekttreet. Fanen har:

- Forbindelse: tunnel (IP-adressen til KNX IP-interfacet, eventuelt med port) eller routing
  (nettverksgrensesnitt), navn og oppdateringstid for inn- og utgruppen.
- Punktliste: signalnavn, gruppeadresse, datatype (fritt felt eller liste over vanlige typer),
  IEC-type (følger datatypen), retning (Inn = KNX → PLS, Ut = PLS → KNX), valg (les ved start;
  svar på lesing og gjentak for utganger) og beskrivelse.
- **Importer fra ETS …**: gruppeadresse-eksporten fra ETS som CSV (komma, semikolon eller tab)
  eller XML. Navn blir signalnavn (æøå → ae/oe/aa), `DPST-9-1` blir `9.001`. Hoved- og
  midtgrupper, adresser som finnes fra før og dubletter hoppes over; adresser uten datatype
  meldes. Alt kommer inn som innganger; retningen settes etterpå.
- Feilliste som må være tom før oppsettet kan genereres, og forhåndsvisning av de genererte
  filene.
- **Eksporter oppsett …** skriver til en mappe:
  - `bus.json`: KNX-gruppene til signalbussen (inn: eier `edge.knx`; ut: `runtime`;
    `stale_ms` = 3 × periode, minst 3 runtime-sykluser).
  - `knx-gateway.json`: oppsettet til `procerion-knx-gateway`.
  - `runtime-bus.json`: `bus`-delen til runtimens konfigurasjon, med bindinger til
    `MainInstance.Knx_<signal>` og kvalitet/alder for inngruppen.
  - `knx-main-var.st`: deklarasjonene som limes inn i Main sin VAR-blokk.

Oppsettet lagres i prosjektfilen per enhet (prosjektskjema 14).

Hvorfor variabler i Main og ikke en GVL per gruppe (som SIGNALBUSS.md beskriver): STruC++ 0.7.0
tar ikke med `VAR_GLOBAL` i variabeltabellen (`debug-map.json`), så runtimen kan ikke binde
signaler til globale variabler ennå. Bindingene går derfor til programinstansen, som er testet.

## Testet

- Enhetstester for adresser, cEMI, DPT (2-byte flyttall mot spesifikasjonens eksempler),
  KNXnet/IP-rammer og tunnelen (kvittering, gjentak, heartbeat, gjenoppkobling, rekkefølge).
- `crates/knx/tests/loopback.rs`: UDP-klienten mot et simulert KNX IP-interface.
- `crates/knx-gateway/tests/gateway.rs`: gateway-prosessen mot et simulert interface og en buss i
  en midlertidig mappe (lesing ved start, KNX-skriving inn på bussen, endringer ut på KNX, svar på
  lesing). 60 av 60 kjøringer bestått.
- Studio: `knx_setup`-testene (generering, feil, ETS-import CSV/XML, eksport, prosjektskjema 14,
  tegning av fanen) og en kontrakttest der `procerion-bus` og gatewayen leser det Studio genererer.
- PFC200 (20.11.2026): ARM-binærene starter, gatewayen lager bussområdene og forsøker å koble
  opp. Ikke testet mot ekte KNX-utstyr ennå.

Windows: en blokkerende UDP-lesing som får tidsavbrudd etterlater socketen i en ubestemt tilstand,
og et datagram som kommer akkurat da kan gå tapt. Klienten bruker derfor ikke-blokkerende lesing
på Windows; på Linux brukes lesetidsavbrudd.

## Deploy fra Studio (0.986.0, runtime v0.4.0)

1. KNX-fanen: **Sett inn i Main** legger de manglende `Knx_*`-variablene inn i Main sin VAR-blokk
   (eller en ny etter PROGRAM-linjen), gjennom ST-editoren så Angre virker.
2. Bygg: Studio stopper bygget med en tydelig melding hvis KNX-oppsettet har feil eller Main
   mangler variabler. Ellers sendes `bus.json`, `bus-bindings.json` og `knx-gateway.json` med
   bygget (plugin-API v1.8), og adapteren legger dem i programpakken.
3. Opplasting: runtimen lager bussområdene, bytter program og buss samlet og starter
   `procerion-knx-gateway` (se PROCERION-RUNTIME.md, «Bussoppsett i programpakken»).

På PFC-en må `procerion-knx-gateway` ligge ved siden av `procerion-runtime`. En eldre adapter
eller runtime avviser bygget eller pakken med en melding om å oppdatere.

`scripts/procerion-pfc200-deploy.ps1 -Address <IP> [-Kbus]` krysskompilerer runtimen og gatewayen,
stopper runtimen som kjører, installerer begge i `/home/procerion` og starter runtimen i
bakgrunnen (logg i `runtime.log`, stopp med `stop.sh`). Se PROCERION-RUNTIME.md.

## Gateway-status i Studio (0.987.0, runtime v0.4.1)

KNX-fanen viser «KNX-gateway på PLS-en»: kjører (med antall omstarter), startes på nytt (med
hvorfor den stoppet), kjører ikke (ingen KNX-program lastet opp) eller ukjent (ikke tilkoblet).
Fanen spør runtimen om status hvert 5. sekund mens den er åpen. Statuslinjen varsler når gatewayen
startes på nytt. Runtimen melder tilstanden i status (`services`, plugin-API v1.9).

## Gjenstår

- Test mot ekte KNX IP-interface/-router (testplanen).
- GVL per gruppe når STruC++ tar med globale variabler i variabeltabellen.
- Supervisoren overtar oppstarten av gatewayen.
