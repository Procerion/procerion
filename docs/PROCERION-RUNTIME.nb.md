# Procerion-runtime

English: [PROCERION-RUNTIME.md](PROCERION-RUNTIME.md).

Status: steg 3a, 3b og 3c 17.11.2026, kjører på PC. Kode i `crates/procerion-runtime` og adapteren i `plugins/procerion`.
Studio bygger, laster opp og overvåker programmer. Arkitekturen står i
[PLS-PROSESSER.md](PLS-PROSESSER.md), og signalbussen i [SIGNALBUSS.md](SIGNALBUSS.md).

## Kjøremotor: STruC++ nå, egen compiler senere

Besluttet 17.11.2026. Første versjon kjører ST-programmer som STruC++ 0.7.0 har oversatt til C++.
Procerions egen ST-compiler i Rust utvikles senere mot **samme programgrensesnitt** og tar over
når den dekker nok av ST. Scan-løkken, prosessbildet, bussen og plugin-API-et ser bare
grensesnittet og trenger ingen endring når compileren byttes.

Vurderte alternativer: IronPLC kan ennå ikke kjøre programmer. RuSTy krever LLVM og har
LGPL/GPL-lisenser.

## Programgrensesnittet

Et kompilert program er et delt bibliotek (`program.dll` / `libprogram.so`) som eksporterer
C-funksjonene i [`abi/procerion_program.h`](../crates/procerion-runtime/abi/procerion_program.h)
(MIT, ABI-versjon 1):

| Funksjon | Hva |
|---|---|
| `procerion_program_abi` | Må returnere 1. Runtimen avviser andre versjoner. |
| `procerion_program_identity` | Byggets identitet. Må stemme med variabeltabellen. |
| `procerion_task_count`, `_info`, `_run` | Oppgavene med navn og intervall. Kjør én oppgave. |
| `procerion_threaded`, `procerion_task_priority`, `_run_at`, `_located` | Valgfrie (runtime v0.18.0): bygget for flere tråder, oppgavens prioritet, kjør med TIME() satt, oppgavens lokaliserte variabler. |
| `procerion_event_tasks` | Valgfri (runtime v0.20.0): `OPPGAVE=VARIABEL;` for hver oppgave deklarert med `SINGLE := VARIABEL`. Toolchainen leser TASK-deklarasjonene (STruC++ godtar SINGLE, men bruker den ikke) og sjekker mot variabeltabellen at variabelen finnes og er BOOL. |
| `procerion_bus_task` | Valgfri (runtime v0.19.0): navnet på busscyklus-oppgaven. Toolchainen legger den til når kilden har linjen `// procerion:bus_task NAVN` (Studio skriver den foran CONFIGURATION). |
| `procerion_located_count`, `_info` | Variabler med `AT %I…/%Q…/%M…`, med peker til lagringen. |
| `procerion_variable_read`, `_write` | Les og skriv en variabel etter (tabell, element) i variabeltabellen. |

Uten flere tråder skjer alle kall fra scan-tråden; med en tråd per oppgave kalles hver oppgave bare fra sin tråd (se under). For STruC++ lages biblioteket av de genererte kildene pluss
[`abi/strucpp_glue.cpp`](../crates/procerion-runtime/abi/strucpp_glue.cpp), og variabeltabellen er
`debug-map.json` fra STruC++.

**Lisens.** STruC++ er GPL-3.0, men brukes bare som byggeverktøy i en egen prosess.
Kjøretidsheaderne som havner i programmet, har STruC++ Runtime Library Exception, så
programbiblioteket kan ha hvilken som helst lisens. Limkoden og headerne i `abi/` er under MIT eller
Apache-2.0, som runtimen (se [LICENSING.md](../LICENSING.md)), og ingen av dem lenker mot STruC++. Zig (MIT) er byggeverktøy for Linux-mål. libc++ og libunwind, som Zig lenker
statisk inn i programbiblioteket, er Apache-2.0 med LLVM-unntaket, og det unntaket krever ikke
noe ved distribusjon av ferdige binærfiler. rcgen (MIT/Apache-2.0) lager TLS-sertifikatene.

## Bygging av et program

`toolchain::Toolchain::build` gjør dette:

1. `node scripts/compile-openplc.mjs` med STruC++ lager C++ og `debug-map.json`, med samme
   oppgave- og konfigurasjonsoppsett som for OpenPLC.
2. Grensesnitt-headeren og limkoden legges ved.
3. En C++-kompilator lager biblioteket:
   - **Windows:** `zig c++` (Zig 0.17.1) med målet `x86_64-windows-gnu` (runtime v0.69.0,
     adapter 0.10.0). Biblioteket eksporterer bare C-funksjoner, så runtimen laster det som en
     vanlig DLL. Visual C++ brukes bare når `PROCERION_VCVARS` peker på `vcvars64.bat`
     (`cl /std:c++17 /O2 /EHsc /LD /utf-8`): den er ikke GPL-forenlig, og om STruC++ sitt
     runtimeunntak dekker et program bygd med den, må egen juridisk rådgiver vurdere før det
     gis videre (se LICENSING.md).
     MSYS-g++ i OpenPLC-installasjonen gir DLL-er som er avhengige av `msys-2.0.dll`, og brukes
     derfor ikke.
   - **Linux på maskinen selv:** `g++ -std=c++17 -O2 -shared -fPIC` (`PROCERION_CXX`). Ikke prøvd
     ennå.
   - **PFC200 og andre Linux-mål fra Windows:** `zig c++` (Zig 0.17.1, MIT) med målet
     `arm-linux-gnueabihf.2.28` og ARMv7-A med VFPv3/NEON. libc++ lenkes statisk, så biblioteket
     trenger bare glibc 2.16 eller nyere på enheten. Se «WAGO PFC200».

## Scan-løkken

Hvert scan, på en fast syklus med absolutte tidsfrister:

1. I/O-adapteren fyller inngangsområdet i prosessbildet.
2. Grupper på bussen som runtimen leser, kopieres inn i programvariablene, sammen med kvalitet,
   alder og generasjon hvis det er bundet.
3. Oppgaver som skal kjøre i dette scanet: innganger og markører kopieres til programmets
   lokaliserte variabler, oppgaven kjører, og utganger og markører kopieres tilbake.
4. I/O-adapteren får utgangsområdet.
5. Grupper runtimen eier, publiseres når en verdi er endret eller perioden er gått.

Grunnsyklusen er den korteste oppgaveintervallen (eller `cycle_ms`), og hver oppgave kjører
hvert n-te scan etter sitt intervall. Et scan som går over syklusen, telles som overløp, og neste
starter med en gang. Status: antall scan, overløp, siste og lengste scantid, største
forsinkelse ved start (jitter), og hver oppgave med intervallet programmet ber om og hvor ofte den
kjøres (`tasks`: `interval_ns`, `every`). `cycle_ns` er grunnsyklusen, ikke oppgavens intervall.
**TIME()** (runtime v0.18.0): oppgaven får tiden siden programmet ble lastet, satt når den slippes
(`procerion_task_run_at`), så TON, TOF og TP virker. Før v0.18.0 stod TIME() på 0, og bibliotekene
tok derfor syklustiden som inngang (`CycleTime`).

### En tråd per oppgave (runtime v0.18.0)

Et program med flere oppgaver, bygget med `STRUCPP_THREADED` (alle bygg fra v0.18.0: lås per global
variabel, TIME() per tråd), får en tråd per oppgave, som i CODESYS:
- Hver tråd venter på sin egen frist med sitt eget intervall. På Linux får den `SCHED_FIFO`
  `realtime_priority` minus oppgavens `PRIORITY` (0 er mest presserende; 55 og P0/P5 gir 55/50),
  så en rask oppgave avbryter en treg også på én kjerne.
- **Busscyklus-oppgaven** er den Studio har valgt (runtime v0.19.0, `procerion_bus_task`), ellers
  den med kortest intervall (så mest presserende, så første), som når CODESYS ikke har fått oppgitt en. Den leser inngangene og bussen før sin kjøring, skriver
  utgangene og bussen etter, og svarer på lesing og skriving (Watch, force, HMI).
- Prosessbildet deles under en kort lås. Før en kjøring henter oppgaven inngangene og markørene til
  sine egne lokaliserte variabler og de globale (`VAR_GLOBAL … AT`); etter kjøringen legger den
  tilbake sine utganger, og bare de markørene og globale variablene den har endret, så to oppgaver
  ikke skriver over hverandre. Programmet kjøres uten runtimens lås.
- **Prioritetsarv** (runtime v0.19.0): på Linux er låsen en pthread-mutex med
  `PTHREAD_PRIO_INHERIT`. En treg oppgave som holder den mens en rask venter, kjører med den raskes
  prioritet til den slipper, så en oppgave med prioritet midt imellom ikke kan holde den raske igjen.
  STruC++-låsene per global variabel er vanlige `std::mutex` og holdes bare under én tilgang.
- Status: `threads` (1 = én scan-tråd), `bus_task`, og per oppgave `period_ns`, `priority`,
  `runs`, `overruns`, `last_ns`, `max_ns`, `max_jitter_ns`, `recent_max_ns` og `watchdog_ns`.
  De samlede tallene (`scans`, `max_ns` …) er busscyklus-oppgavens.
- Vakten gjelder per oppgave, med grense `watchdog_ms` eller ti av oppgavens intervaller (minst
  100 ms). En oppgave som henger, settes til normal prioritet; overbelastning stopper alle
  oppgavene og slår av utgangene.
- **Oppgavetyper** (runtime v0.20.0), som i CODESYS:
  - *Syklisk* – `TASK T(INTERVAL := T#10ms, PRIORITY := 0);`
  - *Event* – `TASK T(SINGLE := Main_1.Start, PRIORITY := 2);` kjører én gang ved hver stigende
    flanke på BOOL-variabelen (en global eller `Instans.Variabel`). Tråden ser på variabelen hvert
    millisekund under den korte låsen.
  - *Freewheeling* – `TASK T(PRIORITY := 20);` (verken INTERVAL eller SINGLE) kjører igjen så snart
    forrige kjøring er ferdig, etter 1 ms pause. Gi den lav prioritet (høyt tall).
  - Event- og Freewheeling-oppgaver har `period_ns` 0 i status, ingen overlastvakt (de har ingen
    frist) og vakt på 1 s per kjøring når `watchdog_ms` ikke er satt. Busscyklus-oppgaven er aldri
    en Event-oppgave; uten sykliske oppgaver blir det den første Freewheeling-oppgaven.
  - Et program med én Event- eller Freewheeling-oppgave kjører også med egen tråd per oppgave.

Et program med én oppgave, eller et eldre bygg, kjører som før på én scan-tråd.

`cycle_ms` låser grunnsyklusen også når et nytt program lastes opp; uten den følger grunnsyklusen
programmet, så et nytt intervall fra Studios oppgavekonfigurasjon virker ved neste opplasting. På Linux kan scan-tråden be om `SCHED_FIFO` (`realtime_priority`).
Da låses også minnet med `mlockall`, og status viser `SCHED_FIFO 40, memory locked`. Scan-tråden
venter med `clock_nanosleep` på en absolutt frist på `CLOCK_MONOTONIC`.

Tidsmål i status, der første scan etter en start holdes utenfor fordi den berører det nylastede
programmet for første gang:
- `max_ns` og `max_jitter_ns`: lengste scantid og største forsinkelse siden start.
- `recent_max_ns` og `recent_jitter_ns`: det samme for de siste 10–20 sekundene.
- `jitter_below_us` og `jitter_counts`: antall scan som startet mindre enn 10, 20, 50, 100, 200,
  500 og 1000 µs for sent, og til slutt resten.

Scanen kopierer bare den delen av inn- og utgangsområdet som programmets adresserte variabler
bruker, ikke hele bildet på 64 KB.

### Vakt (watchdog)

Med `SCHED_FIFO` kan et program som henger i en løkke, eller som aldri gir pause mellom scanene,
sulte ut alt med lavere prioritet: nettverk, SSH og resten av systemet. På WAGO PFC200 er kjernens
sikring slått av (`sched_rt_runtime_us = -1`), så runtimen har sin egen vakt. Grensen er
`watchdog_ms` i konfigurasjonen, med ti sykluser som standard, men minst 100 ms.

Vakten reagerer på to måter:
- **En scan kjører lenger enn grensen.** Vakttråden, som har prioritet én over scan-tråden,
  slår først av utgangene gjennom I/O-adapteret (`IoAdapter::emergency_off`, simulert I/O og
  K-bus; adapteret skriver deretter ingen utganger før løkka startes igjen). Så flytter den
  scan-tråden til vanlig prioritet med nice 19. Da får nettverk og SSH CPU-tid igjen.
  Tråden kan ikke stoppes trygt, så runtimen må startes på nytt. Start, stopp, lesing og
  opplasting avvises så lenge scanen henger.
- **Scanene går over syklusen uten pause lenger enn grensen.** Scan-tråden slår av utgangene og
  stopper selv. Programmet kan deretter leses, startes eller byttes.
- **Feil i programkoden (v0.38.0).** En tabellindeks utenfor grensene eller et metodekall gjennom
  et grensesnitt som er `NULL` kaster et C++-unntak i programmet. Limkoden
  (`strucpp_glue.cpp`) fanger det i taskfunksjonene, avslutter tasken der og gir meldingen
  gjennom `procerion_take_fault`. Skanneløkka (eller task-tråden) skriver da nuller til
  utgangene i stedet for bildet og stopper alle tasks: `program fault in task MAINTASK: Array
  index out of bounds.` Før v0.38.0 tok unntaket ned hele runtime-prosessen («Rust cannot catch
  foreign exceptions»). Fra v0.39.0 gjør omskrivingen før STruC++ (`scripts/st-rewrite.mjs`)
  `a / b`, `a MOD b`, `DIV(a, b)` og `MOD(a, b)` i programkroppene om til `PROCERION_DIV`/
  `PROCERION_MOD` (`abi/procerion_std.hpp`): heltallsdivisjon med null kaster unntak og stopper
  programmet på samme måte («Integer division by zero»), `MOD` med null gir 0 som standarden sier,
  minste negative verdi delt på −1 blir negert uten felle, og REAL MOD er `fmod`. En divisor som
  er et tall ulikt 0, og deklarasjoner (tabellgrenser, startverdier), skrives ikke om.

I alle tilfeller blir tilstanden `ERROR`, og årsaken vises i status (`fault`) og i terminalen.
Den skrives også til `programs/halted.txt`. Etter en omstart startes ikke programmet automatisk
før det startes fra Studio eller et nytt program lastes opp. Begge deler sletter filen.

Med K-bus stopper også busssyklusene når scanen henger, og modulene beholder siste utganger.
DAL-vakten (satt til samme grense og trigget hver scan) slår dem ikke av på 750-8212: den
melder bare en hendelse (`CommonEvent_WatchdogTriggered`). Derfor slår runtimens vakttråd av
utgangene (v0.3.6). Skanne-tråden holder bussen bare under lesing og skriving, så vakttråden
får den; henger scanen i selve busskallet, gir den opp etter 50 ms og sier det i `fault`.
Dør hele runtime-prosessen, slår ingenting av utgangene (ikke testet).

Testprogram: `examples/st/WatchdogTest.st` (`Mode` 1 gir en scan som henger, 2 gir overbelastning),
og `examples/st/KbusWatchdogTest.st` for K-bus på labnoden.

## I/O

`io::IoAdapter` har to kall: fyll innganger, ta imot utganger. I tillegg får adapteren beskjed
når scan-løkka starter (med vaktgrensen) og stopper, og den teller feil (`io_errors` i status).

- **Simulert** (`"io": {"kind": "simulated"}`): I/O i minnet. Den venter aldri: er håndtaket
  opptatt, brukes forrige innganger.
- **K-bus** (`"io": {"kind": "kbus"}`, `kbus::KbusIo`): WAGO PFC200 gjennom kontrollerens DAL
  (`libdal.so`), med crate-en `wago-dal`. Se «K-bus» under PFC200.
- **Modbus TCP-kobler 750-362** (runtime v0.5.0, `modbus_io::ModbusIo`):
  `"io": {"kind": "modbus", "address": "192.168.10.225:502", "unit": 1, "cycle_ms": 10,
  "timeout_ms": 200, "watchdog_ms": 500}` (bare `address` er påkrevd). Prosessbildet er
  koblerens eget, samme oppsett som K-bus: ordmoduler (analoge og komplekse) først i
  plassrekkefølge, så digitale bit pakket. Register n er `%IWn`/`%QWn` (lav byte først), så
  modulbibliotekene virker uendret. En egen I/O-tråd skriver utgangene (FC16 fra register 0) og
  leser inngangene (FC04 fra register 0) hver `cycle_ms`; scan venter aldri på nettet.
  Størrelsene leses fra kobleren (0x1022–0x1025, ett register per forespørsel). Ved brudd
  beholder inngangene siste verdi, feilen telles i `io_errors` (første logges) og tråden kobler
  til igjen (100 ms → 2 s).
  **Tidsavbrudd** (v0.24.1): kommer ikke svaret innen `timeout_ms`, prøves utvekslingen én gang
  til på samme forbindelse. Et sent svar på den første forespørselen hoppes over på
  transaksjonsnummeret. Svarer kobleren da, er det ingen feil. Først et nytt tidsavbrudd, eller en
  annen feil, telles og gir ny tilkobling. Loggen sier «no answer within 200 ms» i stedet for
  «Resource temporarily unavailable (os error 11)».
  **Vakthund:** koblerens Modbus-vakthund (manual 750-362, 0x1000–0x100A) stoppes, settes til
  `watchdog_ms` med bare FC16 i masken (0x1001 = 0x8000) og startes med en ny verdi i 0x1003
  (forrige verdi leses først; den må endres). Dør runtimen eller nettet, slår kobleren av alle
  utganger selv; i «Standard»-modus avvises da prosessdata med unntak 4 til vakthunden startes
  igjen, også for andre mastere. Runtimen starter den igjen ved neste skriving, og stopper den
  (0x1008 = 0xAA55) etter å ha skrevet nuller når den avsluttes. `watchdog_ms: 0` lar
  vakthunden være.
  **Labtest 20.11.2026** (runtime på PC mot 192.168.10.225): 7 inn- og 1 utord, `io_errors` 0,
  utgangene på plass 3 blinket (tilbakelesing 0x0200 vekslet 1/2), `%IW0` = 3 (750-466) og
  `%IW6` = de digitale inngangene. `kill` av runtimen: vakthunden gikk ut etter ca. 0,5 s
  (0x1006 = 2) og prosessdata ble avvist; neste start stoppet den igjen. NB: en annen master
  (OpenPLC-blinken fra 1.11.) skriver fortsatt utgangene på denne kobleren (stoppet senere).
  **Labtest 2 (20.11.2026)**, 753-1646 i stedet for tredje 750-466 på plass 10: kobleren melder
  192 ordbit ut / 256 inn, runtimen «17 input and 13 output words», `io_errors` 0. DO på plass 3
  (`%QX24.0`, register 12) blinket, `%IW0`/`%IW2` = 750-466, KNX-bytene `%IB8`/`%IB9` =
  72/50 (samme som rådata), digitale innganger `%IW16`. KNX-utgangsbytene ble stående på 0.
- **Koblerens modulliste (v0.7.0):** ved hver tilkobling leser runtimen modullisten (0x2030–0x2033)
  og størrelsene (0x1022–0x1025) og melder dem i statusen (plugin-API v1.11): i `io` når
  kobleren er egen I/O, i `remote_io` for koblerne ved siden av. Svarer ikke kobleren på
  modullisten, går den likevel (loggen sier fra). Labtest 21.11.2026: 750-8212 med K-bus og
  750-362 i eget område, alle ti modulene meldt (`the_lab_pfc_runs_its_kbus_and_a_coupler`).
- **Flere I/O-kilder (v0.6.0, `remote_io`):** runtimens egen kilde (simulert eller K-bus) har
  bildet fra byte 0, og hver kobler sin egen del: `input_offset`/`output_offset` i byte, så
  register n på en kobler med 1000 blir `%IW(500 + n)`. Koblerne kommer fra programpakken
  (`io.json`, sendt av Studio ved deploy) eller, når pakken ikke har noen, fra `remote_io` i
  konfigurasjonen:
  `{"format": 1, "remote": [{"kind": "modbus", "address": "192.168.10.225:502", "unit": 1,
  "watchdog_ms": 500, "input_offset": 1000, "output_offset": 1000}]}`. Forskyvningene må være
  over 0 og vokse fra kobler til kobler; en kobler eier bildet fram til neste. En deploy bytter
  koblerne sammen med programmet mens løkka står (de gamle skriver nuller og stopper vakthunden),
  og bare når de er endret; en tom liste lukker dem. Ved oppstart brukes det lagrede programmets
  `io.json`. `io` med `"kind": "modbus"` (kobleren som egen kilde fra byte 0) virker som før.
  **Labtest 21.11.2026:** 750-8212 med K-bus og 750-362 samtidig, program krysskompilert med
  `io.json` og lastet opp gjennom adapteren: DO1 på plass 3 på kobleren slått på fra
  `%QX1024.0`, 750-466 lest på `%IW500` (3), K-bus `%IW0` lest samtidig; et program med tom
  liste slapp kobleren og utgangen gikk av (`plugins/procerion/tests/deploy.rs`,
  `the_lab_pfc_runs_its_kbus_and_a_coupler`; på PC: `a_deploy_brings_its_couplers`).
  Bekreftet fra Studio samme dag: Blink med koblervariablene i GVL-en `IO_R1`, DO1 på kobleren
  følger DI1.
- **Adresser (v0.5.0):** tallet i `%IW`/`%QW`/`%MW`, `%ID`, `%IL` teller enheter av
  bredden, som i IEC 61131-3 og CODESYS: `%IW6` = `%IB12`, `%MD2` = `%MB8`
  (`program::Located::offset`). Før v0.5.0 ble tallet brukt som byteadresse (`%IW6` = `%IB6`);
  programmer som brukte ord- eller dobbeltordadresser på den måten må endres. Bit- og
  byteadresser er uendret.
- PLCnext Axioline («vertsbuffer») kommer som eget adapter.

## Konfigurasjon

Filen settes opp én gang per runtime. Programmene kommer fra Studio (se «Deploy»); `program` er
for tester og utvikling uten Studio. Relative stier gjelder fra filens mappe.

```json
{
  "programs_dir": "programs",
  "control": { "listen": "0.0.0.0:7400", "tls": { "certificate": "tls/server.pem", "key": "tls/server.key" } },
  "cycle_ms": 10,
  "io": { "kind": "simulated" },
  "realtime_priority": 80,
  "bus": {
    "dir": "bus",
    "layout": "bus.json",
    "bindings": [
      { "group": "Tank", "signal": "Level", "variable": "MainInstance.Level" },
      { "group": "Plant", "signal": "Doubled", "variable": "MainInstance.Doubled" }
    ],
    "status": [
      { "group": "Tank", "quality": "MainInstance.TankQuality", "age_ms": "MainInstance.TankAge" }
    ]
  }
}
```

En binding kobler ett skalart bussignal til en programvariabel av samme IEC-type. Retningen
følger gruppens eier: grupper eid av `runtime` publiseres, alle andre leses. STRING og tabeller
kan ikke bindes ennå. Statusvariabler må være heltall: kvalitet 0 init, 1 good, 2 bad, 3 stale.

```
procerion-runtime --config runtime.json [--scans N [--read PATH,PATH...]]
```

`--read` skriver verdiene til de oppgitte variablene etter siste scan, i JSON sammen med
status (tall for heltall og BOOL, ellers bytene). Brukes til labtester uten Studio.

### RETAIN og PERSISTENT (runtime v0.21.0)

`VAR RETAIN`, `VAR PERSISTENT`, `VAR RETAIN PERSISTENT` og `VAR_GLOBAL RETAIN` beholder verdiene
sine over omstart, strømbrudd, oppdatering av runtimen og ny opplasting. STruC++ slår PERSISTENT
sammen med RETAIN og merker variablene i variabeltabellen (`"retain": true`, arvet inn i en
`VAR RETAIN`-instans av en funksjonsblokk; `NON_RETAIN` melder et medlem ut). Runtimen:

- skriver verdiene tilbake før programmet kjører første gang etter oppstart;
- tar dem med fra det gamle programmet ved en opplasting, for hver variabel med samme sti og
  type (en endret type starter på startverdien, og loggen sier hvilke). Slik oppfører RETAIN seg
  som PERSISTENT i CODESYS: verdiene overlever også et endret program;
- lagrer dem i `retain.json` (i `programs_dir`), skrevet til en midlertidig fil og omdøpt, så
  et strømbrudd under skriving etterlater de forrige verdiene.

Hver skriving sliter på kontrollerens NAND-flash, så filen skrives bare når en verdi er endret,
høyst én gang per `interval_ms`, og ved stopp, opplasting, oppdatering og SIGTERM/Ctrl+C (da
stopper runtimen programmet med utgangene av, lagrer og avslutter). Et strømbrudd taper høyst
siste intervall.

```json
"retain": { "enabled": true, "path": "/media/sd/procerion", "interval_ms": 10000 }
```

- `enabled: false` slår RETAIN av: ingenting skrives eller hentes.
- `path`: en mappe (filen heter da `retain.json`) eller en fil, for eksempel på SD-kort eller
  USB-pinne i stedet for den interne flashen.
- `interval_ms`: korteste tid mellom to skrivinger mens programmet kjører (standard 10 000,
  minst 1 000); `0` skriver bare ved stopp, opplasting, oppdatering og avslutning.

«Nullstill RETAIN» (runtime v0.59.0, plugin-API v1.30): `runtime.retain.reset` (bare en brukers
pålogging, ikke HMI-gatewayens) godtas bare når programmet er stoppet. Runtimen laster det
installerte programmet på nytt fra en fersk kopi av biblioteket (`reset-<ms>-<navn>` i
programmappen; et bibliotek som lastes igjen under samme navn, beholder variablene sine), slik at
alle variabler får startverdiene, også RETAIN og PERSISTENT, sletter `retain.json` og lar
programmet stå stoppet. Svaret er `{retained}` (antall RETAIN-/PERSISTENT-variabler). Studio:
«Nullstill RETAIN …» i Runtime-kortet, med bekreftelse.

Senere: WAGOs batteriløse retain-minne på PFC200 (ingen slitasje).

**Labtest (venter, egen labrunde):** testet på PC med STruC++ (`tests/retain.rs`), ikke på PFC200.

1. Oppdater PFC-en til runtime v0.21.0 fra Studio.
2. Legg `VAR_GLOBAL RETAIN Teller : DINT; END_VAR` i en GVL og `Teller := Teller + 1;` i Main.
   Bygg, last opp og følg `Teller` i Watch.
3. Telleren skal fortsette der den var etter hver av disse:
   - Stopp og Start fra Studio;
   - ny opplasting med en liten endring i koden;
   - «none» → CODESYS → «none» i WBM (init-skriptet sender SIGTERM og starter på nytt);
   - strømbrudd (kan mangle opptil `interval_ms`, standard 10 s).
4. `runtime.log`: `retain: N value(s) restored (start)` / `(deploy)`, `ending; … saved` ved
   SIGTERM, og statuslinjer bare hvert 5. minutt.
5. Endre typen på en RETAIN-variabel og last opp: den starter på startverdien, og loggen nevner den.
6. `"retain": {"enabled": false}` i `runtime.json`: ingen `retain.json`, verdiene nullstilles ved
   omstart. `"path"` til SD-kort: filen havner der.

### Modbus TCP-server (runtime v0.22.0)

Prosessbildet for SCADA og byggautomasjon (BMS). Av uten `modbus_server`:

```json
"modbus_server": { "listen": "0.0.0.0:502", "writable": true, "allow": ["192.168.10.20"] }
```

Adressene følger OpenPLC, så en SCADA satt opp mot OpenPLC leser det samme:

| Modbus | Funksjonskoder | Prosessbilde |
|---|---|---|
| Coils 0–65535 | 1, 5, 15 | `%QX0.0`… (coil = byte × 8 + bit) |
| Discrete inputs 0–65535 | 2 | `%IX0.0`… (bare lesing) |
| Input registers 0–32767 | 4 | `%IW0`… (bare lesing) |
| Holding registers 0–1023 | 3, 6, 16 | `%QW0`–`%QW1023` |
| Holding registers 1024–65535 | 3, 6, 16 | `%MW0`… (`%MD n` = `%MW 2n` og `2n+1`, lavt ord først) |

- Serveren leser en kopi som busscyklus-tasken oppdaterer etter at utgangene er skrevet (de
  områdene programmet bruker; resten leses som 0). Skrivinger står i kø og går inn i bildet når
  busscyklus-tasken leser inngangene neste gang; en lesing rett etter ser dem med en gang.
- En skrevet `%MW` når programmet ved neste kjøring. En skrevet utgang som programmet ikke
  tilordner selv, blir stående og går ut på I/O-en; en utgang programmet tilordner, overskrives
  av programmet (som i OpenPLC).
- Modbus har ingen pålogging: `writable` er av som standard (skriving gir unntak 1), `allow` kan
  begrense klientene til bestemte IP-adresser, og `unit` (valgfri) svarer bare én enhets-id.
  `max_connections` (standard 8, maks 16) og `idle_s` (standard 60) begrenser forbindelsene.
- Port 502 krever root på Linux (runtimen kjører som root på PFC-en). Er porten opptatt, stopper
  runtimen med en melding; velg da en annen port.

**Labtest (venter):** testet på PC med FakeProgram og STruC++ (én tråd og tråd per task,
`tests/modbus_server.rs`). På PFC200: slå på `modbus_server` i `runtime.json`, les `%IX`/`%QX`
og `%IW` med et Modbus-verktøy (for eksempel Modbus Poll eller `testmodbus.py`), skriv en `%MW`
som programmet bruker og en ledig `%QX` på en utgangsmodul, og sjekk `allow` og `writable: false`.

### Modbus RTU-master (runtime v0.23.0)

Slaver på RS-485 (eller RS-232) som en Remote I/O-kilde av typen `modbus_rtu` i `remote_io`,
ved siden av den egne I/O-en og Modbus TCP-koblerne. Porten er `address`: `/dev/ttyO0` eller en
USB-adapter (`/dev/ttyUSB0`) på Linux, `COM3` på Windows.

```json
"remote_io": [{
  "kind": "modbus_rtu", "address": "/dev/ttyO0", "input_offset": 3000, "output_offset": 3000,
  "cycle_ms": 100, "timeout_ms": 200,
  "bus": { "baud": 19200, "parity": "even", "stop_bits": 1,
           "slaves": [{ "unit": 1,
                        "read":  [{ "function": 3, "start": 0, "count": 4 }],
                        "write": [{ "function": 16, "start": 10, "count": 2 }] }] }
}]
```

- **Lesing og skriving:**
  - Leseblokkene (funksjon 1, 2, 3, 4) fyller kildens inngangsområde etter hverandre.
  - Skriveblokkene (5, 6, 15, 16) tar utgangsområdet etter hverandre.
  - Biter tar én byte per åtte. Registre er ord, little-endian som i prosessbildet.
  - Eksempel: med `input_offset` 3000 er blokken over `%IW1500`–`%IW1503`, og skriveblokken er
    `%QW1500`–`%QW1501`.
- **Polling:** en egen tråd spør slavene hver `cycle_ms`, én forespørsel om gangen, med
  stillhet på 3,5 tegn før hver ramme og CRC-16. En skriveblokk sendes når utgangene er endret,
  og ellers hvert sekund.
- **Feil:** en slave som ikke svarer, telles i I/O-feilene (høyst én logglinje i minuttet) og
  beholder sine siste innganger. Når programmet stopper, får skriveblokkene nuller.
- **Grenser:** 8 databiter, `parity` `none`/`even` (standard)/`odd`, `stop_bits` 1 eller 2, og baud
  1200–115200. Høyst 32 slaver og 16 blokker per slave.
- **PFC200:** grensesnittets modus (RS-232 eller RS-485) og at det er gitt til programmet og ikke
  til Linux-konsollen, settes i WBM. Sjekk navnet på porten (`ls -l /dev/serial /dev/ttyO*`).

**Labtest (venter):** testet med en simulert buss (to slaver og én som ikke svarer) og mot
CRC-eksempelet i Modbus-spesifikasjonen; ARM-bygget kompilerer termios-delen. På PFC200: én
RTU-slave (for eksempel en energimåler eller frekvensomformer), les registre i Watch, skriv
et register, trekk ut kabelen og se I/O-feilene telle, stopp programmet og se at utgangen går
til 0.

### Scope-opptak (runtime v0.25.0)

Studio kan be runtimen ta opp opptil 16 variabler etter hver kjøring av en task, i en ringbuffer
med taskens frigivelsestid (`runtime.scope.start/read/stop`, plugin-API v1.18). Ingen syklus går
tapt mellom to avlesninger. Med én skannetråd skjer opptaket i `Scanner::scan` etter hver task, og
med tråd per task etter `task_out` under samme lås. Et nytt program avslutter opptaket. Fra v0.26.0 kan opptaket trigges: runtimen ser etter at en kanal krysser et nivå, holder et
utsnitt rundt triggeren (inntil 8 klare for lesing) og stopper etter ett utsnitt i enkeltmodus. Se
[SCOPE.md](SCOPE.md).

### Svart boks (runtime v0.27.0)

Med `blackbox.json` i programpakken tar runtimen hele tiden opp de valgte variablene etter hver kjøring
av en task. Utsnittet rundt et øyeblikk lagres som fil i `blackbox/` ved siden av konfigurasjonen:
ved trigger, når vakthunden stopper programmet, og på forespørsel (`runtime.blackbox.*`). Bare de
nyeste beholdes, og triggede lagringer kommer høyst hvert `min_interval_s`. Se [SCOPE.md](SCOPE.md).

### Hendelser i opptak (runtime v0.28.0)

Skriving, force og frigivelse fra `runtime.write` noteres i skopets opptak og i den svarte boksen,
stemplet med den første samplingen som viser dem. Den første overskridelsen i en rekke stemples med
den siste samplingen før. Hendelsene følger med i `runtime.scope.read`, i triggede utsnitt og i de
lagrede filene (`events`, API v1.21).

### Opplastinger og alarmer i opptak (runtime v0.29.0)

Har et nytt program alle kanalene og tasken til et opptak, fortsetter opptaket gjennom opplastingen.
Tidsaksen fortsetter, og opplastingen er en hendelse (`upload`) ved den første samplingen fra det nye
programmet. Den svarte boksen fortsetter også når `blackbox.json` er den samme. Ellers ender skopets
opptak med hendelsen ved den siste samplingen, og den svarte boksen startes på nytt.
`runtime.scope.note` (API v1.22) tar imot HMI-gatewayens alarmer og stempler dem ved den nyeste
samplingen. Gatewayens pålogging kan bruke metoden.

### Notater fra en IDE (runtime v0.31.0)

`runtime.scope.note` tar også imot `kind: "note"` (API v1.24). Med `recording` og `time_ns` settes
notatet på den samplingen i skopopptaket og på samplingen nærmest samme øyeblikk i den svarte boksen.
Opptakene kan ha gått gjennom forskjellige opplastinger, så øyeblikket regnes som tid siden det
kjørende programmet startet. Uten tid settes notatet på den nyeste samplingen, som en alarm. Et
opptak som ikke finnes lenger, gir en feil.

### Svart boks ved alarmer (runtime v0.30.0)

Med `"on_alarm": true` i `blackbox.json` lagrer runtimen vinduet rundt en alarm når HMI-gatewayen
sier at den kom (`raised` i notisen, API v1.23). Vinduet har `pre` prosent før alarmen, som ved
triggeren, og årsaken i filen er `alarm: <notisen>`, for eksempel `alarm: raised: Tank high
(TANK.HIGH)`. Slike lagringer kommer høyst hvert `min_interval_s`, og de som kommer for tett, telles
i `suppressed`. Fylles et vindu allerede, er alarmen med i det som et merke. En alarm som går
tilbake eller kvitteres, gir bare et merke.

### Statusside på PLS-en (runtime v0.23.0)

```json
"status_page": { "listen": "0.0.0.0:8080", "allow": [], "log_lines": 40 }
```

`http://<PLS>:8080/` (fra v0.72.0 `https://` når kontrollporten har TLS) viser en side som oppdaterer seg hvert 5. sekund, med lyst og mørkt tema og
plass til telefon:

- versjon, plattform og oppetid;
- tilstand, program-ID og eventuell watchdog-feil;
- syklus, I/O og feiltellere;
- tasks med kjøringer, siste og lengste tid og overskridelser;
- hjelpeprosesser (KNX- og HMI-gateway), I/O-busser og siste linjer av loggen. For hver buss
  vises navn og type, adresse, tilstand (online, lost eller error, med melding) og antall moduler.
  En buss som en driver kjører, for eksempel EtherCAT, finner enhetene selv og rapporterer ingen
  modulliste; der står «—» (v0.24.1, før stod det 0).

`/status.json` gir det samme som maskinlesbart. Siden kan bare lese: den har bare GET, og
ingenting kan startes, stoppes eller skrives. Den er av uten konfigurasjon, og `allow` kan
begrense den til bestemte IP-adresser.

Loggen leses fra filen runtimens standardfeil går til (`/proc/self/fd/2` på Linux, altså
`runtime.log`), så siden skriver ingenting til flash.

**Labtest (venter):** slå på `status_page` på PFC-en, åpne siden fra PC og telefon, stopp og
start fra Studio og se tilstanden endre seg, og sjekk `allow`.

### PLS-tjenester fra Studio (runtime v0.24.0, adapter 0.9.6, Studio 0.999.126)

Modbus TCP-server, statusside og Modbus RTU-linjer kan settes opp i Studio, i kortet
«PLS-tjenester» under Runtime connection, i stedet for i `runtime.json`. Når «Sett opp
PLS-tjenestene her» er på, sender neste opplasting `plc-services.json` i programpakken:

```json
{ "format": 1,
  "modbus_server": { "listen": "0.0.0.0:502", "writable": true, "allow": [] },
  "status_page": { "listen": "0.0.0.0:8080", "log_lines": 40, "allow": [] },
  "modbus_rtu": [{ "port": "/dev/ttyO0", "input_offset": 3000, "output_offset": 3000,
                   "cycle_ms": 100, "timeout_ms": 200, "baud": 19200, "parity": "even", "stop_bits": 1,
                   "slaves": [{ "unit": 1, "read": [{ "function": 3, "start": 0, "count": 4 }], "write": [] }] }] }
```

- **Når filen finnes**, erstatter den `modbus_server` og `status_page` fra `runtime.json`. En tjeneste
  som ikke står i filen, er av. Uten filen gjelder `runtime.json` som før.
- **Bytte uten omstart:** runtimen starter, endrer eller stopper Modbus-serveren og statussiden ved
  opplasting og oppstart. En tjeneste med uendrede innstillinger fortsetter å kjøre.
  Modbus-bildet finnes alltid, så en opplasting kan slå på serveren.
- **RTU-linjene** blir Remote I/O-kilder av typen `modbus_rtu` i tillegg til pakkens koblere (eller
  de konfigurerte). De sorteres etter offset og sjekkes.
- **Sjekk før bytte:** filen sjekkes før det kjørende programmet røres. En feil gir «the old program
  keeps running».
- **Versjon:** krever runtime v0.24.0 og adapter 0.9.6, som kjenner pakkefilen. Studio sier fra hvis
  den tilkoblede runtimen er eldre.
- **Kortet i Studio** viser hvor hver RTU-blokk havner i prosessbildet (for eksempel
  `%IW1500–%IW1503`, `%IX3000.0–%IX3001.3`), lenken til statussiden og problemer (ugyldig
  IP-adresse, samme port for server og side, offset 0, antall utenfor grensene).
- **Endre RTU-linjer på Windows:** COM-porten er eksklusiv, og ved opplasting åpnes de nye
  koblerne før de gamle lukkes. Stopp programmet før du laster opp en endret RTU-linje på
  Windows. På Linux går det.

**Labtest (venter):** sett opp tjenestene i Studio, last opp til PFC200 og sjekk at
Modbus-serveren og statussiden kommer opp uten omstart. Endre porten og last opp igjen, slå
dem av og last opp, og koble til en RTU-slave.

### Statuslinjer i loggen (runtime v0.21.0)

Runtimen skrev en statuslinje (omtrent 600 byte) hvert 5. sekund, rundt 10 MB i døgnet til
`runtime.log` på flashen. Nå styres det av `status_log_s`: standard 300 s, `0` skriver ingen.
Status finnes uansett i Studio (Runtime-tilkobling, task-siden).

## Standardfunksjoner STruC++ mangler (runtime v0.32.1, adapter 0.9.15, Studio 0.999.169)

`abi/procerion_std.hpp` tas med først i hver C++-fil når verktøykjeden bygger et program (MSVC
`/FIprocerion_std.hpp`, g++ og Zig `-include procerion_std.hpp`). STruC++ slipper kall til
funksjoner den ikke kjenner, uendret gjennom til C++, og der finner kompilatoren dem. De fleste er
generiske i standarden, og det kan C++-maler være, men ikke en ST-funksjon i STruC++.

- **Tabell 37:** TO_BIG_ENDIAN, TO_LITTLE_ENDIAN, FROM_BIG_ENDIAN og FROM_LITTLE_ENDIAN.
- **Tabell 39:** IS_VALID og IS_VALID_BCD.
- **Tabell 40:** ASSERT, som en makro. En betingelse som ikke holder, skrives på stderr (runtimens
  logg) med uttrykket og C++-filen, én gang per sted. Programmet går videre.
- **Tabell 23:** TRUNC_SINT … TRUNC_ULINT.
- **Tabell 35:** ADD_TOD_TIME, ADD_DT_TIME, SUB_DATE_DATE, SUB_TOD_TIME, SUB_TOD_TOD, SUB_DT_TIME og
  SUB_DT_DT.
- **Tabell 36:** CONCAT_DATE, CONCAT_TOD, CONCAT_DT, SPLIT_DATE, SPLIT_TOD, SPLIT_DT og DAY_OF_WEEK
  (0 = søndag). SPLIT-utgangene tas i rekkefølge og må være lokale variabler: en global leses inn i
  en kopi som ikke kan skrives tilbake.

Funksjonene finnes ikke for OpenPLC, som har sin egen byggevei. Studios språktjeneste kjenner dem
ikke, men hjelpesidene DATE_TIME og BYTE_ORDER gjør det (F1). En variabel som heter `Nan` eller
`Infinity` blir `NAN`/`INFINITY` i C++, som er makroer i `<cmath>`. Det feiler i STruC++ også uten
denne headeren.

**Testet:**
- `tests/standard_functions.rs` kjører et program med alle funksjonene og sjekker verdiene med MSVC.
  For eksempel ga 23:59:59.999 + 1 ms neste dag, og 23:00 + 2 h ga 01:00.
- Hjelpeeksemplene DATE_TIME og BYTE_ORDER verdisjekkes i `tests/help_examples.rs`.
- Programmet bygger for linux-arm med Zig.
- `scripts/iec-probes.mjs` tar med headeren, slik verktøykjeden gjør.

## Mutex og semafor (runtime v0.32.0, adapter 0.9.14, Studio 0.999.167)

Biblioteket `libraries/sync/0.1.0` gir funksjonsblokkene `MUTEX` og `SEMA` (IEC 61131-3:2025,
6.9; se `libraries/sync/0.1.0/README.md`). Selve låsene ligger i limkoden som kompileres inn i
hvert program (`abi/strucpp_glue.cpp`):

- **Tabell over navn:** opptil 64 låser per program. Instanser med samme `NAME` deler én lås, fordi
  STruC++ 0.7.0 ikke kan sende en global funksjonsblokk eller variabel som referanse.
- **`sync` 0.2.0 (Studio 0.999.178, STruC++ 0.8.1):** én global instans i en GVL deles direkte av
  alle tasker (GVL-er er vanlige globale objekter, ikke kopier per task), med metodene eller
  funksjonene `LOCK(m)`, `TRYLOCK(m)`, `UNLOCK(m)`, `ACQUIRE(s)`, `TRY_ACQUIRE(s)`, `RELEASE(s)`.
  Uten `NAME` er instansens adresse navnet (`@<adresse>`). Låsen eies av tråden som tok den (limkoden
  sjekket det fra før); 0.1.0 sjekket i tillegg `HELD` per instans, som ikke går når instansen
  deles. Ingen runtimeendring. En global funksjonsblokk i `CONFIGURATION … VAR_GLOBAL` gir feil
  C++ i 0.8.1 (klassen brukes før den er definert); bruk en GVL.
- **Mutex på Linux:** pthread-mutex med `PTHREAD_PRIO_INHERIT` og `PTHREAD_MUTEX_ERRORCHECK`,
  ventet på med `pthread_mutex_timedlock` i steg på 20 ms. PFC200 har én kjerne og SCHED_FIFO, så
  en task som ventet ved å spinne, ville aldri slippe til tasken som holder låsen.
- **Ellers og for semaforer:** `std::mutex` med betingelsesvariabel, også i steg på 20 ms.
- **`procerion_sync_threads(n)`** (valgfri eksport i `procerion_program.h`): runtimen gir antall
  task-tråder når hver task får egen tråd. Med færre enn to venter `LOCK`/`ACQUIRE` aldri.
  Når runtimen stopper (`Running::halt`) eller vakthunden slår til, kalles den med 0. Da ender
  ventingen med FALSE, og tråden kan avslutte. Et program som aldri får beskjed, venter aldri, så
  et nytt program på en eldre runtime virker, men uten venting.
- **Vakthunden:** en task som venter lenger enn grensen (ti sykluser, minst 100 ms), stoppes som en
  task som henger.
- **Kompilatorkjenninger:** MSVC legger en funksjon som deklareres inne i en metode, i det globale
  navnerommet, mens g++ og clang bruker `strucpp`. Funksjonene finnes derfor begge steder.

**Testet** (`tests/sync.rs`, krever `PROCERION_COMPILER` og `PROCERION_VCVARS`):

- To tasks på 1 ms legger til én i en global variabel i små steg. Med mutexen ble 1500 + 1499 til
  nøyaktig 2999, uten mutexen bare 1627. Med én delt global MUTEX og `LOCK`/`UNLOCK` (0.2.0):
  1497 + 1496 = 2993.
- Instanssemantikken i én tråd, den tellende semaforen, og at en mutex og en semafor ikke kan ha
  samme navn.
- En task som venter på en lås som aldri gis tilbake, slipper når runtimen stopper (under 2 s), og
  når vakthunden slår til etter 300 ms. Tråden avslutter, og runtimen står ikke fast.
- Programmet bygger for linux-arm med Zig, så pthread-varianten kompilerer. Den er ikke kjørt på
  PFC200.


«Simuler» i verktøylinjen (for Procerion Runtime-enheter) kjører programmet på PC-en:

1. Studio starter `procerion-runtime` for PC-en i en egen mappe per prosjekt under systemets
   midlertidige mappe (`procerion-simulation/<prosjekt>`), med simulert I/O, `run_switch: none`,
   ingen statuslinjer og en ukryptert kontrollport på en ledig port på 127.0.0.1. Programmer og
   RETAIN-verdier blir liggende til neste simulering; loggen er `runtime.log` i samme mappe.
2. Påloggingen lages for hver simulering og går bare i runtimens miljø
   (`PROCERION_RUNTIME_USER`/`_PASSWORD`), aldri i argumenter eller filer.
3. Studio kobler til, bygger det aktive programmet eller task-oppsettet for PC-en, laster opp og
   starter det. Watch leser med en gang hvis variabler er valgt.

En tilkobling til PLS-en avsluttes først. PLS-ens adresse, bruker og CA i panelet røres ikke, så
prosjektet kan lagres under simulering. «Stopp simulering» (verktøylinjen eller
Runtime-tilkobling) kobler fra og avslutter runtimen; det gjør også det å lukke Studio.

Runtimen finnes i denne rekkefølgen: `PROCERION_SIMULATION_RUNTIME`; pakkens
`bin/runtime/<os>-<arkitektur>/procerion-runtime(.exe)`; ved siden av Studio
(`procerion-runtime.exe` eller nyeste `procerion-runtime-vX.Y.Z.exe`, som i preview-mappen);
`target/release` eller `target/debug` i kildetreet.

Test: `workflow_tests::simulate_starts_connects_builds_uploads_and_stops` (krever STruC++ og
`target/release/procerion-runtime.exe`, `--ignored`).

## Serieporter fra programmet (runtime v0.82.0, adapter 0.11.2, Studio 0.999.301)

Biblioteket `libraries/serial` gir funksjonsblokken `FB_SERIAL_PORT`, som åpner, leser og
skriver en port på PLS-en fra ST: PFC200-ens egen RS-232/RS-485-port (`/dev/serial`; modus settes
i WBM), en USB-adapter (`/dev/ttyUSB0`), en COM-port på en Windows-PC (simuleringen) eller en
serie-til-Ethernet-omformer (`tcp://192.0.2.20:4001`, IPv4). Selve porten ligger i limkoden som
kompileres inn i hvert program (`abi/procerion_serial.cpp`, MIT), som låsene i `libraries/sync`. Det er adapteren som bygger programmet (0.11.2) som teller;
runtimen på PLS-en kan være eldre.

- **Ingenting venter.** Porten åpnes uten blokkering; hvert kall leser det som har kommet (maks
  256 byte) og skriver det det får. Tar linja ikke alt på én gang, blir ErrorId −7, og bytene som
  gikk, telles i `TxTotal`.
- **Tabell med 16 porter per program.** En port som allerede er åpen i programmet, kan ikke åpnes
  av en annen blokk (−5). Portene lukkes når programbiblioteket lastes ut (ny opplasting, stopp).
- **Linux:** `termios` i råmodus, 5–8 databit, paritet, 1 eller 2 stoppbit, 300–115200 baud.
  **Windows:** `\\.\COMn`, DCB og tidsavbrudd som returnerer straks. TCP: tilkobling uten
  blokkering, `TCP_NODELAY`; på Windows lenkes programmet med `ws2_32`.
- **Protokollene blir i ST.** HAN-porten på en AMS-måler er `FB_SERIAL_PORT` → `FB_HAN_FRAME`
  → `FB_HAN_DECODE` (`libraries/ams-han`); de samme blokkene leser en seriemodul på K-bussen med
  `libraries/wago-serial`. M-Bus-målere på kabel leses med `libraries/mbus` på samme måte
  (`FB_MBUS_METERS` leser en liste av målere hvert intervall gjennom porten, med `FB_MBUS_MASTER` og
  `FB_MBUS_DECODE` inni).

Fra v0.98.0 (adapter 0.11.15, biblioteket Serial 0.1.1) kan porten også være `udp://192.0.2.21:21105`, en enhet som tar
datagrammer: hvert kall leser ett, og det som står i `TxData`, sendes som ett. Det finnes ingen forbindelse, så porten er
klar straks, og at ingen svarer, er ikke en feil på porten: protokollen må merke det. `libraries/model-railway` bruker den
mot sentraler som snakker Z21 LAN-protokollen (`tests/model_railway.rs`, mot en simulert sentral; ikke prøvd mot en ekte).

En funksjonsblokk som gis videre som VAR_IN_OUT, står bare én gang blant programmets variabler, under instansens eget navn
(adapter 0.11.15). Før kom alle medlemmene igjen under hver blokk som fikk den.

**Testet** (`tests/serial_port.rs`, krever `PROCERION_COMPILER` og `PROCERION_ZIG`): over TCP
på 127.0.0.1 mottas byte som kommer i biter uten at en scan venter, et svar sendes på `Send`, en
lukket forbindelse gir −4, porter som ikke kan brukes gir −1/−3 med grunnen, og en Aidon-ramme
sendt i to deler med støy foran dekodes av HAN-blokkene. Programmet bygger for linux-arm med Zig.
Selve serieporten er ikke kjørt på en PFC200 ennå.

## Kontrollporten (steg 3b)

Studio kobler til Procerion-runtimen som til OpenPLC: Studio starter en adapter
(`plugins/procerion`, pakke `packages/org.procerion.runtime`) og snakker plugin-API v1.6 med den
på stdio. Adapteren kobler til runtimens **kontrollport** over nett, logger inn og videresender
forespørslene. Kontrollporten bruker samme JSON-RPC 2.0 og samme `Content-Length`-framing som
plugin-API-et, og plugin-API-metodene sendes uendret:

| Metode | Hva |
|---|---|
| `procerion.hello` | Før innlogging: `{runtime, protocol: 1, api}`. Adapteren avviser annen protokoll eller API-major. |
| `procerion.login{username, password}` | Gir status (`Snapshot`) som `runtime.connect`. |
| `runtime.status`, `start`, `stop` | Status. Stopp venter til scanet er ferdig og sender så nuller til utgangene. |
| `runtime.read` | Alle verdier i ett svar er fra samme scan (se under). |
| `runtime.subscribe`, `unsubscribe` | Varselet `runtime.update` som i plugin-API-et. Minst 10 ms, maks 8 abonnementer per tilkobling. |
| `procerion.scanStatus` | Scan-tall: antall, overløp, scantid, jitter, bussfeil og oppgavene med intervall. |

**Adresser.** Symbolene har `{"array", "element"}` fra STruC++ sitt `debug-map.json`, som hos
OpenPLC-adapteren. Runtimen godtar et symbol bare når adresse, sti og type stemmer med det lastede
programmet, og en lesing for et annet program gir `identity_mismatch`. `procerion-runtime build`
lager en symboltabell (`symbols.json`, `runtime = "org.procerion.runtime"`) som HMI-gatewayen kan
bruke.

**Lesing fra øyeblikksbilde.** Scan-tråden venter aldri på nettet. En lesing legges i en kø, og
scan-tråden svarer etter neste scan, uten å vente på låser. Alle verdiene i ett svar er derfor fra
samme scan (OpenPLC-adapteren kan spenne over flere). Er runtimen stoppet, leses verdiene fra siste
scan.

**Sikkerhet.**
- TLS (rustls med ring, TLS 1.2 og 1.3) er påkrevd. Uten TLS starter kontrollporten bare på
  127.0.0.1/::1 med `plaintext_loopback`, og adapteren tillater `tcp://` bare mot localhost når
  «tillat HTTP på localhost» er valgt.
- Adapteren sjekker sertifikatet mot CA-en som er oppgitt i tilkoblingen, ellers mot vanlige
  offentlige rotsertifikater.
- **Første tilkobling (runtime v0.13.0, adapter 0.8.0, Studio 0.999.90):** runtimen sender CA-en
  (`ca.pem` ved siden av serversertifikatet) med i kjeden og skriver fingeravtrykket i loggen
  (`control: TLS CA SHA-256 …`). Uten CA i prosjektet viser Studio sertifikatene runtimen
  presenterer (Plugin-API v1.15 `runtime.certificate`: håndtrykket fullføres, ingenting sendes),
  med navn, gyldighet og SHA-256, automatisk når tilkoblingen feiler på sertifikatet, eller med
  «Hent fra runtimen …». «Stol på CA-en» legger den inn i prosjektet som om filen var valgt; fra da
  av sjekkes runtimen mot den. En eldre runtime sender bare serversertifikatet; da må `ca.pem`
  hentes som før.
- Én bruker. Brukernavn og passord leses fra `PROCERION_RUNTIME_USER` og
  `PROCERION_RUNTIME_PASSWORD` i runtimens miljø, aldri fra argumenter eller filer. Runtimen
  holder bare SHA-256 av dem og sammenligner i konstant tid.
- Passordet logges aldri. Feil innlogging venter ett sekund, og etter tre feil lukkes
  tilkoblingen.
- En tilkobling som ikke har logget inn innen 30 s, lukkes, og runtimen tar maks 8 tilkoblinger fra andre maskiner (4 før v0.95.0; PLS-ens egne tjenester telles for seg, og en død forbindelse lukkes innen omtrent et minutt)
  samtidig.
- `runtime.createFirstUser` støttes ikke: brukeren fra miljøet eller enhetens brukere finnes
  alltid, så runtimen kan alltid nås.

**Brukere og roller (v0.70.0, adapter 0.10.1, plugin-API v1.38).** Hver innlogging har en rolle,
og hver rolle kan det rollene før den kan:

| Rolle | Kan |
|---|---|
| `viewer` (Se) | Status, lesing, abonnement, skop, svart boks, lister over alarmer/oppskrifter/datakilder |
| `operator` (Betjene) | Skrive verdier (`runtime.write` med modus `write`), notater i skopet, lagre svart boks |
| `engineer` (Ingeniør) | Laste opp, starte, stoppe, force/frigi, nullstille RETAIN, tømme alarmhistorikken, slette opptak i svart boks, `bus.scan`/`bus.configure`, hemmeligheter, HMI-nøkkelen |
| `admin` (Administrator) | Brukere og oppdatering av runtimen; en metode runtimen ikke har plassert, er bare for administratorer |

- Brukeren fra miljøet og enhetens brukere (`control.system_users`) er administratorer. De
  lagres ikke av runtimen, så den kan alltid nås, og en administrator kan ikke stenge alle ute.
- Runtimen har egne brukere i `users.json` ved konfigurasjonen (modus 0600): navn, SHA-512
  crypt-hash (50 000 runder, tilfeldig salt) og rolle. Et passord har 8–128 tegn. Et navn som
  ikke finnes, tar like lang tid å avvise som et feil passord.
- `runtime.users.list` (alle) gir hvem som er logget inn og, for administratorer i Studio,
  brukerne; `runtime.users.set{name, password?, level, disabled}` og
  `runtime.users.delete{name}` er for administratorer, som ikke kan senke, deaktivere eller
  fjerne seg selv; `runtime.users.password{old, new}` endrer eget passord for en bruker runtimen
  har.
- Et kall utover rollen besvares med feiltypen `forbidden` og rollen som trengs; økten
  fortsetter. Hver endring logges med hvem som gjorde den, aldri med passord.
- HMI-gatewayens tjenesteinnlogging er uendret (lesing, skriving og abonnement, begrenset av
  symbolkonfigurasjonen).
- I Studio: kortet «Brukere og roller» på siden Runtime-tilkobling, innlogget bruker og rolle i
  tilkoblingslinjen, og knapper rollen ikke tillater, er grået ut.

**Sertifikatlager (v0.71.0, adapter 0.10.2, plugin-API v1.39).** Runtimen holder sertifikatene
sine selv og fornyer dem fra Studio:

- Kontrollportens sertifikat og nøkkel er filene `control.tls` peker på.
  `procerion-runtime certificate MAPPE --host ...` skriver nå også `ca.key` (modus 0600) ved
  `ca.pem`, så runtimen har CA-nøkkelen og en fornyelse beholder CA-en Studio stoler på. Et sett
  fra før v0.71.0 har ingen `ca.key`: første fornyelse lager en ny CA, og Studio stoler på den
  nye (den kommer over tilkoblingen Studio allerede stoler på, fra en administrator).
- `runtime.certificates.renew{hosts, days}` (administrator) lager ny nøkkel og nytt sertifikat
  for navnene og adressene, gyldig opptil 3650 dager og aldri forbi CA-en. Nye tilkoblinger får
  det straks; åpne beholder sitt.
- Sertifikat fra en annen CA (kundens): `runtime.certificates.request` lager en
  signeringsforespørsel (CSR) med nøkkelen på enheten under `pki/private/`;
  `runtime.certificates.install` tar sertifikatet (med CA-ene over) når det er for den nøkkelen.
  Runtimens egen CA blir liggende, så en senere fornyelse går tilbake til den. Private nøkler
  forlater aldri enheten og står aldri i meldinger eller loggen.
- Listene over sertifikater runtimen stoler på, har avvist eller tar som utstedere ligger under
  `<base>/pki` slik OPC UA-servere har dem (`trusted/certs`, `rejected/certs`,
  `issuers/certs`, én DER-fil per sertifikat); `runtime.certificates.trust/reject/delete`
  endrer dem. OPC UA-serveren skal bruke de samme mappene.
- Runtimen varsler i loggen ved start og én gang i døgnet når kontrollportens sertifikat eller
  CA-en går ut innen 30 dager; Studio viser det samme i tilkoblingslinjen.
- I Studio: kortet «Sertifikater» på siden Runtime-tilkobling.
- **HTTPS og WSS fra lageret (v0.72.0, Studio 0.999.270).** Med TLS på kontrollporten bruker
  HMI-gatewayen og statussiden kontrollportens sertifikat og nøkkel: panelene åpner
  `https://<PLS>:<port>/`, siden snakker med `wss://`, og en fornyelse når neste tilkobling
  uten omstart (gatewayen leser filene på nytt når de endres). Gatewayen sjekker kontrollporten
  mot CA-en øverst i kjeden (`pki/control-ca.pem`, skrives ved start og etter hver endring), så
  et sertifikat fra kundens CA virker også. `procerion-visu wss://<PLS>:8790/<hmi> --ca ca.pem`
  (eller `PROCERION_HMI_CA`) kobler til et native panel. `"plaintext": true` i `status_page`
  holder statussiden på HTTP.
- **Utgående tilkoblinger (v0.72.0):** webdatakilder og MQTT-meglere uten egen `ca_pem` stoler
  på de offentlige rotsertifikatene og CA-ene i lagerets `trusted`- og `issuers`-lister (en CA
  lagt til med «Klarer» i kortet Sertifikater).
- **Labsjekk:** forny fra Studio og åpne HMI-et og statussiden igjen i en nettleser som stoler på
  `ca.pem` (ingen advarsel, nytt sertifikat); klarer en kunde-CA og hent fra en HTTPS-datakilde
  signert av den.

**Tilkobling i Studio.** Velg enheten «Procerion-runtime» med adressen `tls://vert:7400` og
CA-sertifikatet, eller «Procerion-runtime · lokal test» med `tcp://127.0.0.1:7400`. Brutt
forbindelse avslutter abonnementene med `unavailable`, så Watch og HMI-gatewayen ikke henger.

```json
"control": {
  "listen": "0.0.0.0:7400",
  "tls": { "certificate": "tls/server.pem", "key": "tls/server.key" }
}
```

`"autostart": false` gjør at scan-løkken venter på `runtime.start`. **Labskript:**
`scripts/procerion-runtime-lab.ps1 [-Fresh]` spør etter passord og starter runtimen med
kontrollport på `127.0.0.1:7400`, tom eller med siste opplastede program (`-Fresh` sletter dem).

## Feltbuss: fieldbus.json (runtime v0.10.0)

En programpakke kan ha `fieldbus.json` (format 1) i stedet for `io.json`: bussene programmet bruker
og enhetene på dem, hver med produsent og artikkel i enhetskatalogen og `communication` fra
beskrivelsen (katalogformat 3). Runtimen kjører Modbus-koblere med prosessbilde selv, med
registrene fra beskrivelsen (`modbus_io::Profile`: start for inn- og utganger, størrelsesregistre,
watchdog og modulliste; uten profil gjelder 750-362s). En 750-362 beskrevet slik gir nøyaktig samme
oppsett som fra `io.json`. En pakke som ber om en protokoll eller en enhetstype runtimen ikke har
driver for (EtherCAT, en Modbus-enhet med punkter), avvises ved opplasting med navnet på enheten.
`io.json` leses som før, og en pakke kan ikke ha begge. Se
[FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md).

Fra v0.11.0 melder runtimen `capabilities.fieldbus: ["modbus"]` og `scan: true`, og svarer på
`bus.scan` (Plugin-API v1.14) for en Modbus-kobler: adressen og unit fra forespørselen, registrene
fra `communication` (750-362s uten), og svaret har kobleren med identitet (`module_list`, eget
nummer, bildestørrelsene i `sizes` som i statusen) og modulene. Hver kobler i statusen har `state: "online"`. Andre protokoller gir
`Unsupported`. Kallet logges med bruker og antall enheter.

## BACnet/IP-enheter (runtime v0.55.0, Studio 0.999.232)

Bussen `bacnet` i `fieldbus.json` har enheter med `address` (IP, `:port` når ikke 47808),
`communication` (`device_instance`, `priority` 1–16, standard 16, `on_stop` `hold`/`relinquish`,
`max_objects` 1–64, standard 20, `read_multiple`, og `network` + `mac` for en enhet bak en
BACnet-ruter) og `points` med `bacnet = {object, instance, property, index, priority, value}`.
Runtimen er selv BACnet/IP-klient (`bacnet.rs`, skrevet etter kodingsreglene i ASHRAE 135, ingen
fremmed kode): ReadPropertyMultiple hver syklus (standard 1000 ms, tidsavbrudd 1000 ms med ett nytt
forsøk), halvering av forespørselen når enheten avbryter for manglende segmentering, ReadProperty
punkt for punkt når enheten avviser ReadPropertyMultiple. En egenskap med feil beholder siste verdi
og gir tilstanden `error`. Utganger skrives med WriteProperty på prioriteten når programmets verdi
endres og én gang etter hver tilkobling, aldri før programmet har skannet to ganger etter start.
Ved stopp holdes verdiene, eller med `relinquish` skrives NULL på prioriteten. `bus.scan` med
`bacnet` sender Who-Is (til adressen, ellers kringkasting med DNET 0xFFFF; lytter på 47808 når
porten er ledig) og leser `object-name`, `vendor-name` og `model-name`. `capabilities.fieldbus`
har `bacnet`.

**COV (runtime v0.56.0, Studio 0.999.233):** med `communication.cov: true` abonnerer runtimen på
inngangsobjektene (SubscribeCOV med ubekreftede varsler, `cov_lifetime` 30–86400 s, standard 300,
fornyes ved halv levetid). Varslene kommer til runtimens egen UDP-port (den forespørselen gikk fra)
og legges i inngangene med en gang, også mellom syklusene. Bare `present-value` og `status-flags`
følger abonnementet; andre egenskaper leses hver syklus. Alle innganger leses likevel hvert 10. s
(tapte varsler, en enhet som er borte). Et objekt enheten avviser, leses hver syklus, og statusen
sier «read every cycle, no COV: …». Etter tapt forbindelse tas abonnementene på nytt; når adapteren
stoppes (ny deploy, runtimen avsluttes), sies de opp.

**Statusflagg:** `status-flags` (bitstreng) lest inn i en BYTE gir i alarm %X0, feil %X1, overstyrt
%X2 og ute av drift %X3. Et objekt med feil eller ute av drift gir tilstanden `error` med teksten
«analog-input 1: fault». Studio: «Legg til statusflagg» lager et `…_Status`-punkt per objekt.

Ikke ennå: segmentering, BBMD/foreign device, SubscribeCOVProperty, tekstegenskaper i programmet.

Labsjekkliste (BACnet-enhet eller simulator, f.eks. en romregulator):

1. «Søk på nettverket (Who-Is)» i Studio finner enheten med instans, navn, produsent og modell.
2. EDE-import, bygg og opplasting: verdiene i Watch følger enheten (temperatur, tilstede).
3. Et settpunkt fra programmet havner i prioritet 16 (eller valgt prioritet) i enhetens
   priority-array; en operatør på prioritet 8 vinner.
4. Stopp med «Gi fra seg prioriteten»: enheten går til relinquish-default. Med «Hold»: verdien står.
5. Trekk nettverkskabelen: tilstanden blir `lost`, verdiene står; kabel inn: `online`, utgangene
   skrives igjen.
6. En enhet bak en BACnet-ruter (MS/TP): nettverk og MAC under BACnet-enhet.
7. COV på: Wireshark (filter `bacnet`) viser SubscribeCOV per objekt og UnconfirmedCOVNotification
   ved endring; ReadPropertyMultiple bare hvert 10. s for objektene med abonnement. En endring
   vises i Watch før neste syklus.
8. Et objekt uten COV-støtte: statusen sier «no COV», objektet leses hver syklus.
9. Statusflagg: sett et objekt ute av drift på enheten; `…_Status` får %X3, enheten blir rød.
10. Restart enheten: tilstanden blir `lost`, så `online` med nye abonnementer (enheten har glemt
    de gamle).

## EtherNet/IP-adaptere (runtime v0.57.0, Studio 0.999.235)

Bussen `ethernetip` i `fieldbus.json` har enheter med `address` (IP, `:port` når ikke 44818),
`input_offset`/`output_offset` og `communication`: `rpi_ms` (1–10000, standard 10),
`input`/`output` = `{instance, size}` (høyst 505 byte; utgangsstørrelse 0 = bare innganger, instansen
er da heartbeat-instansen), `config` = `{instance, data}` (hex, høyst 400 byte), `run_idle_output`
(standard på), `run_idle_input` (standard av), `multiplier` 0–7 (standard 2), `priority`
`low`/`high`/`scheduled`/`urgent` og valgfri `key` (`vendor_id`, `device_type`, `product_code`,
`major`, `minor`, `compatible`). Runtimen er selv scanner (`eip.rs`, skrevet etter CIP- og
EtherNet/IP-spesifikasjonens rammeformater, ingen fremmed kode): RegisterSession og Forward_Open over
TCP 44818 (punkt-til-punkt begge veier, planlagt prioritet), deretter klasse 1-data over UDP 2222.
Alle forbindelser deler én UDP-port (2222 når den er ledig, ellers en tilfeldig, som adapteren får
oppgitt i Forward_Open). Inngangsassemblyen legges i bildet fra `input_offset`, utgangsassemblyen
sendes fra `output_offset` hvert RPI. Utgangene bærer IDLE til programmet har skannet to ganger etter
start og igjen ved stopp (uten run/idle-hode sendes nuller ved stopp). Kommer det ingen data på
RPI × (4 << multiplier), er forbindelsen tapt (`lost`), runtimen sender Forward_Close og åpner på nytt
etter et sekund; en avvist Forward_Open gir `error` med CIP-statusen (for eksempel «connection
failure (0x0127: invalid O→T size)»). `bus.scan` med `ethernetip` sender ListIdentity (til adressen,
ellers kringkasting) og gir produsent-ID, enhetstype, produktkode, revisjon, serienummer og
produktnavn. `capabilities.fieldbus` har `ethernetip`.

`config.instance` 0 (runtime v0.58.0) gir ingen konfigurasjonssegment i stien, slik Input Only- og
Listen Only-forbindelser står i EDS-filer; konfigurasjonsdata krever da en instans. Studio leser
EDS-filer (0.999.237) og fyller inn forbindelsen brukeren velger.

Ikke ennå: Large_Forward_Open (over 505 byte), multicast T→O,
eksplisitte meldinger fra programmet, runtimen som adapter.

Labsjekkliste (en EtherNet/IP-adapter, for eksempel WAGO 750-363, eller en frekvensomformer):

1. «Søk på nettverket (ListIdentity)» i Studio finner adapteren med navn, produsent-ID og produktkode.
2. Assembly-instanser og -størrelser fra manualen, bygg og opplasting: `online` i statusen, raden
   In følger adapterens innganger i Watch, Out setter utgangene.
3. Feil størrelse med vilje: `error` med CIP-statusen 0x0127/0x0128, ingen gjentatte tilkoblinger
   oftere enn hvert sekund.
4. Stopp programmet: adapteren melder idle (lysdiode), utgangene går til adapterens idle-verdi.
5. Trekk nettverkskabelen: `lost` etter RPI × 16, utgangene på adapteren går i feiltilstand; kabel
   inn: `online` igjen.
6. Elektronisk nøkkel med feil produktkode: adapteren avviser (0x0114).
7. Wireshark (filter `enip || cip`): Forward_Open med RPI og størrelser som valgt, klasse 1-rammer
   begge veier med stigende sekvensnummer.

## RUN/STOP-bryteren (runtime v0.16.0)

På en WAGO-kontroller følger programmet RUN/STOP-bryteren slik det gjør under CODESYS:

- **STOP** stopper programmet etter skannet som pågår, og setter alle utganger til 0;
- **STOP → RUN** starter det igjen (en watchdog-feil nullstilles, som ved start fra Studio);
- mens bryteren står på STOP, avviser runtimen start fra Studio, og et program som lastes opp,
  legges inn uten å startes;
- står bryteren på STOP når runtimen starter, venter programmet på RUN.

Stillingen leses hvert 250. ms med WAGOs eget konfigurasjonsverktøy
`/etc/config-tools/get_run_stop_switch_value` (svarer `run`/`stop`), det samme som WAGOs runtimebytte
i WBM bruker; ingen WAGO-kode lenkes inn (`run_switch.rs`). `run_switch` i `runtime.json`: `auto`
(standard: bryteren der verktøyet finnes), `wago` (krever det) eller `none`. Overgangene står i
loggen (`run switch: STOP …`).

WAGOs runtimebytte i WBM krever STOP: fra CODESYS V3 til «none» avvises med «Runtime not in STOP
state!» (feil 7) når bryteren står på RUN og CODESYS kjører et program. Sett bryteren på STOP, bytt,
og sett den tilbake til RUN.

## Valg i WBM som CODESYS (runtime v0.15.0)

På en WAGO PFC200 velges Procerion i det nettbaserte administrasjonsgrensesnittet (WBM) på samme
sted som CODESYS: Configuration → PLC Runtime → PLC Runtime Version. Listen der er fast i WAGOs
firmware (`get_possible_runtimes`: 0 = «none», internt WAGOs «custom runtime», 1 = CODESYS V3), så
**«none» er valget for Procerion**. Vi endrer ingen WAGO-filer, og oppsettet tåler
firmwareoppdateringer.

`procerion-pfc200-deploy.ps1 -Autostart` (eller labskriptet med `-Autostart`) installerer:

- `/etc/init.d/procerion` med `/etc/rc.d/S99_procerion`: starter runtimen ved oppstart
  når `/etc/specific/rtsversion` er 0;
- kroken `/etc/config-tools/events/codesys/procerion`: WAGOs `config_runtime` kjører den
  (`run-parts`) etter hvert bytte i WBM, og `/etc/init.d/runtime` når CODESYS startes eller stoppes.
  Kroken starter Procerion når «none» er valgt, og stopper den ellers, så CODESYS og Procerion
  aldri eier K-bus samtidig;
- `autostart-remove.sh` i runtimekatalogen, som fjerner de tre igjen.

Kroken kjører i bakgrunnen (`setsid`), venter til CODESYS har sluppet K-bus (inntil 30 s) og skriver
hvert steg i systemloggen med merket `procerion` (`grep procerion /var/log/messages`). Starter
runtimen ikke, står de siste linjene fra `runtime.log` der også. `/etc/init.d/procerion
status` viser valget i WBM, bryteren, om runtimen kjører, og slutten av loggen (runtime v0.16.0).

Over SSH (som root, for eksempel `ssh -t admin@<pfc> "su -c '/etc/init.d/procerion restart' root"`):
`/etc/init.d/procerion start | stop | restart | status`. `start` starter bare når «none» er valgt i WBM,
så CODESYS og Procerion aldri eier K-bus samtidig.

Før v0.16.1 het init-skriptet og kroken `procerion-runtime`, som runtimen. Et skript som kjøres, får
filnavnet som prosessnavn, så `pidof procerion-runtime` fant skriptet selv: `start` svarte «already
running» uten å starte, og byttet i WBM startet ingenting. Deploy-skriptet fjerner de gamle navnene.

Byttet i WBM virker som WAGOs «Reset (origin)»: CODESYS-applikasjonen og oppstartsprosjektet slettes.
Ved bytte fra «none» til CODESYS V3 starter WAGO CODESYS i bakgrunnen før kroken stopper Procerion;
CODESYS bruker flere sekunder på å åpne K-bus, Procerion stopper på under ett.

Når PFC-en starter runtimen, har ingen skrevet inn et passord. Runtimen logger da inn **PFC-ens egne
brukere**: `control.system_users` i `runtime.json` (`-SystemUsers`, standard `["admin"]`) er navnene
som kan logge inn, og passordet sjekkes mot `/etc/shadow` (SHA-crypt `$6$`/`$5$`, `shadow.rs`), det
samme som WBM → Users bytter. Runtimen lagrer ikke noe passord; et nytt passord gjelder fra neste
innlogging. Andre hashtyper (MD5 `$1$`, yescrypt `$y$`) avvises og nevnes i loggen. Er
`PROCERION_RUNTIME_USER`/`PROCERION_RUNTIME_PASSWORD` satt (start.sh), brukes de som før.

### Første installasjon fra WBM (.ipk)

Hver utgivelse har `procerion-runtime_<versjon>_armhf.ipk`
(`scripts/release-pfc200-ipk.mjs`, laget av PFC200-runtimepakken). Den krever
ingen verktøy på PC-en: i WBM, Software → Software Uploads, velg fila, Upload,
så Activate (WBM kjører opkg). Den installerer det samme som `-Autostart` over,
i `/home/procerion`:

- runtimen, KNX-, HMI- og OPC UA-gatewayene, adapteren og bussdriverne;
- `runtime.json` (fra `runtime.json.default`, bare når den mangler): K-bus,
  kontrollport 7400 med TLS, pålogging med PFC-ens egen bruker `admin`;
- et TLS-sertifikat for kontrollporten første gang, for 127.0.0.1, PFC-ens
  IPv4-adresser og vertsnavn;
- init-skriptet, oppstartslenken og WBM-kroken.

Er «none» allerede valgt, starter runtimen straks; ellers velg «none» under
Configuration → PLC Runtime. I Studio: `tls://<adresse>:7400`, logg inn som
`admin` med passordet fra WBM → Users, og hent sertifikatet fra runtimen når
Studio spør. Senere versjoner kommer fra Studio som signerte oppdateringer,
eller fra en nyere .ipk. Fjernes pakken (`opkg remove procerion-runtime`),
forsvinner filene og autostarten; programmer, brukere, sertifikater og
`runtime.json` blir liggende i `/home/procerion`.

## HMI-gatewayen på PLS-en (runtime v0.17.0, adapter 0.9.3, Studio 0.999.112)

Med «Kjør HMI-gatewayen på PLS-en» under Runtime-tilkobling i Studio legger opplastingen ved
`hmi.json` i programpakken: gatewayinnstillingene (`host` = adressen Studio kobler til, `port`,
`writes`) og prosjektets HMI-er. Runtimen skriver da programmets symboltabell
(`hmi-symbols.json`, fra programmets egen variabeltabell) og starter `procerion-hmi-gateway`
ved siden av seg selv som tjeneste, som KNX-gatewayen: omstart etter 1, 2, 4 … 30 s, stopp ved
ny deploy uten HMI-oppsett og når runtimen avslutter (`PR_SET_PDEATHSIG`). Status melder
tjenesten `hmi-gateway`. Panelene åpner `http://<PLS>:<port>/` (standard 8790; fra v0.72.0 `https://` med kontrollportens sertifikat).

- **Gatewayens innlogging:** runtimen lager en tilfeldig hemmelighet ved hver oppstart og gir den
  til gatewayen i miljøvariabelen `PROCERION_RUNTIME_PASSWORD`. Gatewayen logger inn som
  `procerion-hmi` på kontrollporten (`tls://<host>:<port>` med `ca.pem` ved siden av
  serversertifikatet). Den innloggingen kan bare lese status, lese, skrive og abonnere – aldri
  laste opp, starte, stoppe, oppdatere, skanne busser eller se panelnøkkelen.
- **Panelnøkkelen:** runtimen lager den første gang og legger den i `hmi-token` ved siden av
  `runtime.json` (bare runtimens bruker kan lese den). Gatewayen får den i
  `PROCERION_HMI_TOKEN`. Innloggede brukere ser og fornyer den i Studio (kontrollmetoden
  `procerion.hmi.token`, `{"renew": true}` lager en ny og starter gatewayen på nytt).
  Ingen av hemmelighetene står i argumenter eller i loggen.
- **Skriving:** bare med «HMI-ene kan skrive til programmet» (`--allow-writes`); gatewayen skriver
  bare det designet erklærer, innenfor grensene, og runtimen logger hver skriving med
  `procerion-hmi` som bruker.
- **Filer:** `procerion-hmi-gateway` og `procerion-runtime-adapter` (pluginen gatewayen starter)
  må ligge ved siden av runtimen (`PROCERION_HMI_GATEWAY`/`PROCERION_RUNTIME_ADAPTER`
  overstyrer). Mangler de, eller kontrollporten har ikke TLS med `ca.pem`, avvises deploy før det
  gamle programmet berøres. Labskriptet installerer dem; Studios oppdatering tar dem med til en
  runtime fra v0.17.0 (en eldre runtime ville avvist dem, så første gang trengs labskriptet).

Testet ende-til-ende i `plugins/procerion/tests/deploy.rs`
(`a_deploy_with_an_hmi_setup_runs_the_hmi_gateway`, krever `PROCERION_HMI_GATEWAY`): deploy med
`hmi.json`, gatewayen starter og logger inn som tjeneste, siden leveres over HTTP, uten nøkkel
avvises panelet, med nøkkel kommer verdier, og en operatørinndata skrives inn i programmet.

## OPC UA-server på PLS-en (runtime v0.73.0, adapter 0.10.3, plugin-API v1.40, Studio 0.999.271)

Med «Kjør OPC UA-serveren på PLS-en» under Runtime-tilkobling i Studio (kortet
«OPC UA på PLS-en») legger opplastingen `opcua.json` i programpakken (`host` =
adressen Studio kobler til, `port` (4840), `writes`, `anonymous`,
`security_none`, `interval_ms`). Runtimen skriver da `opcua-symbols.json` ved
programmet (de elementære variablene; med symbolkonfigurasjon bare det den
lister, skrivbart der den sier les/skriv; uten alle, skrivbare) og starter
`procerion-opcua` ved siden av seg som tjenesten `opcua-server`, startet på nytt
og stoppet som HMI-gatewayen.

- **Adresserom:** mappa `PLC` i navnerommet `urn:procerion:plc`, én mappe per
  del av stien (`MAININSTANCE` › `COUNT`), node-ID-ene er stiene. TIME er
  Duration i millisekunder, STRING maks 126 byte. Serveren sampler programmet
  hvert `interval_ms` (standard 500 ms, 100–60000), med abonnement på
  kontrollporten når variablene får plass.
- **Sikkerhet:** endepunktene Basic256Sha256, Aes128-Sha256-RsaOaep og
  Aes256-Sha256-RsaPss med signering og kryptering. Klientens sertifikat må
  være klarert: en ny klient havner i `pki/rejected`, og en administrator
  klarerer den i Sertifikater-kortet (lagerets lister er serverens:
  `pki/trusted`, `pki/rejected`, `pki/issuers`; før v0.73.0 lå de i
  `pki/<liste>/certs`, som flyttes ved oppstart). Serveren lager sitt eget
  applikasjonssertifikat i `pki/own` første gang.
- **Innlogging:** klienten logger inn med brukernavn og passord til en
  runtimebruker (kortet Brukere og roller); serveren spør runtimen
  (`runtime.users.verify`, avvist innlogging venter 1 s, bare navnet logges) og
  gir klienten brukerens rolle. Skriving krever `writes`, en skrivbar variabel
  og rollen operatør eller høyere; runtimen logger hver skriving. `anonymous`
  lar klienter uten brukernavn lese. `security_none` gir et endepunkt uten
  signering og kryptering; der tar serveren bare anonyme lesere, aldri
  brukernavn og passord – bare for lukket nett.
- **Serverens egen innlogging:** som HMI-gatewayen, en tilfeldig hemmelighet
  per runtimestart i `PROCERION_RUNTIME_PASSWORD`, brukeren `procerion-opcua`,
  som bare kan lese status, lese, skrive, abonnere og sjekke innlogginger.
- **Filer:** `procerion-opcua` og `procerion-runtime-adapter` ved runtimen
  (`PROCERION_OPCUA`/`PROCERION_RUNTIME_ADAPTER` overstyrer) og TLS på
  kontrollporten; ellers avvises opplastingen før det gamle programmet røres.
  Labskriptet installerer serveren. Oppdatering fra Studio tar den med til en
  runtime fra v0.73.0 (evnen `opcua` sier om den finnes); etter oppdatering fra
  en eldre runtime tilbyr Studio samme versjon én gang til for den.
- **Kjent begrensning:** RSA-craten under OPC UA-stakken (rsa 0.9) har en
  tidskanal i dekryptering (RUSTSEC-2023-0071, ingen rettet versjon ennå); den
  brukes når en sikker kanal åpnes.

Testet i `crates/opcua-server/tests/server.rs` med klienten i async-opcua og i
`control::tests::the_opcua_server_checks_its_clients_logins_and_nothing_else`.

**Labsjekk:** slå på serveren med skriving, last opp, se at statusen viser
`opcua-server`; koble UaExpert til `opc.tcp://<PLS>:4840` (Basic256Sha256,
signer og krypter) – avvist; klarer UaExpert i Sertifikater og koble til igjen
som operatør; bla i `PLC`, følg en teller, skriv et settpunkt; logg inn som
leser og se at skriving avvises; start runtimen på nytt og se at serveren kommer
igjen; slå av serveren, last opp og se at den stopper.

## Alarmhistorikk (runtime v0.43.0, adapter 0.9.30, Studio 0.999.198)

Runtimen fører hva som skjer med alarmene i Studios alarmkonfigurasjon, også når ingen IDE eller
HMI er tilkoblet. Programpakken kan ha `alarms.json` (`bundle::ALARMS`, sist i `EXTRAS`), som
Studio lager fra alarmkonfigurasjonen:

```json
{"format": 1, "keep": 1000, "alarms": [{"name": "TankHigh", "message": "Tank level high", "severity": 4,
  "active": "MAININSTANCE.Alarm_TankHigh_Active", "unacked": "MAININSTANCE.Alarm_TankHigh_Unacked"}]}
```

- Deploy sjekker filen før programmet byttes, og hver sti må være en BOOL i programmet.
- Tråden `procerion-alarms` leser variablene hvert 100. ms (`Controller::alarm_tick`, samme lesekø
  som Watch). Endringer gir `raised`, `cleared` og `acknowledged` (`_Unacked` TRUE → FALSE).
- Historikken ligger i `<base>/alarms/history.jsonl` (én JSON-linje per hendelse, `seq` teller over
  hele historikken). For å spare flash skrives det høyst én gang i sekundet (`sync_data`), filen
  skrives på nytt først når den har dobbelt så mange linjer som `keep`, og en alarm som flimrer gir
  høyst 120 hendelser i minuttet; resten telles i én `suppressed`-hendelse. En linje som ble kuttet
  ved strømbrudd hoppes over ved oppstart. Avslutning (SIGTERM) og opplasting skriver det som venter.
- Etter omstart eller opplasting sammenlignes første lesing med det historikken har som åpent: en
  alarm som er aktiv nå, men gikk i historikken, får `raised`; en som er åpen i historikken, men ikke
  aktiv (eller borte fra programmet), får `cleared`. Ingenting gjentas.
- `runtime.alarms.history` {`after`, `max`} (plugin-API v1.25, evnen `alarm_history`), også for
  HMI-gatewayens pålogging. Studio: alarmkonfigurasjonen → «Historikk på PLS-en».
- Tømming (runtime v0.44.0, plugin-API v1.26): `runtime.alarms.erase` (evnen `alarm_erase`), bare for en
  brukers pålogging, ikke HMI-gatewayens. Alt som er beholdt forsvinner, og filen skrives på nytt med én
  `erased`-hendelse («N events erased by <bruker>») fulgt av alarmene som er på nå som `raised`, så
  historikken fortsatt viser hva som er aktivt og en omstart ikke gjentar dem. `seq` teller videre, så
  en leser ser tømmingen som neste hendelse og kaster det den har fra før (Studio, gatewayen, panelene).
  Svar `{erased, seq}`; runtimen logger hvem som tømte. Studio: «Tøm på PLS-en …» med bekreftelse;
  «Eksporter CSV …» venter til hele historikken er lest.
- Merker i opptakene (runtime v0.45.0, plugin-API v1.27, evnen `alarm_marks`): hver hendelse runtimen
  skriver i historikken (`raised`, `cleared`, `acknowledged`, `suppressed`) blir også et
  alarmmerke (A) i scope-opptaket og den svarte boksen, med teksten «raised: Tank high (Tank)». En alarm
  som kommer, lagrer den svarte boksens vindu når oppsettet har «Lagre når en alarm kommer»
  (`on_alarm`, med `min_interval_s`), med årsaken `alarm: raised: …`, også uten HMI-gateway.
  HMI-gatewayen og Studios forhåndsvisning sender da ikke merker for de samme alarmene (radene merket
  `plc`), bare for HMI-ets egne.

Labsjekk: bygg og last opp et program med alarmkonfigurasjon, utløs og kvitter en alarm, se
historikken i Studio; start runtimen på nytt (`/etc/init.d/procerion restart`) og se at
historikken er der og at en alarm som fortsatt er aktiv ikke kommer to ganger; se
`alarms/history.jsonl` i mappen med runtime.json med `tail`. Tøm historikken fra Studio med en alarm
aktiv: filen har to linjer (`erased` og alarmen), og etter omstart kommer ikke alarmen igjen.
Merker: sett opp svart boks med «Lagre når en alarm kommer», utløs en alarm fra alarmkonfigurasjonen
uten HMI-gateway og se et opptak med årsaken «alarm: raised: …» og A-merket; med HMI-gatewayen i gang
skal det fortsatt bare være ett merke per hendelse.

## Oppskrifter på PLS-en (runtime v0.60.0, adapter 0.9.37, Studio 0.999.241)

En oppskriftsdefinisjon med «På PLS-en» følger programmet: pakken har `recipes.json`
(`bundle::RECIPES`, sist i `EXTRAS`), og programmet laster og lagrer oppskriftene selv, også uten
Studio tilkoblet.

```json
{"format": 1, "definitions": [{"name": "Beer",
  "control": {"load": "MAININSTANCE.Recipe_Beer_Load", "save": "MAININSTANCE.Recipe_Beer_Save",
              "loaded": "MAININSTANCE.Recipe_Beer_Loaded", "status": "MAININSTANCE.Recipe_Beer_Status"},
  "variables": [{"path": "MAININSTANCE.MASHTEMP", "type": "REAL"}, {"path": "GVL.BOILTIME", "type": "TIME"}],
  "recipes": [{"name": "IPA", "values": [66.5, "3600000000000"]}, {"name": "Stout", "values": [64.0, null]}]}]}
```

- Studio deklarerer de fire INT-variablene i valgt program ved bygging (etter deklarasjonene, på
  samme linje, som alarmkonfigurasjonen). Verdiene står som i `runtime.write`; null skrives ikke.
- Deploy sjekker filen før programmet byttes, og ved bytte må styrevariablene være INT og
  oppskriftsvariablene finnes med samme type, ellers brukes ingen oppskrifter (meldingen kommer i
  `runtime.recipes.list`).
- Tråden `procerion-recipes` leser `load` og `save` hvert 100. ms. Et nummer i `load` skriver
  oppskriftens verdier pluss `loaded`, `status` = 1 og `load` = 0 i én skriving mellom to scan, så
  programmet ser alt i samme scan. Et nummer i `save` leser variablene (samme scan) og lagrer dem;
  `status` = 2 og `save` = 0. Feil: −1 ingen slik oppskrift, −2 ikke skrevet, −3 ikke lagret.
- Lagrede verdier ligger i `<base>/recipes/saved.json` (skrevet hel via `.tmp` + rename bare når
  programmet lagrer, så flash spares). Hver verdi husker pakkens verdi den erstattet; gir en senere
  pakke den verdien en ny verdi, vinner pakken og den lagrede fjernes (den siste endringen vinner).
- `runtime.recipes.list` (plugin-API v1.32, evnen `recipes`, bare brukere) gir oppskriftene med
  verdiene PLS-en laster nå og `saved_ms`. Studio: «Hent fra PLS-en» i oppskriftseditoren.

Labsjekk: lag en oppskriftsdefinisjon med to oppskrifter og «På PLS-en», bygg og last opp; sett
`Recipe_<Navn>_Load := 2` fra Watch og se verdiene, `Loaded` = 2 og `Status` = 1; endre en verdi,
sett `Save := 2`, start runtimen på nytt (`/etc/init.d/procerion restart`), last oppskrift 2 og se
den lagrede verdien; trykk «Hent fra PLS-en» i Studio. Endre den samme verdien i Studio og last opp:
nå skal prosjektets verdi lastes.

## Datakilder (runtime v0.65.0, adapter 0.9.41, Studio 0.999.249)

PLS-en henter webtjenester med HTTP(S) GET og skriver JSON-verdier inn i programvariabler. Pakken
har `datasources.json` (`bundle::DATA_SOURCES`, sist i `EXTRAS`):

```json
{"format": 1, "http": [{"name": "Prices", "url": "https://example.com/prices", "interval_s": 900,
  "control": {"status": "MAININSTANCE.Data_Prices_Status", "age": "MAININSTANCE.Data_Prices_Age",
              "fetch": "MAININSTANCE.Data_Prices_Fetch"},
  "headers": [{"name": "Authorization", "secret": "prices", "prefix": "Bearer "}],
  "values": [{"pointer": "/now", "path": "MAININSTANCE.PRICE", "type": "REAL"},
             {"pointer": "/hours", "path": "GVL.PRICES", "type": "REAL", "count": 24, "field": "/price",
              "length": "MAININSTANCE.HOURS"}]}]}
```

- Bygget inn i runtimen (besluttet 9.12.2026), ikke en egen edge-prosess: én tråd per kilde, aldri
  i scan-tråden, verdiene skrives mellom to scan som `runtime.write`. Tråden sjekker programmets
  identitet før hver skriving, og deploy/stopp stopper trådene.
- Egen HTTP/1.1-klient: `Connection: close`, `Accept-Encoding: identity`, Content-Length,
  chunked eller lukking, `max_bytes` (1 KiB–4 MiB), timeout 0,5–60 s. TLS med rustls og
  webpki-røttene, eller kildens `ca_pem`. Videresendinger følges ikke (meldingen har Location).
- Status (INT): 0 OK, 1 venter, −1 forbindelse, −2 HTTP-status, −3 for stort, −4 ikke JSON,
  −5 verdi, −6 hemmelighet mangler, −7 skriving. Alder (DINT) = sekunder siden siste OK, −1 før.
  `fetch` (BOOL) leses hvert 200. ms; TRUE henter nå og settes tilbake. Feil beholder gamle verdier
  og logges høyst én gang per 10 min per kilde.
- Hemmeligheter: `runtime.secrets.set {name, value}` (tom verdi fjerner) og
  `runtime.secrets.list` (bare navn), bare brukere, ikke HMI-tjenesten. Lagres i
  `<base>/secrets.json` med 0600; bare navnet logges.
- `runtime.datasources.status` (plugin-API v1.35, evnen `data_sources`) gir per kilde status,
  melding, siste OK/forsøk, HTTP-status, byte og antall hentinger.
- Studio: Legg til objekt → Data Sources …, kontrollvariablene `Data_<Navn>_Status/_Age/_Fetch`
  settes inn i valgt program ved bygging; «Hent nå fra Studio» tester fra PC-en.

Labsjekk: PFC-en må nå Internett (standardrute og DNS i WBM). Lag en kilde mot en åpen JSON-tjeneste
(f.eks. en prisserie uten nøkkel), bygg og last opp; se `Status` = 0 og verdiene i Watch, og
`Age` som teller opp. Trekk nettverkskabelen mot Internett: `Status` = −1, verdiene står og
`Age` vokser, scan-tiden er uendret i statusen. Sett `Fetch := TRUE` fra Watch etter at kabelen
er tilbake. Lag en kilde med en hemmelighet, lagre hemmeligheten fra Studio, start runtimen på nytt
og se at den fortsatt virker; sjekk at verdien ikke står i `/var/log/messages`.

### Ingen verdi (v0.94.0)

Et varsel mangler ofte verdi i noen punkter (MET Norge gir `next_1_hours` bare de første
dagene; Open-Meteo gir `null` for pollen utenfor sesongen). `null` for en REAL eller LREAL,
og et felt som mangler i et tabellelement som går til en REAL eller LREAL, skrives som NaN.
Andre typer stopper fortsatt hentingen med stien i statusen. `FB_TIME_SERIES` i biblioteket
Data Series utelater NaN-punkter fra tallene sine.

### Plassholdere og flere dager (v0.93.0, plugin-API v1.51)

Adressen kan ha plassholdere i stien og spørringen (aldri i verten), fylt ut ved
hver henting (`plc_runtime_client::url_template`): `{date:YYYY/MM-DD}` (også
`YY`, `hh`, `mm`, `ss`; `{date+1:…}`, `{date-1:…}`), `{MAININSTANCE.AREA}` (et tall,
BOOL eller STRING i programmet, lest rett før hentingen, prosentkodet) og
`{secret:key}` (en hemmelighet på PLS-en, prosentkodet; adressen logges aldri og
vises ikke i statusen). `time_zone` er tom for PLS-ens egen klokke
(`localtime_r`), `UTC` eller en POSIX TZ-regel som `CET-1CEST,M3.5.0,M10.5.0/3`.
`days` (1–7) henter adressen én gang per dag, hver dato én dag lenger, og slår
sammen tabellene ved `join` (JSON-peker, tom = hele svaret) inn i det første
svaret; en senere dag som svarer 404, utelates, og statusen sier «1 of 2 days».
Evnen heter `url_templates`.

Labsjekk: sett PFC-ens tidssone til UTC i WBM og kildens sone til Norge; rett
etter midnatt norsk tid spør forespørselen etter den nye datoen. Før kl. 13 sier
statusen «1 of 2 days» og `Count` er 24; etter neste henting over kl. 13 er den 48.

### MQTT-meglere (runtime v0.66.0, Studio 0.999.253, plugin-API v1.36)

`datasources.json` kan også ha `mqtt`, en liste med meglere (evnen `mqtt`):

```json
{"format": 1, "mqtt": [{"name": "Home", "url": "mqtt://192.168.1.10", "username": "plc",
  "password_secret": "mqtt-pass", "keepalive_s": 60,
  "control": {"status": "MAININSTANCE.Mqtt_Home_Status", "age": "MAININSTANCE.Mqtt_Home_Age"},
  "topics": [{"filter": "home/+/temp", "qos": 1, "age": "MAININSTANCE.TEMPAGE",
              "values": [{"pointer": "/t", "path": "MAININSTANCE.OUTDOOR", "type": "REAL"}]}]}]}
```

- MQTT 3.1.1 med egen koding (`plc_runtime_client::mqtt`, delt med Studio) og samme tilkobling som
  webkildene (`datasources::open`, TLS med `mqtts://`, standardport 1883/8883). Én tråd per megler
  (`mqtt_sources.rs`), ren sesjon: abonnerer på alle emnene ved hver tilkobling.
- QoS 0 og 1 (PUBACK sendes). Emnefiltre med `+` og `#`; en melding går til alle emner som passer.
  Meldingen leses som JSON, ellers som tekst (tom peker gir hele teksten).
- Ny tilkobling etter 1 s, så dobbelt så lenge hver gang, høyst 30 s (1 s igjen etter en tilkobling
  som fikk abonnementet godtatt). PINGREQ når ingenting er sendt på halve keepalive-tiden; uten svar
  innen `timeout_ms` regnes forbindelsen som tapt.
- Status (INT): 0 tilkoblet og abonnert (og siste melding god), 1 venter, −1 forbindelse, −4 verken
  JSON eller tekst, −5 verdi, −6 hemmelighet mangler, −7 skriving, −8 megleren avviste CONNECT eller
  et emne (SUBACK 0x80). Alder (DINT) = sekunder siden siste melding på et av emnene, −1 før;
  `age` på et emne er det samme for det emnet. Skrives hvert sekund.
- Passordet hentes fra hemmeligheten `password_secret` ved hver tilkobling (lagres med
  `runtime.secrets.set`).
- I `runtime.datasources.status` står meglerne etter webkildene: `fetches` = antall meldinger,
  `bytes` = deres byte, `last_try_ms` = siste tilkoblingsforsøk. Navn er unike på tvers av webkilder
  og meglere.

Publisering (runtime v0.67.0, Studio 0.999.254, plugin-API v1.37, evnen `mqtt_publish`): `publish`
[{topic, path, type, min_interval_ms (100–3600000, 1000), every_s (0 = bare ved endring), qos, retain}]
og `status_topic`. Tråden leser variablene hvert 200. ms mens den er tilkoblet og sender en verdi som
er endret (høyst én gang per `min_interval_ms`) eller har stått i `every_s`; etter hver tilkobling
sendes alle én gang. Teksten er tallet slik JSON skriver det, `true`/`false`, eller STRING-en som
den er. Med `status_topic` har CONNECT siste vilje `offline` (QoS 1, retain), og tråden publiserer
`online` (retain) etter CONNACK. En megler kan bare publisere (ingen `topics`). Test:
`control::tests::an_mqtt_broker_publishes_the_programs_values`,
`mqtt_sources::tests::a_value_is_published_when_it_changes_or_its_time_has_come`.
Med en symbolkonfigurasjon i pakken (`symbols.json`) må hver publisert sti stå der med minst
lesing (v0.77.0): deploy avviser pakken før programmet byttes, og en oppstart med en slik pakke
lar datakildene være av med årsaken i statusen. Studio stopper bygget først. Verdier som kommer
inn (webkilder, abonnement), skrives av runtimen selv og begrenses ikke.

Test: `control::tests::an_mqtt_broker_fills_the_program_with_its_messages` (testmegler i
`mqtt_sources::tests::broker`: hemmelighet, abonnement, QoS 1, ny tilkobling, avvist emne).

Labsjekk: start en megler på en PC i labnettet (f.eks. Mosquitto med passordfil), lag en megler med
ett emne i Studio, lagre passordet som hemmelighet, bygg og last opp. Publiser
`mosquitto_pub -t lab/temp -m '{"t": 21.5}' -q 1`: verdien kommer i Watch og `Mqtt_<Navn>_Age`
starter på 0. Stopp megleren: `Status` = −1, verdien står; start den igjen: status 0 innen 30 s
uten noe fra Studio. Feil passord gir −8. Publisering: `mosquitto_sub -t 'plc/#' -v` viser
`plc/status online` og verdiene; endre en variabel i Watch og se den komme; trekk nettverkskabelen
til PFC-en: megleren skal gi `plc/status offline` etter keepalive-tiden.

### Home Assistant (runtime v0.78.0–v0.79.0, fjernet i v0.80.0)

Runtime v0.78.0 kunne melde programmet til Home Assistant fra en megler i `datasources.json`
(`home_assistant`, plugin-API v1.43). Fra v0.80.0 (plugin-API v1.45) er det borte fra runtimen og
datakildene: Home Assistant er utvidelsen `org.procerion.homeassistant`, en tjeneste runtimen starter
ved siden av seg selv (se `extensions/homeassistant`), satt opp i utvidelsens eget verktøy. Et program
lastet opp av Studio 0.999.288–0.999.292 med Home Assistant på en megler gir datakilder av på v0.80.0
(`datasources.json` har et felt runtimen ikke lenger kjenner); åpne prosjektet i en nyere Studio, som
flytter Home Assistant til utvidelsen, og last opp på nytt.

## Symbolkonfigurasjon (runtime v0.42.0, adapter 0.9.29, Studio 0.999.193)

Hva HMI-gatewayen på PLS-en kan nå, som Symbol Configuration i CODESYS. Programpakken kan ha
`symbols.json` (`bundle::SYMBOLS`, sist i `EXTRAS`):

```json
{"format": 1, "symbols": [{"path": "MAININSTANCE.PUMP", "access": "read"},
                          {"path": "MAININSTANCE.SETPOINT", "access": "read_write"}]}
```

- Med filen kan gatewayens pålogging (tjenesterollen `procerion-hmi`) bare lese og abonnere på de
  oppførte symbolene, bare skrive til dem med `read_write`, og bare som vanlig skriving (aldri force
  eller release). Avvisninger er `authentication`-feil som nevner stien.
- En oppført struktur eller FB-instans dekker medlemmene (`A.B` dekker `A.B.C` og `A.B[2]`); store og
  små bokstaver spiller ingen rolle.
- Brukere som logger inn (Studio) begrenses ikke. Uten filen når gatewayen alt, som før.
- Filen sjekkes før programmet byttes (deploy avvises ved feil), og tas i bruk før HMI-gatewayen
  startes (`Controller::apply_symbols`, også ved oppstart). En fil som ikke kan leses ved oppstart gir
  gatewayen ingen symboler i stedet for alle.
- Studio: «Legg til objekt» → «Symbol Configuration …» under en Procerion-PLS (`symbol_config.rs`),
  fanen viser byggets variabler med Les / Les og skriv, filter og egne stier. Bygget stopper når
  HMI-et på PLS-en bruker et signal som mangler (skrivende knapper/inndata krever «Les og skriv»), og
  når den tilkoblede runtimen er eldre enn v0.42.0.

Test: `control::tests::the_symbol_configuration_limits_what_the_hmi_gateway_reaches`, `symbols::tests`.

Labsjekk: last opp med HMI på PLS-en og en symbolkonfigurasjon som mangler ett signal (bygget skal
stoppe), legg det til, last opp, og sjekk at panelet viser verdier og at settpunkt kan skrives.
Runtimeloggen skal vise «symbol configuration with N symbols for the HMI gateway». Slett
konfigurasjonen og last opp: linjen skal ikke komme, og panelet virker som før.

## Oppdatering fra Studio (runtime v0.14.0, adapter 0.9.0, Studio 0.999.91)

`build-pfc200-runtime.ps1 -Package` (og labskriptet) legger runtimen, KNX-gatewayen og
EtherCAT-driveren i Studios runtimepakke (`packages/org.procerion.runtime/bin/runtime/linux-arm/`
med `runtime.toml`). Når Studio kobler til en runtime med eldre versjon på samme plattform,
står «Ny runtime tilgjengelig» i Runtime-tilkobling og i meldingslinjen. «Oppdater runtimen …»
ber om bekreftelse og sender filene som én oppdateringspakke over kontrollporten
(`procerion.update.begin/chunk/finish`, innlogget bruker). Runtimen sjekker plattform, versjon og
hver fils SHA-256, tar bare filer ved siden av seg selv (`procerion-runtime`,
`procerion-knx-gateway`, `drivers/<navn>/<fil>`), beholder de gamle som `.old`, stopper programmet
med utgangene av og KNX-gatewayen, og starter seg selv på nytt med samme argumenter og miljø
(`exec` på Linux, samme prosess-id). Det opplastede programmet lastes og startes som ved vanlig
oppstart. Mislykkes installasjonen, legges de gamle filene tilbake og den gamle runtimen kjører
videre; kan den nye ikke startes, legges de gamle filene tilbake og den gamle startes i stedet.

Fra v0.20.1 slipper runtimen programmet og I/O-en (K-bus, busser, drivere) før `exec`, og
markerer alle åpne filer close-on-exec. WAGOs DAL åpner `/var/run/dal.lock` og `/dev/kbus0`
uten close-on-exec; før v0.20.1 fulgte de med inn i den nye runtimen, som da stoppet på
«K-bus: DAL init … failed». En ny runtime lukker derfor arvede filer (over stderr) først ved
oppstart, så også en oppdatering fra v0.20.0 kommer opp igjen.
En runtime før v0.14.0 kan ikke oppdateres slik; den må få v0.14.0 med deploy-skriptet først.

Bussdriverne følger alltid med i pakken. Fra v0.51.0 (adapter 0.9.34, Studio 0.999.225, plugin-API
v1.29) melder runtimen driverne sine i statusen (`Snapshot.drivers`: navn, versjon, protokoller,
beskrivelse og om driveren kjører en buss nå), og tar også en oppdatering med sin egen versjon når
minst én fil er en annen enn den installerte (en ny driver ved samme runtime); er alt likt, avvises
den («has these files already»). Studio sammenligner driverversjonene i pakken med de runtimen
melder, og tilbyr «Nye bussdrivere tilgjengelig: profinet 0.8.0 → 0.9.0» når bare driverne er nye.
Runtimekortet i Runtime-tilkobling og statussiden på PLS-en viser bussdriverne og
hjelpeprosessene (HMI- og KNX-gateway). En runtime før v0.51.0 avviser sin egen versjon og melder
ingen drivere; der må runtimeversjonen bumpes for at en ny driver skal komme med.

### Signerte oppdateringer (runtime v0.74.0, adapter 0.10.4, plugin-API v1.41, Studio 0.999.272)

Fra v0.74.0 tar runtimen bare en oppdatering som er signert med en nøkkel den stoler på.
`build-pfc200-runtime.ps1 -Package` signerer pakkemappa med den hemmelige nøkkelen i
`PROCERION_UPDATE_KEY_FILE` (ellers `Documents/Procerion/Keys/procerion-update.key` når den
finnes): den skriver `update-signature.json`, en Ed25519-signatur over et manifest med versjon,
plattform og SHA-256 for hver fil. Adapteren sender fila med oppdateringen (bare til runtime fra
v0.74.0, som kjenner den), og runtimen sjekker at signaturen er fra en klarert nøkkel, at versjon
og plattform stemmer, og at hver fil i oppdateringen står i manifestet med sin sjekksum. En
oppdatering kan ha færre filer enn manifestet (adapteren holder igjen det en eldre runtime ville
avvist), aldri andre. Signaturfila installeres ikke. En oppdatering som er eldre enn runtimen som
kjører, avvises også, så en gammel signert versjon kan ikke legges tilbake fra Studio; å gå
tilbake krever skall på enheten.

- **Klarerte nøkler:** de innebygde (`crates/procerion-runtime/update-keys.pub`, én linje
  `procerion-update-key <base64> <kommentar>` per nøkkel) og `*.pub` i `update-keys/` ved
  `runtime.json`, for eksempel en OEM-nøkkel; bare den med skall på enheten kan legge dem til.
  Statusen melder `signed_updates` og nøkkel-id-ene (`update_keys`), og Studio sier fra før en
  oppdatering når pakken er usignert eller signert med en nøkkel runtimen ikke stoler på, og
  tilbyr ikke knappen da.
- **Utvikling:** `"updates": {"unsigned": true}` i `runtime.json` tar usignerte oppdateringer;
  runtimen logger det ved oppstart.
- **Nøkler:** `procerion-runtime update-key new FIL [KOMMENTAR]` lager en hemmelig nøkkel (skrives
  én gang, aldri over en annen) og skriver den offentlige linja; `update-key public FIL` skriver
  den igjen. Den hemmelige nøkkelen holdes utenfor repoet, med en kopi et trygt sted; den
  offentlige eksporten stopper på en hemmelig nøkkel. En ny nøkkel når runtimene i en versjon
  signert med den gamle.
- **Utgivelsesmapper:** `procerion-runtime sign-sums MAPPE [--key FIL]` skriver `SHA256SUMS`
  (som `sha256sum`) og `SHA256SUMS.sig`; `verify-sums MAPPE [--keys FIL]` sjekker dem mot de
  innebygde nøklene (og de ekstra).

Testet i `update_trust::tests`, `update::tests` og ende til ende i
`plugins/procerion/tests/control.rs` (usignert avvist, signert installert, runtimen starter igjen).

**Labsjekk:** oppdater PFC200 fra v0.73.0 til v0.74.0 fra Studio (v0.73.0 sjekker ikke ennå);
bygg så v0.74.0 på nytt usignert (flytt nøkkelen bort) og se at Studio advarer og runtimen
avviser; legg nøkkelen tilbake, bygg med en endret driver og se at oppdateringen tas og loggen
nevner nøkkelen.

## Prisserier (runtime v0.68.0, adapter 0.9.44, Studio 0.999.255)

En datakilde skriver en tid som `2026-12-09T13:00:00+01:00`, `…Z` eller `2026-12-09 12:00` (uten
forskyvning = UTC, brøkdeler av sekunder kuttes) som sekunder siden 1970-01-01 UTC når variabelen er et
heltall (LINT/DINT og de andre), aldri for REAL. Tolkningen ligger i klientcrate-en
(`datasources::timestamp_seconds`) og brukes både av runtimen og av Studios testhenting.
`UTC_SECONDS()` (i `abi/procerion_std.hpp`, systemklokken) gir LINT på samme form; derfor må adapteren
(som bygger programmet) være 0.9.44 eller nyere.

Biblioteket `libraries/energy-prices/0.1.0` (STruC++ 0.7.0, også OpenPLC med egen klokke):
`FB_PRICE_SERIES` (192 perioder, sjekk, sist godkjente serie, `Revision`, `Valid` bare når Now er dekket)
og `FB_PRICE_OPTIMIZER` (VAR_IN_OUT `Series`, billigste perioder før fristen). Studio fyller serien med
«Legg til prisserie …» under verdiene til en webkilde eller et MQTT-emne. Test:
`tests/energy_prices.rs` (krever STruC++ 0.8.1 og MSVC som de andre native testene).

Labsjekk: en webkilde mot en åpen spotpristjeneste (for eksempel
`https://www.hvakosterstrommen.no/api/v1/prices/2026/12-09_NO1.json`, felt `/time_start`, `/time_end`,
`/NOK_per_kWh`), bygg og last opp med `Main.st` fra biblioteket. Se i Watch at `Prices.Valid` er TRUE,
`Prices.Periods` er 96 (kvarter) eller 24, `CurrentPrice` stemmer med tjenesten for nåværende kvarter og
`Now` ligger nær `date +%s` på PFC-en. Sjekk at PFC-ens klokke går riktig (NTP i WBM).

## Bussdrivere (runtime v0.12.0)

Protokoller runtimen ikke kjører selv, kjøres av bussdrivere i egne prosesser, installert i
`drivers/<navn>/` med en `driver.toml` (kontrakten i `crates/driver`; se
[FELTBUSS-OG-ENHETSPAKKER.md](FELTBUSS-OG-ENHETSPAKKER.md)). Runtimen finner dem ved oppstart
(`drivers_dir`, standard `drivers` ved siden av konfigurasjonen), melder protokollene deres i
`capabilities.fieldbus` og sender `bus.scan` for dem til driveren. Driveren får et rent miljø
uten runtimens hemmeligheter. Den første er `procerion-ethercat` (`drivers/ethercat`): den skanner en EtherCAT-linje (med
kortene bak en BK1120) og kjører en EtherCAT-buss fra `fieldbus.json`. Runtimen lager da et delt
prosessbilde (`/dev/shm/procerion-drivers/` på Linux), starter driveren med bussen og bruker
bildet som én I/O-kilde fra bussens første enhets adresseområde. Statusen viser bussen med navn,
`online`/`lost`/`error` og driverens siste melding. Mens bussen kjører, avvises skanning av den.
Uten installert driver avvises en programpakke med EtherCAT-buss ved opplasting, som før.
Labskriptet installerer driveren i `drivers/ethercat/`.

Den andre er `procerion-profinet` (`drivers/profinet`, runtime v0.46.0): DCP-skanning av et
PROFINET-nett og `bus.configure` (Plugin-API v1.28) for å gi enheter stasjonsnavn og IP-adresse eller
få dem til å blinke. Runtimen melder protokollen i `capabilities.configure` når driverens manifest har
`actions = ["configure"]`. Syklisk PROFINET-data kommer senere, se [PROFINET.md](PROFINET.md).

## STRING (runtime v0.9.0, adapter v0.6.0, Plugin-API v1.13)

STRING-variabler kan leses, skrives og forces. Symboltabellen fra adapteren tar dem med, og
runtimen bruker STruC++-programmets eget feilsøkingsgrensesnitt (`procerion_variable_read/write`):
minnebildet er én lengdebyte og 126 byte UTF-8, så verdier over 126 byte kuttes ved et tegnskille.
Runtimen melder `variables.strings` i statusen. Studio og HMI-gatewayen sender bare STRING-symboler
til en runtime som melder det, så en eldre runtime (for eksempel v0.8 på en PFC som ikke er
oppdatert) fortsetter å lese resten; skriving og force av STRING får en forklaring. OpenPLC-pluginen
melder ikke `strings` og tar ikke STRING med i symboltabellen. Testet ende til ende
(`strings_are_read_written_and_forced_on_the_procerion_runtime`): lesing med æøå, skriving som
programmet følger (også `LEN`), force mens programmet tilordner hver scan, frigi, og HMI-gatewayens
lesing og skriving (også IEC-literal `'It$'s'`). KNX-bussen binder fortsatt ikke STRING.

## Skriving og force (runtime v0.8.0)

`runtime.write` over kontrollporten (Plugin-API v1.5) med modusene `write`, `force` og
`release`, maks 64 mål per kall:
- **write** setter verdien én gang (`procerion_variable_write`); programmet kan tilordne en annen
  verdi neste scan.
- **force** setter verdien og legger den i force-tabellen. Scan-løkken skriver den inn igjen i hver
  task: etter at inngangene og bussen er kopiert til programmet, og etter programmets kjøring før
  utgangene kopieres ut. En forcet inngang vinner altså over I/O, og en forcet utgang over
  programmet.
- **release** fjerner variabelen fra tabellen; programmet og inngangene eier den igjen.
- Skrivingen går i en kø som scan-tråden tar mellom to scan, som lesing. Er runtimen stoppet,
  skrives det med en gang, og forcene gjelder fra neste start.
- Forcene blir liggende når Studio kobler fra og ved stopp/start, og slettes ved deploy av et nytt
  program. Stopp sender fortsatt nuller til utgangene.
- Verdiene sjekkes mot typen før noe endres; et mål programmet avviser stopper kallet (målene før
  er brukt). Hver skriving logges på stderr med modus, stier og bruker.
- Testet: `tests/force.rs` (holdes mot programmet og mot inngangen, frigis, engangsskriving,
  feil lengde, nytt program, via kontrolleren både kjørende og stoppet) og Studios ende-til-ende-test
  (force og frigiving gjennom adapterprosessen mot en ekte runtime).
- **LAB 23.11.2026, PFC200 750-8212 (FW 04.04.03(26)) med K-bus (29 moduler) og 750-362-kobler:**
  runtime v0.8.0 installert over v0.7.0; det opplastede programmet ble lastet igjen. Gjennom adapter
  v0.5.0 over TLS: en engangsskriving av `TEMP_REAL` ble overskrevet av programmet neste scan; force
  av `TEMP_REAL = 999.5` holdt mot programmets tilordning i flere sekunder og slapp ved release;
  force av K-bus-inngangen `S28_AI1` (`%IW81`, 750-461) til 4321 vant over den fysiske verdien
  (180), og programmet regnet `TEMP_REAL = 432.1` fra den; etter release fulgte inngangen K-bus igjen.
  Hver skriving sto i runtime-loggen med modus, variabel og bruker. Ingen utganger ble forcet.

## Bygg og deploy fra Studio (steg 3c)

Studio bygger og laster opp på samme måte som for OpenPLC. Pakken `org.procerion.runtime` har
byggekjeden `procerion-strucpp`, og adapteren har både runtime- og compiler-rollen.

**Bygg** (`compiler.build`, i adapteren på PC-en):
1. Studio sjekker ST-kilden som for OpenPLC; begge byggekjedene bruker STruC++ 0.7.0.
2. STruC++ lager C++. Første gang installeres STruC++ i Studios verktøykatalog fra den
   verifiserte utgaven (`install-strucpp.ps1`).
3. Zig (`PROCERION_ZIG`, eller installert i verktøykatalogen ved første bruk) lager biblioteket på
   Windows og for Linux-mål fra Windows; g++ (`PROCERION_CXX`) på Linux, og Visual C++ bare når
   `PROCERION_VCVARS` er satt.
4. Resultatet er en **programpakke** (`program.prcpkg`) og en symboltabell, så Watch viser verdier.
   Byggeloggen har utskriften fra STruC++, så Studio kan vise feil med linjenummer.

**Programpakken** er én fil med biblioteket, `debug-map.json`, plattformen (for eksempel
`windows-x86_64` eller `linux-arm`) og SHA-256 for hver fil (`bundle.rs`, maks 64 MiB).
Runtimen avviser en pakke for en annen plattform. `PROCERION_TARGET` setter plattformen ved
krysskompilering.

**Deploy** (`runtime.prepare`, `commit`, `operation`):
- Adapteren sjekker at filen har SHA-256 og program som bygget, og at plattformen er runtimens.
- Pakken sendes over kontrollporten i biter på maks 512 KiB (`procerion.deploy.begin`, `chunk`,
  `finish`). Hver statusforespørsel fra Studio sender flere biter, så ingen kall blokkerer lenge.
- Runtimen skriver pakken til disk, sjekker SHA-256, pakker ut i en ny mappe og laster
  programmet. Først da stopper den scan-løkken mellom to scan, bytter program og starter igjen.
  Bussbindingene flyttes til det nye programmet.
- Passer ikke det nye programmet (laster ikke, feil plattform, bussvariabel mangler eller har
  feil type), kjører det gamle videre uendret.
- Planen melder `requires_stop: false` og `rollback: false`. Et program som er lastet, rulles
  ikke tilbake senere.
- `programs/current.json` byttes atomisk etter at programmet kjører, så runtimen laster samme
  program etter omstart. Eldre programmapper slettes.
- En runtime uten program starter tom (`EMPTY`) og venter på første deploy. Start avvises da.
- Studio tillater nå opplasting mens runtimen kjører; pluginen avgjør. OpenPLC-adapteren avviser
  fortsatt med «Stopp runtime før programmet lastes opp».

**Bussoppsett i programpakken** (runtime v0.4.0, plugin-API v1.8): pakken kan ha med
`bus.json` (layout), `bus-bindings.json` (`bindings` og `status` som i `bus`-delen av
konfigurasjonen, uten `dir` og `layout`) og `knx-gateway.json`. Studio legger dem ved når enheten
har KNX-oppsett. Ved deploy:
- Runtimen lager bussområdene i `<bus_root>/layout-<hash av layouten>` (standard
  `/dev/shm/procerion-bus/main` på Linux, `bus` ved siden av konfigurasjonen ellers;
  `bus_root` i konfigurasjonen). Samme layout beholder områdene og verdiene; en ny layout får nye
  områder, og de gamle står urørt til det nye programmet kjører.
- Med KNX sjekkes først at `procerion-knx-gateway` finnes ved siden av runtimen
  (`PROCERION_KNX_GATEWAY` overstyrer). Mangler den, avvises deploy før noe endres.
- Gatewayen stoppes, programmet og bussen byttes samlet (den gamle bussen lukkes, den nye åpnes for
  det nye programmet). Passer ikke bindingene, åpnes den gamle bussen igjen, den gamle gatewayen
  startes, og det gamle programmet kjører videre.
- Deretter startes gatewayen med `knx-gateway.run.json` (bussens plass fylt inn), og gamle
  bussmapper slettes.
- Et program uten bussoppsett etter et med, lukker bussen og stopper gatewayen. Uten bussoppsett
  i pakken og uten tidligere pakkebuss gjelder `bus` i konfigurasjonen som før.
- Ved oppstart åpnes bussen fra det installerte programmet og gatewayen startes.

Gatewayen er en egen prosess som runtimen starter inntil supervisoren finnes (`services.rs`).
Runtimen melder tilstanden i status (`services`: `knx-gateway`, `running`/`restarting`, omstarter,
siste avslutning; plugin-API v1.9), og Studio viser den i KNX-fanen.
Avslutter den, startes den igjen etter 1, 2, 4 … 30 s; et minutt uten feil nullstiller pausen.
På Linux får den SIGTERM når runtimen avslutter, også når runtimen drepes
(`PR_SET_PDEATHSIG`), så det aldri blir en foreldreløs gateway som holder skrivelåsen.

`procerion-runtime build Main.st OUT` gjør det samme bygget fra kommandolinjen (også
`program.prcpkg`). Med `--target linux-arm` krysskompileres programmet med `zig c++`
(`PROCERION_ZIG`), for eksempel for PFC200 fra Windows.

## Testet

- Scan-løkken med et testprogram i Rust: oppgaver på 10 og 30 ms kjører hvert scan og hvert
  tredje scan, lokaliserte bit og ord følger prosessbildet, og bussen går inn og ut (også
  status). Uendrede verdier publiseres ikke på nytt før perioden er gått. Feil type eller eier
  avvises. Scan-tråden holder syklusen og stopper rent.
- **Fra ST til kjørende program:** et ST-program med `%IX0.0`, `%QX0.0`, `%QW2` og to
  bussbundne variabler ble kompilert med STruC++ 0.7.0 og Visual C++, lastet i runtimen og kjørt
  med simulert I/O og bussen, både scan for scan, på scan-tråden og med `procerion-runtime`-
  programmet. Scantid 13–48 µs og jitter rundt 0,5 ms på Windows. Testen krever verktøyene og
  hoppes over uten `PROCERION_COMPILER` og `PROCERION_VCVARS` (eller `PROCERION_CXX`).
- **Kontrollporten (3b), automatisk:**
  - Adapterprosessen ble startet slik Studio starter den (`RpcClient`), og koblet til en runtime
    med testprogram over TLS med en egen test-CA (`plugins/procerion/tests/fixtures`, bare til
    test).
  - Disse virket: feil passord, innlogging, lesing, abonnement som følger inngangen, stopp med
    nuller på utgangene og uendrede verdier, start, `identity_mismatch` og ukjent symbol.
  - Når runtimen forsvinner, avsluttes abonnementet med `unavailable`.
  - Disse ble avvist: sertifikat uten riktig CA, `tcp://` mot TLS-port og ukryptert port utenfor
    loopback.
  - Det ekte STruC++-programmet ble lest gjennom kontrollporten med adresser fra variabelkartet,
    også fra `procerion-runtime`-programmet med passord fra miljøet.
- **Labskriptet med adapter-exe-en (17.11.):** innlogging, lesing, abonnement på 100 ms med
  løpende endringer, stopp, lesing mens stoppet, start og avmelding virket.
- **Deploy (3c), automatisk:**
  - `tests/deploy.rs` (runtime): en tom runtime avviser start. Et program uten den bundne
    bussvariabelen avvises, og runtimen forblir tom.
  - Neste program starter. Et nytt program byttes inn mens det gamle kjører, og den gamle
    identiteten avvises etterpå.
  - Et program som ikke passer, avvises mens det gamle kjører videre.
  - Pakken avvises ved feil plattform, endret byte, avkuttet fil og søppel, og ingenting blir
    liggende igjen. Opprydding beholder bare gjeldende program.
- **Fra Studios side** (`plugins/procerion/tests/deploy.rs`, krever verktøyene): adapterprosessen
  bygde ST til programpakke. En kompileringsfeil kom tilbake med logg.
  - Bygget ble lastet opp til en tom runtime, som startet. Et endret program byttet ut det
    kjørende, og en pakke med feil SHA-256 ble avvist.
  - Etter omstart lastet runtimen siste program, og eldre programmapper var ryddet bort.
  - Bygg pluss opplasting tok noen sekunder per program.
- **Med installert adapterpakke og labskriptet (17.11.), uten miljøvariabler:** adapteren fant
  Visual C++ med vswhere og STruC++ i verktøykatalogen. Bygg, opplasting til tom runtime og
  lesing av løpende verdier virket.
- **Studio-GUI (17.11.):** bygg og opplasting til lokal runtime virket. Et nytt taskintervall
  virket først etter at labskriptet sluttet å låse `cycle_ms`.
- Ikke prøvd: Linux på maskin, g++ og sanntidsprioritet. Se «WAGO PFC200» for status der.

## WAGO PFC200 (steg 6, påbegynt 17.11.2026)

**Deploy til PFC-en:** `.\scripts\procerion-pfc200-deploy.ps1 -Address 192.168.10.90 -Kbus`
krysskompilerer runtimen og KNX-gatewayen, stopper runtimen som kjører, installerer begge i
`/home/procerion` og starter runtimen i bakgrunnen (passordet for runtimens bruker skrives på
PFC-ens terminal). Logg: `/home/procerion/runtime.log`; stopp: `/home/procerion/stop.sh` (som
root). `-Foreground` starter i terminalen. Labskriptet `procerion-pfc200-lab.ps1` har de samme
valgene (`-Background`, `-NoStart`). `/dev/shm` er bare skrivbar for root på PFC-en; kjøres
runtimen som en annen bruker, sett `bus_root`. Testet 20.11.2026: oppsett, bakgrunnsstart,
runtimen kjører videre etter SSH-økten, `stop.sh`.

PFC200 G2 (750-8212, 750-8214 og de andre G2-variantene) har samme prosessor (TI AM335x,
Cortex-A8, 1 GHz, ARMv7 hard-float), 512 MB RAM og samme firmware-image. Runtimen og programmene
bygges for plattformen `linux-arm`.

**Krysskompilering på Windows, uten Docker eller WAGO-SDK:**
- Zig 0.17.1 installeres fra den verifiserte utgaven med `scripts/install-zig.ps1` i Studios
  verktøykatalog (`.studio/toolchains/zig-0.17.1`).
- **Runtimen:** `scripts/build-pfc200-runtime.ps1` bygger med `cargo zigbuild` for
  `armv7-unknown-linux-gnueabihf.2.28`. Resultatet er en ELF-fil på rundt 1,9 MB som krever glibc
  2.28 eller nyere (`libc`, `libdl`, `libpthread`). cargo-zigbuild lager `.bat`-innpakninger som
  ikke virker fra en sti med mellomrom. Skriptet legger derfor cachen på den korte 8.3-stien.
- **Programmet:** Studio sender plattformen til den tilkoblede runtimen med bygget (plugin-API
  v1.7: `Snapshot.target` og `compiler.build{target}`). Adapteren bygger da med `zig c++` for
  `linux-arm`, og installerer Zig første gang. Et program er rundt 170 KB. Uten tilkobling bygges
  det for PC-en, eller for `PROCERION_TARGET`. Runtimen avviser et program for feil plattform
  med beskjed om å bygge på nytt mens Studio er koblet til.
- Clippy for ARM-Linux går nå også her:
  `cargo-zigbuild clippy -p procerion-runtime -p procerion-bus -p procerion-runtime-adapter
  --all-targets --target armv7-unknown-linux-gnueabihf.2.28 -- -D warnings` (Zig i `PATH`,
  `CARGO_ZIGBUILD_CACHE_DIR` på en sti uten mellomrom).

**TLS:** `procerion-runtime certificate DIR --host ADRESSE [--host ...]` lager `ca.pem`,
`server.pem` og `server.key` (ECDSA P-256, gyldig i 10 år fra 1. januar inneværende år). CA-en
er engangs: nøkkelen kastes etter signeringen. Kommandoen kjøres på PFC-en, så servernøkkelen
aldri forlater enheten. Bare `ca.pem` hentes til Studio. Ved ny adresse lages et nytt sett, og
den nye CA-en velges i Studio. Klokken på PFC-en må gå riktig når sertifikatet lages.

**Labskript:** `scripts/procerion-pfc200-lab.ps1 -Address 192.168.x.y` krysskompilerer og kopierer
med `scp` til `/home/procerion`. Så skriver det `runtime.json`: simulert I/O (K-bus med `-Kbus`),
`realtime_priority` 55 (over avbruddstrådene, under WAGOs DAL-watchdog på 56), og kontrollporten på `0.0.0.0:7400` med TLS. Første gang lager det
sertifikat på PFC-en, og det henter CA-en til `target/procerion-pfc200-lab/ca-ADRESSE.pem`. Det
viser firmware, glibc, minne og klokke, og starter runtimen i terminalen over `ssh -t`.
Versjonen vises tre steder: «Bygd: procerion-runtime vX» etter krysskompileringen,
«Installert: …» fra `procerion-runtime --version` på PFC-en, og første linje når runtimen
starter. Runtimen har egen versjon i `crates/procerion-runtime/Cargo.toml` (fra 0.3.8, lik
navnet på release-filene); Studio viser den i statuslinjen («Tilkoblet · kjører · runtime 0.3.8»)
og under Runtime-tilkobling.
Root kan ikke logge inn over SSH på PFC-en, så skriptet logger inn som `admin` (`-User`) og
kjører oppsett og start med `su -c ... root`. Filene den har lastet opp eies deretter av root.

Passordet for runtimen leses på PFC-ens terminal, med ekko av, og gis runtimen i miljøet. Det
havner aldri i argumenter, filer eller logg. `-Fresh` sletter opplastede programmer, og
`-NewCertificate` lager nytt sertifikat. Uten `-Kbus` kan CODESYS kjøre videre; med `-Kbus`
må PLS-runtimen stå på «None».

**Første kjøring (17.11.2026, 750-8212):** firmware FW26 (04.04.03), kjerne 5.15 med
PREEMPT_RT, glibc 2.35, om lag 360 MB ledig minne. Runtimen kjørte ved siden av CODESYS. Studio
bygget for `linux-arm` med Zig, lastet opp over TLS og leste løpende verdier. Port 7400 var åpen
uten endringer i brannmuren.

Første måling (100 ms syklus, lite program): ingen overløp i 4900 scan, men scantiden var 0,93 ms
fordi hele det simulerte I/O-bildet (3 × 64 KB) ble kopiert hvert scan, og største jitter var
442 µs uten at vi visste når. Derfor kopierer scanen nå bare brukt I/O, låser minnet, venter på
absolutt tid og viser jitter for de siste sekundene og som histogram.

Testprogram: `examples/st/RuntimeSelfTest.st`, med signaler for Watch og Trace, 16 selvtester
(`Passed` = 16, `Failed` = 0) og `LoadLoops` for ekstra last.

**K-bus (18.11.2026, runtime v0.3.3):** `"io": {"kind": "kbus"}`, eller `-Kbus` i labskriptet.
PLS-runtimen må stå på «None» i WBM, fordi bare ett program kan eie DAL-en (ellers feiler
`Init`).

- **Lisens:** `libdal.so` er en del av WAGO-firmwaren og har ingen åpen lisens på enheten (DAL-
  kilden er WAGO-intern; SDK-repoet er MPL-2.0, men dekker ikke DAL). Crate-en `crates/wago-dal`
  (MIT) har derfor egne deklarasjoner av grensesnitt-tabellen (34 funksjonspekere, 136 byte på
  armv7), skrevet ut fra offentlige beskrivelser for samvirke. Ingen WAGO-header kopieres eller
  trengs, og biblioteket lastes med dlopen på enheten, aldri lenket eller distribuert.
- **Oppstart:** last `libdal.so.0`, `adi_GetApplicationInterface`, `Init`, `ScanDevices`, finn
  enheten `libpackbus`, `OpenDevice`, applikasjonstilstand «running» og én busssyklus.
- **Hver scan:** `read_inputs` leser inngangene fra forrige busssyklus
  (`ReadStart`/`ReadBytes`/`ReadEnd` fra byte 0). `write_outputs` skriver utgangene, kjører en
  busssyklus (`libpackbus_Push` via `CallDeviceSpecificFunction`) og trigger vakten. Utgangene
  når modulene altså med en gang, også nullene når løkka stopper.
- **Vakt:** DAL-vakten settes til runtimens vaktgrense når løkka starter, og stoppes når den
  slutter, men den slår ikke av utgangene (labtest 18.11.). Ved heng skriver runtimens vakttråd
  nuller og kjører en busssyklus (se «Vakt» over).
- **Prosessbildet** følger K-bus: moduler med bytedata (analog, spesial) først i modulrekkefølge,
  så digitale bit pakket i modulrekkefølge. 750-508 har også to diagnosebit på inngangssiden.
  Enkle digitale moduler har ingen typekode (I/O-Check viser dem som 750-9999/…).
- **Modultabell (v0.3.4):** DAL melder 12000 byte for begge områdene på 750-8212 (største
  mulige bilde). Runtimen leser derfor K-bus-infoen (`ldkc_KbusInfo_*` i
  `libdbuskbuscommon.so`, `wago_dal::kbus_info`, deklarert fra den offentlige CODESYS-
  referansen for CmpKBus) og skriver ved oppstart en tabell med posisjon, modul og adresse for
  inn- og utgangsdata. Den virkelige bildestørrelsen brukes som grense.
  Første rad er første modul etter kontrolleren, og adressene regnes fra starten av bildet som
  leses og skrives (bekreftet på labnoden: 750-459 på posisjon 7 får `%IW0`, 750-464 `%IW4`).
  16-kanals digitalmoduler oppgir ikke kanaltall i koden; tabellen bruker da bitbredden (v0.3.5).
- **Modultabellen i statusen (v0.5.1, plugin-API v1.10):** K-bus-adapteren tar vare på tabellen
  og sender den i statusen (`Snapshot.io`: posisjon, modul, artikkelnummer, forskyvning og
  størrelse i bit per område). Studio bruker den i enhetsvisningen («Les fra enheten» for
  PLS-stasjonen). Labtest 21.11.2026: alle 29 moduler kom gjennom adapteren fra 750-8212
  (`plugins/procerion/tests/control.rs`, `the_lab_pfc_reports_its_kbus_modules`, med
  `PROCERION_LAB_RUNTIME`, `PROCERION_LAB_RUNTIME_CA` og `PROCERION_LAB_RUNTIME_PASSWORD`),
  og Studios adresser stemmer med forskyvningene for alle 29.
- **Labnoden 192.168.10.90** (29 moduler): 173 inngangsbyte, 101 utgangsbyte. Byte- og
  spesialmoduler bruker `%IB0..167` og `%QB0..95`; digitale utganger er `%QX96.0..%QX100.5`
  (3×750-508, så to 16DO), digitale innganger `%IX168.0..%IX172.1` (diagnose fra 750-508, 3×4DI,
  2×8DI). Scan 4,1–4,6 ms på 10 ms, jitter maks 65 µs, `io_errors` 0.
- **Utgangsområdet** skrives fra byte 0 til høyeste brukte adresse. Et program som bare bruker
  digitale utganger, skriver derfor nuller i kontrollbytene til spesialmodulene (de står i ro).
- **Feil** i lesing, skriving eller busssyklus telles i `io_errors`; den første logges.
- **Test:** `examples/st/KbusTest.st` vandrer én utgang gjennom de 38 digitale utgangene på
  labnoden (`%QB96..100`, `Module` viser posisjonen) og viser de digitale inngangene. Første
  test 18.11. (v0.3.3) skrev til `%QB0..7`, som er kontrollbytene til spesialmodulene.
  Test 18.11. (v0.3.5): utgangene vandrer riktig, og stopp slår alle av. Inngangene er ikke
  testet ennå (ingen brytere tilkoblet).
- **Vakttest:** `examples/st/KbusWatchdogTest.st` slår på alle 38 digitale utganger og henger
  (Mode 1) eller overbelaster (Mode 2, `Load` 30000) etter 3 s. (`WatchdogTest.st` skriver
  `%QX0.0`, som på labnoden er en kontrollbyte i en spesialmodul.) Test 18.11. (v0.3.5):
  heng ble oppdaget etter 100 ms, men utgangene ble stående på (DAL-vakten slår dem ikke av);
  Mode 2 med 3000 iterasjoner ga 6 ms scan på 10 ms og dermed ingen overbelastning.
  Test 18.11. (v0.3.6): vakttråden meldte «Utgangene er slått av», men etterpå fikk I/O-Check
  ikke kontakt (tidsavbrudd, 0x3000274C), trolig fordi ingen kjørte busssykluser lenger:
  K-bus-tjenestene i firmwaren (modultabell, I/O-Check) ser ut til å bare svare i
  busssyklusene til den som eier DAL. I/O-Checks visning under heng i v0.3.5 var trolig
  gammel; lysdiodene på modulene er fasiten.
- **Tomgangssykluser (v0.3.7):** når ingen skanneløkke driver bussen (før første start, etter
  stopp og etter nødstopp), kjører en egen tråd en busssyklus hvert 20. ms med utgangene slik
  de sist ble skrevet (nuller etter stopp), som CODESYS i STOP.
- **Test 18.11. (v0.3.8), bekreftet med lysdiodene:** Mode 1 (heng): utgangene lyser i 3 s og
  slukker når vakten slår til. Mode 2 (overbelastning, `Load` 30000): runtimen stopper
  programmet og utgangene slukker. Stopp i Studio med Mode 0 slukker alle. I/O-Check kommer i
  Monitor i alle tre tilfellene, så tomgangssyklusene virker. Studio og labskriptet viste
  riktig runtimeversjon.

**Spesialmoduler (fra 18.11.):** funksjonsblokker i ST (MIT) skrevet fra de offentlige
modulmanualene; WAGOs biblioteker (`.lib`/`.EXP` i `3rd-party/wago-manuals/Libraries_BA`) leses
ikke. Rekkefølge: seriell, DALI 753-647, MP-Bus 750-643 (Belimo; ikke EnOcean), KNX
753-646/753-1646 (først undersøke hva som er offentlig). Blokkene får modulens bytes som
`VAR_IN_OUT`-tabeller med fast størrelse (`SerIn AT %IB140 : ARRAY[0..5] OF BYTE`). Pekere går
ikke: `IEC_BYTE` i STruC++ er en innpakning med tvangsverdi, så `POINTER TO BYTE` hopper feil;
`ARRAY[*]` i `VAR_IN_OUT` kompilerer ikke ved tilbakeskriving.
- **Seriell (`libraries/wago-serial/0.1.0`):** `FB_SERIAL` (kjerne, 48-byte bildekopi) og
  `FB_SERIAL_4/6/8/24/48` etter bildestørrelse. Init med IR/IA, sending i biter med TR/TA og
  OL, mottak med RR/RA og IL. `Layout` 0 = 750-650 (IL bit 4–6, BUF_F bit 3), 1 = 750-652 (IL
  bit 3–5 + S1 bit 0–2, BUF_F bit 6, linjefeil i S1). Testet mot simulerte moduler i
  `tests/wago_serial.rs` (krever STruC++); `Main.st` er en ekko-test for labnoden. På
  riggen 19.11. (v0.3.9): init på posisjon 24–26 etter 5 skann (også 750-650/003-000 med
  `Layout` 0), 12 byte sendt på 25 og 26 på 6 skann. Ekkotest med kabel og `Layout` for
  posisjon 24 ved mottak gjenstår.

- **DALI (`libraries/wago-dali/0.1.0`):** `FB_DALI_EASY` for 753-647 i Easy-modus (fabrikkinnstilling):
  kortadresser, grupper, kringkasting og scener som trykknapper (kort 0,1 s, langt `DimTimeS`),
  status PÅ og feil. Testet i `tests/wago_dali.rs`; kjørt på riggen uten lamper. Full-modus
  (postkasse) er ikke beskrevet i manualen.

- **MP-Bus (`libraries/wago-mpbus/0.1.0`):** `FB_MPBUS` for 750-643: modulprotokollen med
  vippebitene DR/DA i C1/S1, hver melding delt i to pakker (DPID 0/1) med felles
  transaksjonsnummer i siste byte, og meldingskodene INIT, TEST, COM_T0/T1/T2 og FM
  (adresseringsmakroer). Testet mot simulert modul i `tests/wago_mpbus.rs`. På riggen 19.11.
  (posisjon 13): Ready, 4 av 4 modultester kom riktig tilbake, MP-Bus-forsyning til stede.
  Innholdet i MP-telegrammene (Belimos kommandoer og skalering) står ikke i manualen, så
  enhetsblokker for spjeld/ventiler venter på en offentlig beskrivelse eller opptak fra en motor.

**Gjenstår på PFC200:**
- K-bus på maskinvaren: innganger (brytere ikke tilkoblet ennå), feilsituasjoner (modul
  trukket ut, bussfeil) og hva som skjer med utgangene når runtime-prosessen drepes.
- Lengre jittermåling med K-bus under last.
- Oppstart som tjeneste med bruker uten passord i fil (hashede brukere).

## Neste steg

- **PFC200:** se over.
- Brukere med hashede passord i runtimen (oppsett fra Studio), skriving/force over
  kontrollporten, og bussoppsett fra Studio ved deploy (steg 4, Signaler-siden).
- Senere: binding av STRING og tabeller, gjenbruk av lesebuffere i bussen (unngå allokering per
  scan) og retain-variabler.

### Operatørpålogging på HMI-panelene (v0.75.0, Studio 0.999.273)

Fra v0.75.0 kan HMI-gatewayens tjenesteinnlogging kalle `runtime.users.verify`, så operatører logger
inn på panelene med runtimens brukere og får rollene deres (se HMI-KOMMUNIKASJON.nb.md, Sikkerhet).
En avvist innlogging venter 1 s, og bare navnet logges, som for OPC UA-serveren. En administrators
innlogging kan også kalle den, for en gateway på en PC; andre brukere kan ikke. Runtimen starter nå
også gatewayen med journal, `hmi-journal.jsonl` ved HMI-nøkkelen (alarmer, skrivinger med brukeren
og pålogginger med bare navnet; roteres ved 10 MiB).

**Labsjekk:** med et HMI der designet har operatørpålogging: legg til en operatør og en ingeniør i
Brukere og roller, last opp, åpne panelet: en skriving ber om pålogging, operatøren skriver, en
ingeniørknapp avviser operatøren, fem feil passord gjør at panelet venter, og `hmi-journal.jsonl`
har brukeren med hver skriving.

### PIN-koder for HMI-panelene (v0.76.0, Studio 0.999.274)

En bruker kan ha en PIN-kode på 4 til 8 sifre ved siden av passordet (Brukere og roller i Studio,
`pin` i `runtime.users.set`). Runtimen lagrer bare en HMAC-SHA256 av koden under en tilfeldig nøkkel
i `users.json`, så en PIN finner brukeren sin straks, og to brukere kan ikke ha samme. HMI-gatewayens
tjeneste og administratorer kan sjekke en PIN med `runtime.users.verify {pin}`; OPC UA-serveren kan
ikke. Feil PIN venter 1 s og logges uten sifrene, og ti feil i minuttet stenger PIN-pålogging i ett
minutt (passord virker fortsatt). På panelene tilbys PIN bare når visualiseringen tillater det, og
sider kan holdes for en rolle: verdiene deres forlater ikke gatewayen før noen med rollen har logget
inn. Berøring av panelet holder påloggingen i live.

**Labsjekk:** gi en operatør en PIN, kryss av PIN i visualiseringens påloggingsoppsett og gi én side
rollen ingeniør, last opp: panelet logger inn med PIN på tastaturet, ingeniørsiden viser en hengelås og
ingen verdier for operatøren (se WebSocket-rammene i nettleseren), en ingeniør ser den, en annen bruker
kan ikke ta samme PIN, elleve feil PIN-er stenger PIN-pålogging i et minutt, og en berøring nå og da
holder operatøren pålogget forbi utloggingstiden.

## Livstegn for HMI-et (v0.64.0)

`runtime.read` gir `scans`: antall sykluser siden start, eller 0 når programmet er stoppet.
`runtime.subscribe` med `heartbeat: true` sender en oppdatering hver gang telleren endres, også når ingen
verdier er endret (plugin-API v1.34, evnen `life`). HMI-gatewayen abonnerer på denne måten, og panelene
puster langs kanten bare så lenge telleren går. Se meldingen `life` i docs/HMI-KOMMUNIKASJON.md.

Labsjekkliste:

- Gatewayen på PFC-en mot et program som kjører: kanten puster grønt i nettleseren og i `procerion-visu`.
- Stopp programmet fra Studio: kanten blir grå innen 2 s, og grunnen står i verktøytipset og statuslinjen.
- Trekk ut nettverkskabelen mellom panelet og PFC-en: kanten blir grå innen fristen.
- `kill -STOP` på gatewayprosessen (frosset gateway): kanten blir grå. Etter `kill -CONT` puster den igjen.
- En gateway eldre enn 0.999.248 eller en runtime eldre enn v0.64.0 gir grå kant med forklaring.
