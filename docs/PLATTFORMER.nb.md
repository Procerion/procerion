# Målplattformer og capabilities

English: [PLATTFORMER.md](PLATTFORMER.md).

Leverandørenes dokumentasjon beskriver deres produkter; den beviser ikke at
Procerion kan programmere dem. Støtte erklæres per modell og firmware, med
testdato og reproduserbare tester.

## Procerion Runtime

| Plattform | Status |
|---|---|
| Windows x64-PC | Kjører, brukes av Simuler-knappen i Studio og testene. Simulert I/O og nettverks-I/O (Modbus, BACnet/IP, EtherNet/IP, KNXnet/IP). |
| Linux x64-PC | Kjører, samme I/O som Windows; EtherCAT- og PROFINET-driverne krever rå socket (`CAP_NET_RAW`). |
| WAGO PFC200 (ARMv7, f.eks. 750-8212) | Første maskinvaremål. Krysskompilert med Zig (`armv7-unknown-linux-gnueabihf`, glibc ≤ 2.28). K-bus gjennom WAGOs abstraksjonslag, sanntidsscan med `SCHED_FIFO`, RUN/STOP-bryter, valg i WBM som egen runtime. |
| Phoenix Contact PLCnext (f.eks. AXC F 2152) | Planlagt. Phoenix Contact dokumenterer andre runtimer som apper gjennom ANSI-C-grensesnittet. |
| Raspberry Pi og andre ARM Linux-kort | Planlagt sammen med utgivelsespakkene (bare nettverks-I/O). |

### WAGO PFC200

Andre generasjon (f.eks. 750-8212) har én Cortex-A8-kjerne på 1 GHz, 512 MB
RAM, 4 GB flash og sanntids-Linux med PREEMPT_RT. WAGO dokumenterer K-bus-
tilgang fra egne applikasjoner via ADI/DAL når CODESYS er stoppet (bare én
bussmaster). Bindingene i `crates/wago-dal` er deklarert fra offentlig
dokumentasjon og lastes med `dlopen`; ingen WAGO-header er kopiert.

Målt på en 750-8212 (firmware 26): 1 ms syklus uten overskridelser, de fleste
scan innen 50 µs etter fristen, en hale på opptil 0,7 ms fra tråder med høyere
prioritet (K-bus, CODESYS, Ethernet). Se
[PROCERION-RUNTIME.md](PROCERION-RUNTIME.md).

## OpenPLC

OpenPLC støttes som alternativ runtime gjennom `plugins/openplc` (bygg,
opplasting, start/stopp, Watch, force). Den endres aldri, og Studio
distribuerer den ikke. Programmer for OpenPLC kompileres med STruC++ 0.7.0,
så noen nyere språkformer avvises for det målet med forklaring.

## Andre kontrollere

Kontrollere som ikke kjører et Procerion-program kan nås gjennom utvidelser: en
enhetsadapter for å lese punkter (og senere skrive), et verktøy for
administrasjon, og senere en compiler-adapter der plattformen tillater det. Se
[INTEGRASJONER.nb.md](INTEGRASJONER.nb.md).

## Capability-modell

En målprofil har minst leverandør, modell-ID, maskinvarerevisjon,
firmware-intervall, transport, autentisering, byteorden, minnegrenser og status
for: identify, read, subscribe, write, compile, deploy, start/stop, watch,
force, breakpoints, step, retain, rollback og runtime-erstatning.

Statusen er «implementert og testet», «planlagt», «ukjent» eller «ikke
støttet», med testdato og lenke til beviset. Det finnes ingen enkelt boolsk
`supports_plc`, og en familie arver ikke løfter fra én modell. Studio skjuler
eller deaktiverer handlinger med forklaring; verten håndhever samme sjekk.
