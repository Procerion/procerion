# Plugin-API v1

English: [PLUGIN-API.md](PLUGIN-API.md).

Dokumentet har to deler. **Låst** (v1.1–v1.51) er implementert, har JSON Schema og
kontrakttester, og endres bare bakoverkompatibelt. **Planlagt** er design som ennå ikke
er implementert; det kan endres før det låses.

| Del | Status | Kode |
|---|---|---|
| Transport, `plugin.initialize`, capabilities | Låst i v1.1 | `crates/runtime` |
| `runtime.connect/probe/createFirstUser/status/start/stop` | Låst i v1.1 | `crates/runtime`, `plugins/openplc` |
| Symboler, typede verdier, `runtime.read` | Låst i v1.1 | `crates/runtime/src/variables.rs` |
| Deploy: `runtime.prepare/commit/operation` | Låst i v1.2 | `crates/runtime/src/deploy.rs`, `plugins/openplc/src/deploy.rs` |
| Bygg: `compiler.build/operation` | Låst i v1.3 | `crates/runtime/src/compiler.rs`, `plugins/openplc/src/compiler.rs` |
| Typede feil: `error.data.kind` | Låst i v1.4 | `crates/runtime/src/error.rs` |
| Skriving og force: `runtime.write` | Låst i v1.5 | `crates/runtime/src/write.rs`, `plugins/openplc/src/variables.rs` |
| Abonnement: `runtime.subscribe/unsubscribe`, varselet `runtime.update` | Låst i v1.6 | `crates/runtime/src/subscribe.rs`, `plugins/openplc/src/subscribe.rs` |
| Plattform: `Snapshot.target`, `compiler.build{target}` | Låst i v1.7 | `crates/runtime/src/lib.rs`, `crates/runtime/src/compiler.rs`, `plugins/procerion` |
| Pakkefiler: `compile.package_files`, `compiler.build{files}` | Låst i v1.8 | `crates/runtime/src/compiler.rs`, `plugins/procerion` |
| Hjelpeprosesser: `Snapshot.services` | Låst i v1.9 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/services.rs` |
| Egen I/O-buss: `Snapshot.io` | Låst i v1.10 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/kbus.rs` |
| Koblere: `Snapshot.remote_io`, `IoBus.address/sizes` | Låst i v1.11 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/modbus_io.rs` |
| Enhet: rollen `device`, `device.points`, `quality` på lesinger | Låst i v1.12 | `crates/runtime/src/device.rs` |
| STRING: typen `STRING` (UTF-8, høyst 126 byte) og evnen `variables.strings`; verter sender ikke STRING-symboler til en runtime uten den | Låst i v1.13 | `crates/runtime/src/variables.rs`, `crates/procerion-runtime`, `plugins/procerion` |
| Feltbuss: `bus.scan` (enhetene på en buss med posisjon, adresse, identitet nøklet som katalogens `[identity.<protokoll>]` og moduler), evnene `fieldbus` (protokollene runtimen kjører fra `fieldbus.json`) og `scan`, og `IoBus.name/state/message` (`online`, `lost`, `error`) | Låst i v1.14 | `crates/runtime/src/bus.rs`, `crates/procerion-runtime/src/modbus_io.rs`, `plugins/procerion` |
| Sertifikat: `runtime.certificate` henter sertifikatkjeden runtimen presenterer, uten å stole på den og uten å sende noe etter håndtrykket (navn, gyldighet, CA-flagg, SHA-256 og PEM per sertifikat), så verten kan vise den og stole på kjedens egen CA | Låst i v1.15 | `crates/runtime/src/certificate.rs`, `plugins/procerion/src/certificate.rs` |
| Oppdatering: evnen `update` og `runtime.update` (`{dir}`: en mappe i runtimepakken med `runtime.toml` og filene; svar `{version, restarting}`). Adapteren sender filene som én oppdateringspakke over kontrollporten (`procerion.update.begin/chunk/finish`); runtimen sjekker plattform, versjon og SHA-256, beholder de gamle filene som `.old` og starter seg selv på nytt | Låst i v1.16 | `crates/procerion-runtime/src/update.rs`, `plugins/procerion/src/update.rs` |
| Scope (v1.18): `runtime.scope.start` (`program`, `channels`, `task`, `every`, `samples`) → `{recording, task, period_ns, every, samples}`, `runtime.scope.read` (`recording`, `after`, `max`) → `{recording, first, times_ns, values, next, lost, running, message}`, `runtime.scope.stop`, evnen `scope`. Runtimen tar opp etter hver kjøring av tasken med taskens frigivelsestid; se [SCOPE.md](SCOPE.md) | Låst i v1.18 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs` |
| Scope-trigger (v1.19): `trigger` i `runtime.scope.start` (`channel`, `edge` rising/falling/both, `level`, `pre` %, `window` samplinger, `single`); `read` med `after` = siste utsnitt gir neste utsnitt med `trigger_ns`, `frame` og `armed`; evnen `scope_trigger` | Låst i v1.19 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs` |
| Svart boks (v1.20): `blackbox.json` i programpakken (`channels`, `task`, `every`, `window`, `pre`, `trigger`, `on_watchdog`, `keep`, `min_interval_s`); `runtime.blackbox.list` → `{configured, channels, task, suppressed, recordings: [{id, saved_ms, reason, samples, bytes}], message}`, `runtime.blackbox.get {id}` → opptaket (`program`, `task`, `period_ns`, `channels`, `trigger_ns`, `times_ns`, `values`), `runtime.blackbox.save`, `runtime.blackbox.delete {id}`; evnen `blackbox` | Låst i v1.20 | `crates/runtime/src/blackbox.rs`, `crates/procerion-runtime/src/blackbox.rs` |
| Hendelser i opptak (v1.21): `ScopeEvent {sample, time_ns, kind, text}` (`kind` write/force/release/overrun) i `ScopeData.events` og `BlackBoxRecording.events`; en skriving hører til den første samplingen som viser den, en overskridelse til den siste før; evnen `scope_events` | Låst i v1.21 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs`, `crates/procerion-runtime/src/scan.rs` |
| Notiser og opplastinger i opptak (v1.22): `runtime.scope.note` (`kind` = `alarm`, `text` 1–200 tegn på én linje) stempler en hendelse ved den nyeste samplingen i skopets opptak og den svarte boksen, og HMI-gatewayens pålogging kan bruke den; hendelsestypene `upload` (første sampling etter en opplasting som opptaket fortsetter gjennom, ellers den siste før) og `alarm`; evnen `scope_notes` | Låst i v1.22 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs`, `crates/procerion-runtime/src/scan.rs`, `crates/studio/src/hmi_gateway.rs` |
| Svart boks ved alarmer (v1.23): `ScopeNote.raised` (sendes bare når den er sann, og bare til en runtime med evnen) sier at alarmen kom; med `on_alarm: true` i `blackbox.json` (skrives bare når den er på) lagrer runtimen vinduet rundt alarmen, med årsaken `alarm: <tekst>`, høyst hvert `min_interval_s`; evnen `alarm_saves` | Låst i v1.23 | `crates/runtime/src/scope.rs`, `crates/runtime/src/blackbox.rs`, `crates/procerion-runtime/src/control.rs`, `crates/procerion-runtime/src/blackbox.rs`, `crates/studio/src/hmi_gateway.rs` |
| Notater fra en IDE (v1.24): `runtime.scope.note` med `kind` = `note`, og valgfritt `recording` + `time_ns` (begge eller ingen) for en sampling i et skopopptak; runtimen setter notatet der og i den svarte boksen ved samme øyeblikk (via tiden siden programmet startet), når bufferne har det; `raised` bare for `alarm`; evnen `user_notes` | Låst i v1.24 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/scope.rs` |
| Alarmhistorikk på PLS-en (v1.25): programpakken kan ha `alarms.json` (`format` 1, `alarms` med `name`, `message`, `severity` 1–4, `active` og valgfri `unacked` som BOOL-stier, `keep` 100–10000, standard 1000); runtimen fører `raised`/`cleared`/`acknowledged` (og `suppressed` når det kom mer enn 120 i minuttet) med `seq` over hele historikken og `time_ms` etter PLS-ens klokke; `runtime.alarms.history` {`after`, `max` ≤ 2000} gir hendelsene eldste først med `configured`, `alarms`, `last` (lavere enn en lest `seq` = ny historikk) og `more`; HMI-gatewayens pålogging kan bruke metoden; evnen `alarm_history` | Låst i v1.25 | `crates/runtime/src/alarms.rs`, `crates/procerion-runtime/src/alarm_history.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/alarm_history.rs` |
| Tømme alarmhistorikken (v1.26): `runtime.alarms.erase` (ingen parametre, bare en brukers pålogging, ikke HMI-gatewayens) gir `{erased, seq}`; historikken fortsetter med hendelsen `erased` (`alarm` tom, `severity` 0, `message` med antall og bruker) og alarmene som er på som `raised`; `seq` teller videre, og en leser kaster det den har fra før `erased`; evnen `alarm_erase` | Låst i v1.26 | `crates/runtime/src/alarms.rs`, `crates/procerion-runtime/src/alarm_history.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/alarm_history.rs` |
| PLS-alarmer som merker i opptakene (v1.27): runtimen noterer selv hver `raised`/`cleared`/`acknowledged` (og `suppressed`) fra `alarms.json` som alarmhendelse i scope-opptaket og den svarte boksen, og en alarm som kommer lagrer vinduet når `blackbox.json` har `on_alarm`; teksten er «raised: melding (navn)». Med evnen `alarm_marks` sender ikke HMI-gatewayen eller IDE-en `runtime.scope.note` for de samme alarmene (radene merket `plc`), så de ikke merkes to ganger | Låst i v1.27 | `crates/procerion-runtime/src/control.rs` (`mark_alarms`), `crates/studio/src/hmi_gateway.rs`, `crates/studio/src/visu_designer.rs` |
| Enheter satt opp over bussen (v1.28): `bus.configure` (`protocol`, `interface`, `device` = det skanningen ga, for PROFINET MAC-adressen, og `action`: `name` med `name` og `permanent`, `ip` med `ip`, `mask`, valgfri `gateway` og `permanent`, eller `signal`) → `{protocol, message, device}` (enheten lest på nytt når bussen kan si det); evnen `configure` lister protokollene. Bare en brukers pålogging. En bussdriver sier det med `actions = ["configure"]` i `driver.toml` og svarer forespørselen `configure` med `configured` | Låst i v1.28 | `crates/runtime/src/bus.rs`, `crates/driver`, `crates/procerion-runtime/src/drivers.rs`, `drivers/profinet`, `crates/studio/src/bus_devices.rs` |
| Bussdrivere i statusen (v1.29): `Snapshot.drivers` (per driver `name`, `version`, `protocols`, `description`, `running` = kjører en buss nå), så verten kan vise dem og tilby nye drivere ved samme runtimeversjon | Låst i v1.29 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/drivers.rs`, `crates/procerion-runtime/src/status_page.rs`, `crates/studio/src/runtime.rs` |
| Nullstille RETAIN (v1.30): `runtime.retain.reset` (ingen parametre, bare en brukers pålogging) godtas bare når programmet er stoppet; runtimen laster det installerte programmet på nytt med startverdiene (også RETAIN og PERSISTENT), sletter de lagrede verdiene og lar programmet stå stoppet; svaret er `{retained}`; evnen `retain_reset` | Låst i v1.30 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/control.rs`, `crates/procerion-runtime/src/deploy.rs`, `crates/studio/src/runtime.rs` |
| Beholdte variabler i symboltabellen (v1.31): `symbolTable.retained` (valgfri) lister stiene til RETAIN- og PERSISTENT-variablene runtimen beholder; mangler feltet, sier pluginen ikke noe om det. Procerion-adapteren fyller det fra STruC++ sin debug-map; Studio viser listen i en GVL med `VAR_GLOBAL RETAIN`/`PERSISTENT` | Låst i v1.31 | `crates/runtime/src/variables.rs`, `crates/procerion-runtime/src/toolchain.rs`, `crates/studio/src/retained_view.rs` |
| Oppskrifter på PLS-en (v1.32): en programpakke kan ha `recipes.json` (`format` 1, `definitions` med `name`, `control` = programmets INT-variabler `load`/`save`/`loaded`/`status`, `variables` med `path`/`type` og `recipes` med `name` og én verdi per variabel som i `runtime.write`, null = skrives ikke). Programmet setter `load` (eller `save`) til oppskriftens nummer fra 1; runtimen skriver verdiene mellom to scan (eller lagrer programmets verdier i en fil på PLS-en), setter `loaded` og `status` (1 lastet, 2 lagret, −1 ingen slik oppskrift, −2 skriving feilet, −3 lagring feilet) og `load`/`save` tilbake til 0. En lagret verdi brukes til pakken gir den samme verdien en ny verdi. `runtime.recipes.list` (ingen parametre, bare en brukers pålogging) gir oppskriftene med verdiene PLS-en laster nå og `saved_ms`; evnen `recipes` | Låst i v1.32 | `crates/runtime/src/recipes.rs`, `crates/procerion-runtime/src/recipes.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/recipes.rs` |
| Scope: auto og trigger på overskridelser (v1.33): `ScopeTrigger.source` (`channel` standard, `overrun` = utsnitt når den opptatte tasken overskrider syklusen; kanal/flanke/nivå brukes da ikke) og `ScopeTrigger.auto` (et utsnitt også når ingenting har trigget på ett utsnitt etter at triggeren ble klar); `ScopeData.reason` (`auto`/`overrun`) for utsnitt som ikke kom av kanaltriggeren; evnen `scope_auto` | Låst i v1.33 | `crates/runtime/src/scope.rs`, `crates/procerion-runtime/src/scope.rs`, `crates/studio/src/scope.rs` |
| Datakilder (v1.35): `datasources.json` i programpakken (web-JSON hentet med GET i runtimens egne tråder, verdier plukket ut med JSON-peker og skrevet inn i programmet med status, alder og «hent nå»), `runtime.datasources.status`, `runtime.secrets.set`/`runtime.secrets.list` (hemmeligheter for overskrifter, bare på PLS-en, aldri tilbake eller i logg); evnen `data_sources` | Låst i v1.35 | `crates/runtime/src/datasources.rs`, `crates/procerion-runtime/src/datasources.rs`, `crates/studio/src/data_sources.rs` |
| MQTT-meglere blant datakildene (v1.36): `mqtt` i `datasources.json` (MQTT 3.1.1, abonnement med QoS 0/1 i én tråd per megler, ny tilkobling med økende ventetid, passord fra en hemmelighet på PLS-en), status `-8` når megleren avviser tilkoblingen eller et emne, meglerne står etter webkildene i `runtime.datasources.status`; evnen `mqtt` | Låst i v1.36 | `crates/runtime/src/mqtt.rs`, `crates/procerion-runtime/src/mqtt_sources.rs`, `crates/studio/src/data_sources.rs` |
| MQTT-publisering (v1.37): `publish` per megler (emne uten jokertegn, variabel, type, `min_interval_ms`, `every_s`, QoS 0/1, `retain`; verdien som tekst, alle publiseres én gang etter hver tilkobling) og `status_topic` (`online` med retain, siste vilje `offline`); en megler kan bare publisere; evnen `mqtt_publish` | Låst i v1.37 | `crates/runtime/src/datasources.rs`, `crates/procerion-runtime/src/mqtt_sources.rs`, `crates/studio/src/data_sources.rs` |
| Brukere og roller (v1.38): hver innlogging har en rolle (`viewer` < `operator` < `engineer` < `admin`); `Snapshot.login` {name, level, source runtime/device/environment}; runtimen har egne brukere (`runtime.users.list` for alle, `runtime.users.set`/`delete` for administratorer, `runtime.users.password` for eget passord); et kall utover rollen gir den nye feiltypen `forbidden`, som ikke avslutter økten; evnen `users` | Låst i v1.38 | `crates/runtime/src/users.rs`, `crates/procerion-runtime/src/users.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/runtime_users.rs` |
| Sertifikatlager (v1.39): `runtime.certificates.list` (se) gir kontrollportens sertifikat (kjede, verter, dager igjen, om runtimen har CA-nøkkelen), en ventende signeringsforespørsel og listene over klarerte, avviste og utstedere; `runtime.certificates.renew{hosts, days?}` lager ny nøkkel og nytt sertifikat fra runtimens egen CA (ny CA når nøkkelen ikke finnes; `new_authority` ber verten stole på den); `runtime.certificates.request{hosts}` lager en CSR med nøkkelen på enheten, og `runtime.certificates.install{pem}` tar sertifikatet en annen CA utstedte; `runtime.certificates.trust/reject/delete{sha256 \| pem, issuer?}` endrer listene; alt unntatt `list` krever administrator; evnen `certificates` | Låst i v1.39 | `crates/runtime/src/certificate.rs`, `crates/procerion-runtime/src/certificate.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/runtime_certificates.rs` |
| OPC UA-server på PLS-en (v1.40): en programpakke kan ha `opcua.json` (`OpcuaSetup {format, host, port, writes, anonymous, security_none, interval_ms}`); runtimen skriver da `opcua-symbols.json` (programmets elementære variabler, skrivbare etter symbolkonfigurasjonen) og starter `procerion-opcua`, som logger inn på kontrollporten som tjenesten `procerion-opcua` (bare status, read, write, subscribe og `runtime.users.verify`). `runtime.users.verify{name, password}` gir `{login}` med brukerens rolle, eller ingen; serveren gir hver OPC UA-klient rollen til den runtimebrukeren | Låst i v1.40 | `crates/runtime/src/opcua.rs`, `crates/runtime/src/users.rs`, `crates/procerion-runtime/src/opcua.rs`, `crates/opcua-server`, `crates/studio/src/plc_opcua.rs` |
| Signerte oppdateringer (v1.41): `Capabilities.signed_updates` (runtimen tar bare oppdateringer signert med en nøkkel den stoler på) og `Capabilities.update_keys` (id-ene til nøklene, de første 8 bytene av den offentlige nøkkelens SHA-256 som hex). Oppdateringen kan ha `update-signature.json` (Ed25519-signatur over et manifest med versjon, plattform og SHA-256 for hver fil); adapteren sender den bare til runtime fra v0.74.0 | Låst i v1.41 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/update_trust.rs`, `plugins/procerion/src/update.rs` |
| PIN-koder (v1.42): `SetUser.pin` (4–8 sifre; `""` fjerner den, utelatt beholder den), `UserInfo.has_pin`, og `runtime.users.verify` med `{pin}` i stedet for navn og passord (bare HMI-gatewayens tjeneste og administratorer, ikke OPC UA-serveren). Runtimen lagrer bare en HMAC av hver PIN under en egen nøkkel, en PIN hører til én bruker, feil PIN venter 1 s, og ti feil PIN-er i minuttet stenger PIN-pålogging i ett minutt; evnen `pins` | Låst i v1.42 | `crates/runtime/src/users.rs`, `crates/procerion-runtime/src/users.rs`, `crates/procerion-runtime/src/control.rs` |
| Home Assistant (v1.43): en MQTT-megler i `datasources.json` kan ha `home_assistant` (`prefix`, `node_id`, `base`, `min_interval_ms`, `device`, `entities` av typene sensor, binary_sensor, switch, number, select, button og climate). Runtimen melder hver entitet med Home Assistants MQTT-oppdagelse (konfigurasjon med retain under prefikset, meglerens statusemne som tilgjengelighet), sender konfigurasjonene på nytt når Home Assistant publiserer `online` på `<prefix>/status`, fjerner konfigurasjonen til entiteter som ikke lenger er med, publiserer tilstander under `<base>/<id>/…` og skriver en kommando på `<base>/<id>/set` (termostat: `target/set`, `mode/set`) bare for en entitet som skriver og innenfor grensene; evnen `home_assistant` | Låst i v1.43, fjernet i v1.45 | `extensions/homeassistant/src/entities.rs`, `crates/procerion-runtime/src/mqtt_sources.rs` |
| Tjenester fra utvidelser (v1.44): en utvidelsespakke kan ha et program som kjører på PLS-en ved siden av runtimen. `runtime.extensions.list` (observatør) gir de installerte (`id`, `version`, `title`, `running`); `runtime.extensions.begin {id, version, target, size, sha256}` / `chunk` / `finish` (ingeniør) installerer en pakke (`PRCEXT1
`, et hode {format, id, version, target, title, program, files [{name, size, sha256, executable}]} og filene), `runtime.extensions.remove {id}` (administrator) fjerner en som ikke brukes av programmet som kjører; mellom IDE og plugin `runtime.extensions.install {file}`. En programpakke kan ha `services.json` (`ServiceSetup {format, services: [ServiceUse {id, version (laveste), config (vilkårlig JSON), secrets, reads, writes}]}`); ved deploy sjekker runtimen at hver tjeneste er installert i ny nok versjon og at variablene finnes i programmet, og starter den med `--config`, `--symbols` (variablene med type, skrivbare eller ikke), `--data` (egen mappe), `--endpoint`, `--username extension:<id>`, `--adapter`, `--ca`, og `PROCERION_RUNTIME_PASSWORD` (hemmelighet for denne kjøringen) pluss `PROCERION_SECRET_<NAVN>` per hemmelighet i miljøet. Innloggingen leser og abonnerer på `reads` og `writes`, skriver (aldri force) `writes`, og en symbolkonfigurasjon begrenser den videre; den startes på nytt når utvidelsen installeres igjen eller en av hemmelighetene endres; status som `extension:<id>`; evnen `extensions` | Låst i v1.44 | `crates/runtime/src/extensions.rs`, `crates/procerion-runtime/src/extensions.rs` |
| Home Assistant fjernet: `home_assistant` på en MQTT-megler i `datasources.json` og `capabilities.home_assistant` er borte (runtimen avviser en megler som fortsatt har det); Home Assistant er utvidelsen `org.procerion.homeassistant`, en tjeneste ved siden av runtimen (v1.44) | Låst i v1.45 | `extensions/homeassistant` |
| Logg fra hjelpeprosesser: `runtime.services.log {name}` (ingeniør) med et navn fra `Snapshot.services` (`hmi-gateway`, `extension:<id>` …) gir `{name, lines: [{time_ms, text}]}`, de siste 300 linjene prosessen skrev på utgangen og feilutgangen (hver kuttet ved 1000 tegn) og runtimens merknader om når den avsluttet, også over omstarter; runtimen skriver fortsatt hver linje på sin egen feilutgang med tjenestens navn; evnen `service_logs` | Låst i v1.46 | `crates/procerion-runtime/src/services.rs` |
| Online Change: `runtime.commit` tar `keep_values`; det nye programmet tar over verdiene til alle variabler med samme sti og type (ikke bare RETAIN/PERSISTENT), og programklokka går videre, så tidtakere, tellere og SFC-trinn fortsetter; en variabel som er ny eller har endret type, får startverdien; evnen `keep_values`; en vert skal ikke sende den til en plugin uten evnen | Låst i v1.47 | `crates/procerion-runtime/src/retain.rs` |
| Sammenlign med PLS-en: en pakke kan ha `project.procerion.gz` (en gzip-kopi av prosjektet den ble bygget fra, sist blant pakkefilene), runtimen holder den sammen med programmet, og `runtime.project.get {offset, max}` (ingeniør) gir den tilbake i biter på maks 512 KiB som base64 med `program`, `size` og `sha256`; `available` er false når programmet som kjører kom uten; evnen `project_copy`; en vert sender bare fila til en runtime med evnen | Låst i v1.48 | `crates/runtime/src/project_copy.rs` |
| Feilsøker: et bygg med linja `// procerion:debug` i kilden får en kontroll før første setning på hver linje og en ramme i hver PROGRAM, FUNCTION_BLOCK, FUNCTION og METHOD; `runtime.debug.set {lines}` (ingeniør) setter stoppunktene på linjer i byggekilden (hver tar første linje med en setning på eller etter seg i samme POU), `runtime.debug.state` (ingeniør) sier hvor programmet står (`paused`, `task`, `line`, `stack` med `{pou, line}`, `pauses`, `breakpoints`; `available` false for et program bygget uten), `runtime.debug.resume {mode: continue, into, over, out}` (ingeniør) lar tasken som venter gå videre. Bare tasken i stoppunktet venter; mens den venter, leser og skriver (ikke forcer) runtimen variablene straks, utveksler ikke I/O, og vakthunden og overskridelsestellingen lar den være; stopp og opplasting fjerner stoppunktene først; evnen `debug` | Låst i v1.49 | `crates/runtime/src/debug.rs`, `crates/procerion-runtime/src/debug.rs` |
| Betingelser og treffteller på stoppunkter: `runtime.debug.set` tar `conditions` (`{line, when, hits}` for linjer som har et stoppunkt); `when` er et uttrykk over programmets variabler med hele stier (tall, TRUE/FALSE, `T#…`, `16#…`, sammenligninger, `+ - * / MOD`, `AND OR XOR NOT`, parenteser; høyst 16 variabler og 500 tegn; BOOL er 0/1, TIME millisekunder), lest av tasken selv hver gang linja nås; `hits` n stopper ved hver n-te gang betingelsen holder (0 eller 1 = hver gang). En ukjent variabel, eller en som ikke er et tall, avvises; evnen `debug_conditions` | Låst i v1.50 | `crates/runtime/src/debug.rs`, `crates/runtime/src/debug_expr.rs`, `crates/procerion-runtime/src/debug.rs` |
| Plassholdere i adressen til en datakilde og flere dager slått sammen: `url` kan ha `{date:FORMAT}` / `{date±N:FORMAT}` (`YYYY`, `YY`, `MM`, `DD`, `hh`, `mm`, `ss`), `{sti}` (en tall-, BOOL- eller STRING-variabel i programmet) og `{secret:navn}` i stien og spørringen, fylt ut og prosentkodet ved hver henting; `time_zone` (tom = PLS-ens egen, `UTC`, en POSIX TZ-regel) gir datoene; `days` (1–7) henter én gang per dag og slår sammen tabellene ved `join` (JSON-peker) inn i første svar, en senere dag som svarer 404, utelates. Evnen `url_templates` | Låst i v1.51 | `crates/runtime/src/url_template.rs`, `crates/runtime/src/datasources.rs`, `crates/procerion-runtime/src/datasources.rs` |
| Livstegn (v1.34): `ReadResult.scans` (sykluser programmet har kjørt siden start, lest sammen med verdiene; står stille når programmet er stoppet), `SubscribeRequest.heartbeat` og `Update.scans` (med `heartbeat` sendes en oppdatering hver gang telleren endres, også uten endrede verdier; en oppdatering med `scans` uten `values` er et hjerteslag); evnen `life`. Brukes av HMI-gatewayens livskant (LifeEdge) | Låst i v1.34 | `crates/runtime/src/subscribe.rs`, `crates/runtime/src/sampler.rs`, `crates/procerion-runtime/src/control.rs`, `crates/studio/src/hmi_gateway.rs` |
| Tasks: `Snapshot.tasks` (per task navn, prioritet, faktisk intervall `period_ns`, `runs`, `overruns`, `last_ns`, `max_ns`, `max_jitter_ns`, `thread` = egen tråd, `bus` = busscyklus-tasken), bare mens programmet kjører | Låst i v1.17 | `crates/runtime/src/lib.rs`, `crates/procerion-runtime/src/control.rs` |
| Rollback, `compiler.describe`, vcs | Planlagt | – |
| `openplc.*` | Leverandørspesifikt, ikke del av API-et | `plugins/openplc` |
| Procerion-runtimen: runtime- og compiler-rollen (`procerion-strucpp`) med deploy over kontrollporten (`procerion.*` er runtimens egne) | Implementert 17.11.2026, se `PROCERION-RUNTIME.md` | `plugins/procerion`, `crates/procerion-runtime/src/control.rs` |

Maskinlesbar kontrakt: [`plugin-api/v1/plugin-api.schema.json`](plugin-api/v1/plugin-api.schema.json).
Eksempler og negative tilfeller: [`plugin-api/v1/examples.json`](plugin-api/v1/examples.json).
`crates/runtime/tests/contract.rs` sjekker hvert eksempel både mot skjemaet og mot
Rust-typene som vert og plugins bruker, og at skjemaet lister nøyaktig de samme
IEC-typene som koden.

## Grenser

Én prosess per plugin, JSON-RPC 2.0 over stdio med `Content-Length`-framing i byte
(maks 1 MiB per melding, 20 s svarfrist). Verten sender én forespørsel om gangen.
Pluginen kan i tillegg sende JSON-RPC-varsler (uten `id`) når som helst, også mellom
en forespørsel og svaret; verten ignorerer varsler den ikke kjenner. Stdout er bare protokoll; logger går på
stderr. Ingen TCP-lytter kreves. Plugin-krasj tar ikke ned verten, men prosessisolasjon
er ikke en sandbox (se «Feil, deploy og isolasjon»).

Ikke last tredjeparts Rust-dylib-er direkte: Rust ABI er ikke stabil. Kjernens interne
traits (DeviceDriver, CompilerAdapter, RuntimeAdapter) er skisser, ikke en ABI.

Begrepene utvidelse, adapter (= plugin), verktøy og innhold, og hvordan leverandørprodukter
og migrering henger sammen, står i [INTEGRASJONER.md](INTEGRASJONER.md).

Plugin-roller: runtime, compiler, device, converter, debug og vcs. Flere roller krever eksplisitt
annonsering; støtte for én rolle innebærer ikke andre. Verten skal aldri anta støtte ut
fra pakke-ID eller leverandør, bare ut fra annonserte capabilities.

## Låst

### Versjonering

Verten sender sin versjon i `plugin.initialize`; pluginen svarer med sin. Ulik major
avvises før noen annen melding. Minor-versjoner kan bare legge til valgfrie felter,
capabilities og metoder. Derfor gjelder for begge parter:

- Ukjente felter **ignoreres** (de gir ikke feil). Skjemaet har
  `additionalProperties: false` bare for å sjekke at en v1.1-avsender er korrekt.
- Manglende capabilities er `false`.
- En metode pluginen ikke kjenner, gir en JSON-RPC-feil; verten kaller bare metoder
  som en capability har lovet.

### Handshake

```json
{"jsonrpc":"2.0","id":1,"method":"plugin.initialize","params":{"api":{"major":1,"minor":6}}}
```

```json
{"jsonrpc":"2.0","id":1,"result":{
  "api":{"major":1,"minor":6},
  "roles":["runtime","compiler"],
  "capabilities":{"status":true,"start_stop":true,"deploy":true,"debug":false,
    "variables":{"read":true,"write":false,"subscribe":true,"max_symbols":512,"min_interval_ms":50},
    "compile":{"toolchains":["openplc-v4"]}}}}
```

Capabilities finnes på to nivåer. Svaret på `plugin.initialize` sier hva pluginen kan.
Hvert status-svar (`runtime.connect`, `runtime.status`, `runtime.start`,
`runtime.stop`) har `capabilities` for den tilkoblede runtimen, og de erstatter
handshake-verdiene. Eksempel: OpenPLC-adapteren melder `variables.read = false` og
`deploy = false` mot API-testserveren, som ikke har debug-tilgang og ikke skal få
programmer. Unntak: `compile` gjelder pluginen, ikke runtimen, og leses bare fra
`plugin.initialize`. `RpcClient::capabilities()` gir alltid
siste kjente verdi.

### Symboler og programidentitet

Et bygg beskriver variablene sine som symboler:

```json
{"path":"RES0.MAIN.COUNT","type":"LINT","address":{"array":3,"element":0}}
```

- `path` er IEC-stien. Verten sammenligner stier uten å skille store og små bokstaver.
- `type` er IEC-typen. v1.1 kan lese de elementære typene `BOOL`, `SINT`, `INT`,
  `DINT`, `LINT`, `USINT`, `UINT`, `UDINT`, `ULINT`, `BYTE`, `WORD`, `DWORD`, `LWORD`,
  `REAL`, `LREAL` og `TIME`. Symboler av andre typer kan stå i en symboltabell, men
  kan ikke leses ennå.
- `address` er **opak** for verten: den lages av pluginen som bygde programmet og sendes
  uendret tilbake. OpenPLC bruker `{"array","element"}` fra debug-kartet; en egen
  runtime kan bruke en offset, et handle eller noe annet uten at verten endres.

`program` er byggets identitet (OpenPLC: MD5 fra bygget, maks 128 tegn). Den følger
hver lesing slik at verdier aldri tolkes mot feil program.

**Symboltabell** er filformatet verten lagrer symboler i, for eksempel for
HMI-gatewayen (Watch → «Export symbol table …»):

```json
{"schema_version":1,"runtime":"org.procerion.openplc","program":"0f1e…f0","symbols":[…]}
```

`runtime` er pakke-ID-en til pluginen som forstår adressene. `compiler.build` gir
symbolene i dette formatet.

### Typede verdier

```json
{"type":"LINT","value":"9223372036854775807"}
```

| Type | JSON-verdi |
|---|---|
| `BOOL` | `true` / `false` |
| 8–32-bit heltall (`SINT` … `DWORD`) | tall innenfor typens område |
| `LINT`, `ULINT`, `LWORD` | kanonisk desimalstreng (ingen `+`, ingen ledende nuller) |
| `TIME` | nanosekunder som kanonisk desimalstreng |
| `REAL`, `LREAL` | tall, eller `"NaN"`, `"Infinity"`, `"-Infinity"` |

64-bit verdier er strenger fordi JSON-parsere med IEEE-double (JavaScript, mange
HMI-verktøy) mister presisjon over 2⁵³. Mottaker avviser verdier utenfor området,
feil JSON-type og ikke-kanoniske strenger. Strenger, arrays, strukturer og enum kommer
i en senere minor-versjon med eget typeskjema.

### `runtime.read`

Krever `capabilities.variables.read`. Maks `variables.max_symbols` symboler per kall
(øvre grense 4096); `RpcClient::read` deler opp større lister selv.

```json
{"jsonrpc":"2.0","id":7,"method":"runtime.read","params":{
  "program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0",
  "symbols":[{"path":"RES0.MAIN.RUN","type":"BOOL","address":{"array":0,"element":3}}]}}
```

```json
{"jsonrpc":"2.0","id":7,"result":{
  "program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0",
  "values":[{"path":"RES0.MAIN.RUN","type":"BOOL","value":true}]}}
```

Svaret har én verdi per symbol i samme rekkefølge, med samme sti og type. Verten
kontrollerer dette (`check_reply`) og forkaster svaret ellers. Kjører runtimen et annet
program, skal pluginen svare med feil, ikke med verdier.

Lesingen er alt-eller-ingenting: ett symbol som ikke kan leses, gir feil for hele
kallet. Verdier fra ett kall er ikke garantert fra samme scan. OpenPLC-adapteren leser
64 symboler per debug-forespørsel, så store kall kan spenne over flere scan.

### Abonnement (v1.6)

`variables.subscribe` sier at pluginen tilbyr `runtime.subscribe` og
`runtime.unsubscribe`. `variables.min_interval_ms` er det korteste intervallet pluginen
sampler med (mangler eller 0: ikke oppgitt). Et abonnement kan ha opptil
`variables.max_symbols` symboler, og hver sti kan stå én gang.
`RpcClient::subscribe` gir et håndtak som lesetråden holder oppdatert.

```json
{"jsonrpc":"2.0","id":8,"method":"runtime.subscribe","params":{
  "subscription":"watch-1","program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0","interval_ms":100,
  "symbols":[{"path":"RES0.MAIN.RUN","type":"BOOL","address":{"array":0,"element":3}},
             {"path":"RES0.MAIN.COUNT","type":"LINT","address":{"array":3,"element":0}}]}}
```

```json
{"jsonrpc":"2.0","id":8,"result":{"subscription":"watch-1","program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0","interval_ms":100}}
```

Verten velger abonnements-ID-en (`[A-Za-z0-9._-]{1,64}`). Den må ikke være i bruk.
Svarets `interval_ms` er intervallet pluginen faktisk bruker, og det er aldri kortere enn
det verten ba om. Deretter sender pluginen varsler:

```json
{"jsonrpc":"2.0","method":"runtime.update","params":{
  "subscription":"watch-1","seq":1,"program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0",
  "values":[{"index":0,"type":"BOOL","value":true},{"index":1,"type":"LINT","value":"42"}]}}
```

- `seq` teller oppdateringene i abonnementet fra 1, uten hull. Verten avslutter
  abonnementet ved hull eller feil rekkefølge, fordi verdier da kan mangle.
- Første oppdatering har alle symbolene. Senere oppdateringer har bare verdier som er
  endret siden forrige oppdatering, og sendes bare når noe er endret. `index` er
  symbolets plass i forespørselen, og `type` må være symbolets type.
- `skipped` (utelatt = 0) er antall samplingsintervaller pluginen ikke rakk siden forrige
  oppdatering, for eksempel fordi den behandlet en annen forespørsel. Verdiene er
  fortsatt riktige, men en kort puls i et slikt intervall kan være tapt. Dette er
  droppindikasjonen.
- En oppdatering med `error` (samme format som en JSON-RPC-feil) og uten verdier
  avslutter abonnementet. OpenPLC-adapteren sender for eksempel `identity_mismatch` når
  et annet program er lastet opp, og `unavailable` når runtimen ikke svarer.

`runtime.unsubscribe{subscription}` svarer med samme objekt. En ukjent ID gir også
vellykket svar, fordi pluginen kan ha avsluttet abonnementet like før. Oppdateringer for
et avsluttet abonnement ignoreres av verten. `runtime.connect` og
`runtime.createFirstUser` avslutter alle abonnementer uten varsel. Dør
plugin-prosessen, avslutter verten alle abonnementene med en transportfeil.

OpenPLC-adapteren sampler med samme debug-lesing som `runtime.read`, mellom
forespørslene fra verten. Den har derfor ingen egen kø som kan renne over, men sampling
står stille mens en annen forespørsel pågår. Det korteste intervallet er 50 ms, og en
adapterprosess kan ha opptil 8 abonnementer (flere gir `busy`).

Studio Watch abonnerer når runtimen melder `subscribe` og utvalget er innenfor
`max_symbols`, og poller med `runtime.read` ellers. Watch viser «Abonnement · N ms» og
antall tapte samplinger. Uendrede verdier vises på nytt hvert intervall, slik at trend
og alder på verdiene oppfører seg som ved polling. HMI-gatewayen abonnerer på samme måte
fra Studio 0.970.0 (se `HMI-KOMMUNIKASJON.md`). CNC-panelet bruker fortsatt
`runtime.read`.

LAB 16. november 2026: Studio 0.969.0 med OpenPLC-adapter v0.10.0 testet mot lokal
OpenPLC v4.3.1. Watch abonnerte og viste løpende verdier, og bytte av intervall og utvalg
fungerte. Force under abonnement ble vist, og ny opplasting og stoppet runtime avsluttet
abonnementet med riktig melding. Bytte av tilkobling og frakobling ga ingen falske feil,
og uten `subscribe` eller over `max_symbols` pollet Watch som før.

### Deploy (v1.2)

Krever `capabilities.deploy` fra siste status-svar. Alle tre kall svarer raskt; lange
steg (OpenPLC kompilerer på runtimen i opptil flere minutter) følges med polling.
`RpcClient::deploy` gjør hele løpet.

1. `runtime.prepare{artifact}` sjekker bygget og runtimen uten å endre noe. `artifact`
   er `{path, sha256, program}`: lokal sti (plugin og vert kjører på samme maskin),
   SHA-256 i små heksadesimale tegn og programidentiteten som `runtime.read` bruker.
   Svaret er en plan: `{id, artifact, requires_stop, replaces_program, rollback,
   expires_in_ms}`. Verten avviser planen hvis `artifact` ikke er nøyaktig det den sendte.
2. `runtime.commit{plan, operation}` starter overføringen. Verten velger
   operasjons-ID-en (`[A-Za-z0-9._-]{1,64}`). En plan kan bare brukes én gang og ikke
   etter utløp. En ny commit med samme operasjons-ID gir samme operasjon i stedet for
   en ny overføring.
3. `runtime.operation{operation}` gir status: `{id, state, stage, message, snapshot}`
   der `state` er `running`, `succeeded` eller `failed`. `stage` er en kort tekst verten
   viser underveis. `succeeded` må ha `snapshot` (runtime-status etter start); verten
   avviser ellers svaret.

Verten poller hvert sekund i maks 10 minutter og prøver aldri på nytt. Feiler et kall,
eller svaret er ugyldig etter commit, sier verten at utfallet er ukjent og ber brukeren
kontrollere runtime-status før nytt forsøk. OpenPLC-adapteren melder `rollback: false`
og `requires_stop: true`; den laster opp bare til ekte v4.3.1 på localhost og bare når
runtimen er tom eller stoppet.

LAB 16. november 2026: Studio 0.965.0 bygget, lastet opp og startet et program på lokal
OpenPLC v4.3.1 gjennom denne flyten, og Watch viste forventede variabelverdier. Feilveier
(feilet kompilering, tapt svar, utløpt plan) er bare testet automatisk, ikke i lab.

### Bygg (v1.3)

En plugin med rollen `compiler` melder byggekjedene sine i
`capabilities.compile.toolchains`. Navnet er det samme som `[build] toolchain` i
pakkemanifestet. Bygget trenger ingen runtime-tilkobling, og verten starter en egen
plugin-prosess for det. `RpcClient::build` gjør hele løpet.

1. `compiler.build{operation, toolchain, source, output, cache, task, runtime_io}`
   starter bygget og svarer med en gang. `source` er ST-filen, `output` er
   byggekatalogen pluginen skriver i, og `cache` er en katalog der pluginen kan ta vare
   på nedlastede verktøy mellom bygg. `task` er `{name, instance, interval_ms}`, og
   `runtime_io` er filer som `{protocol: "modbus", path}`. Samme operasjons-ID gir samme
   operasjon.
2. `compiler.operation{operation}` gir `{id, state, stage, message, log, result}`.
   `log` er stien til byggeloggen. `succeeded` må ha `result` med `artifact` (samme
   format som `runtime.prepare` tar imot) og `symbol_table` (sti til en symboltabell).

Verten poller hvert sekund i maks 10 minutter, så korte steg kan hoppes over i
fremdriften; loggen har alle. Studio sjekker kilden lokalt før bygget og kontrollerer
etterpå at artifact og symboltabell ligger i byggekatalogen, at SHA-256 stemmer og at
symboltabellen gjelder samme program. Et feilet eller avbrutt bygg skriver bare i
byggekatalogen. Avbryter verten, kan en byggeprosess som pluginen har startet, fortsette
til den er ferdig.

OpenPLC-adapteren kjører STruC++-skriptet fra `bin/toolchain/` ved siden av adapteren
som egen prosess, ett bygg om gangen. Den lager symboltabellen fra debug-kartet og tar
bare med variabler av lesbare typer.

LAB 16. november 2026: Studio 0.966.0 bygget gjennom OpenPLC-adapterens compiler-rolle,
lastet opp til lokal OpenPLC v4.3.1, og Watch viste forventede verdier. Avbrutt bygg og
bygg som overskrider tidsgrensen er bare testet automatisk.

### Egen I/O-buss (v1.10)

Status kan ha `io`: modulene på runtimens egen I/O-buss, i dag K-bus på en PFC (`kind` =
`kbus`). Hver modul har `position` (1 er første modul etter kontrolleren), `label`
(`750-459`, `2DI/2DO`), `number` (artikkelnummeret uten serie; mangler for enkle digitale
moduler, som bare melder kanalene), og hvor dataene ligger: `input_offset_bits`,
`output_offset_bits`, `input_bits`, `output_bits` fra starten av hvert område. Runtimen leser
tabellen når bussen åpnes. Feltet mangler med simulert I/O. Studio bruker det i
enhetsvisningen («Les fra enheten») og sjekker adressene sine mot forskyvningene.

### Enhet (v1.12)

Rollen `device` er for enheter som kjører sin egen applikasjon, ikke et program Studio har
bygget, for eksempel en byggautomasjonskontroller fra en annen leverandør. Pluginen melder
`roles: ["device"]` og capabilityen `points`, og ofte bare `status` og `variables.read`.

- `runtime.connect` og `runtime.status` brukes som før. `version` beskriver enheten og
  firmwaren. `state` er `RUNNING` når enheten svarer; det sier ikke om applikasjonen kjører.
  En enhet uten innlogging får tomme `username` og `password`.
- `device.points{}` lister punktene i applikasjonen som symboler: `{program, symbols,
  truncated}`. `program` er identiteten til applikasjonen, `symbols` har samme format som
  symbolene fra et bygg (opak `address`), maks 4096, og hver sti står én gang (uten å skille
  store og små bokstaver). `truncated` sier at enheten har flere punkter enn listen.
- Punktene leses med `runtime.read` (og `runtime.subscribe` hvis pluginen tilbyr det) med
  `program` fra listen. Er applikasjonen endret, svarer pluginen `identity_mismatch`, og
  verten lister punktene på nytt.
- En lesing kan ha `quality` (`good`, `uncertain`, `bad`) og `quality_text` (maks 256
  tegn), slik enheten selv vurderer verdien. Mangler feltet, sier pluginen ingenting om
  kvaliteten; det gjelder alle bygde programmer. Verten viser verdier som ikke er `good`,
  med varsel.

```json
{"jsonrpc":"2.0","id":4,"result":{"program":"device:9f3c…","symbols":[
  {"path":"Ahu1.SupplyTemp","type":"LREAL","address":{"object":8388609}}]}}
```

Studio bruker punktlisten i stedet for et bygg: Watch, trend og «Export symbol table …»
virker som for et program, og HMI-gatewayen leser punktene gjennom samme plugin. Det finnes
ingenting å laste opp, og pakken har ingen byggekjede. En enhetsadapter kan godt bare lese,
og bestemmer selv hvor mange punkter den spør kontrolleren om per kall.

### Koblere (v1.11)

En 750-362 meldes som en buss med `kind` = `modbus`, `address` (`host:port`) og `sizes`
(`input_word_bits`, `output_word_bits`, `input_digital_bits`, `output_digital_bits`, registrene
0x1022–0x1025). Kobleren melder bare artikkelnummeret for ordmodulene (analoge og komplekse), så
de har forskyvninger og størrelser 0; de digitale har plassene sine etter ordmodulene. Er
kobleren runtimens egen I/O, ligger den i `io`; koblere ved siden av (hver i sitt område) ligger
i `remote_io`. Bare koblere som har svart er med, og listen leses på nytt ved hver tilkobling.
Studio bruker den i enhetsvisningen («Les gjennom runtimen»).

### Hjelpeprosesser (v1.9)

Status kan ha `services`: prosesser runtimen kjører for programmet, i dag KNX-gatewayen
(`knx-gateway`). Hver har `state` (`running`, `restarting` – avsluttet og startes igjen etter en
pause, `stopped`), `restarts` siden opplasting og `message` med hvorfor den sist stoppet. Feltet
mangler når runtimen ikke kjører noen. Studio viser det i KNX-fanen.

### Pakkefiler (v1.8)

En compiler-plugin kan melde i `capabilities.compile.package_files` hvilke filer den kan legge i
programpakken ved siden av programmet. Verten sender da `files` i `compiler.build`: navn (enkle
filnavn, unike) og sti. Verten sender bare navn pluginen har meldt, og avviser ellers bygget med
`unsupported` før det starter, så en eldre plugin aldri bygger uten filene i det stille.

Procerion-adapteren melder `bus.json`, `bus-bindings.json` og `knx-gateway.json`: programmets
bussoppsett, som runtimen tar i bruk ved deploy (se `PROCERION-RUNTIME.md`). Studio sender dem når
enheten har KNX-oppsett. Fra adapter v0.4.3 også `io.json`: koblerne med eget adresseområde
(runtime v0.6.0), som Studio sender når enheten har slike. OpenPLC-adapteren melder ingen.

```json
{"jsonrpc":"2.0","id":12,"method":"compiler.build","params":{"operation":"op-9",
  "toolchain":"procerion-strucpp","source":"C:/build/Main.st","output":"C:/build",
  "cache":"C:/cache","task":{"name":"MainTask","instance":"MainInstance","interval_ms":10},
  "target":"linux-arm","files":[{"name":"bus.json","path":"C:/build/package/bus.json"}]}}
```

### Plattform (v1.7)

En runtime kan melde plattformen sin som `target` i status (`runtime.connect`, `status`,
`start`, `stop`). Formatet er `{os}-{arch}` med små bokstaver, for eksempel `linux-arm` (WAGO
PFC200) eller `windows-x86_64`, maks 32 tegn. Verten sender den videre som `target` i
`compiler.build`, slik at programmet bygges for runtimen den er koblet til. Uten `target`
bygger pluginen for sin standard.

Begge feltene er valgfrie. OpenPLC-adapteren melder ikke plattform, fordi OpenPLC kompilerer
programmet på enheten. Procerion-adapteren krysskompilerer med Zig for Linux-plattformer og
avviser ved deploy et program for en annen plattform enn runtimens.

### Skriving og force (v1.5)

`variables.write` sier at pluginen tilbyr `runtime.write`, og `variables.write_modes`
sier hva den kan gjøre:

| Modus | Betyr |
|---|---|
| `write` | Setter verdien én gang; programmet kan skrive en annen verdi neste scan |
| `force` | Låser verdien til den frigis, uansett hva programmet tilordner |
| `release` | Avslutter en force; programmet styrer variabelen igjen |

```json
{"jsonrpc":"2.0","id":9,"method":"runtime.write","params":{
  "program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0","mode":"force",
  "targets":[{"path":"RES0.MAIN.SPEED","type":"INT","address":{"array":1,"element":4},"value":-20}]}}
```

```json
{"jsonrpc":"2.0","id":9,"result":{"program":"0f1e2d3c4b5a69788796a5b4c3d2e1f0"}}
```

Målene er symboler fra bygget, med verdi i samme format som `runtime.read` gir
(«Typede verdier»). `release` har ingen verdi. Hver sti kan stå én gang, og maks 64 mål
per kall. Kjører runtimen et annet program, svarer pluginen `identity_mismatch` uten å
endre noe. Et vellykket svar betyr at runtimen har tatt imot alle målene; den kan bruke
dem først neste scan, så verten leser variablene for å se verdiene. Kallet er ikke
atomisk: etter en feil kan hvilket som helst av målene være brukt.

En runtime kan ikke liste hvilke variabler som er forcet, og en force blir liggende når
verten kobler fra. Verten må derfor selv holde rede på forcingene sine.

OpenPLC v4 tilbyr `force` og `release`, ikke `write`, fordi debugprotokollens kommando
0x42 bare kan force og frigi (`core/src/plc_app/debug_handler.c`; oppstrøms
`DEBUG_PROTOCOL.md` beskriver den feil). Adapteren kontrollerer programmets MD5 før hver
kommando, og sjekker alle mål før det første sendes. Runtimens svar 0x81 (ukjent adresse)
gir `invalid_request`, 0x82 (køen er full) gir `busy`, og 0x83 (ingen program) gir
`invalid_state`.

Procerion-runtimen (v0.8.0, adapter v0.5.0) tilbyr `write`, `force` og `release`. Skrivingen
legges i kø og utføres av scan-tråden mellom to scan (med en gang når runtimen er stoppet). En
force holdes i hver task: etter at inngangene og bussen er kopiert inn, og etter programmets egen
tilordning før utgangene tas ut. Den blir liggende når Studio kobler fra og ved stopp/start, og
forsvinner ved opplasting av et nytt program. Stopp slår likevel utgangene av. Runtimen logger hver
skriving med bruker og stier på stderr. Feil lengde for typen avvises før noe endres.

Studio tilbyr force fra Watch, ikke fra HMI-gatewayen. Det må slås på per tilkobling,
og hver force bekreftes med gammel og ny verdi. Studio logger hver force og frigiving i
`.studio/audit/writes.jsonl` før den sendes, og etterpå med resultatet. Loggen inneholder
tid, runtime-adresse, brukernavn, program-MD5, variabel, gammel og ny verdi, modus og
resultat, men ingen passord eller token. Kan loggen ikke skrives, sendes ingenting.
Studio lister forcingene sine og kan frigi én eller alle. Før frakobling, bytte av
tilkobling eller opplasting advarer Studio, og gjør man det likevel, logges forcingene
som `left_forced`.

### Feil (v1.4)

En plugin-feil er en JSON-RPC-feil med kode `-32000`, en lesbar `message` og en
valgfri `data.kind` som sier hva verten kan gjøre videre:

```json
{"jsonrpc":"2.0","id":7,"error":{"code":-32000,"message":"En opplasting pågår allerede","data":{"kind":"busy"}}}
```

| `kind` | Betyr | Økten |
|---|---|---|
| `unsupported` | Metoden, byggekjeden eller runtime-versjonen støttes ikke | beholdes |
| `invalid_request` | Parametrene er ugyldige, eller planen/operasjonen er ukjent | beholdes |
| `busy` | En annen operasjon pågår | beholdes |
| `invalid_state` | Runtimen er i feil tilstand, f.eks. kjører under opplasting | beholdes |
| `identity_mismatch` | Runtimen kjører et annet program enn forespørselen gjelder | beholdes |
| `artifact_mismatch` | Pakken er endret siden bygging eller stemmer ikke med planen | beholdes |
| `failed` | Operasjonen ble utført, men runtimen meldte feil | beholdes |
| `not_connected` | Ingen innlogget runtime-økt | avsluttes |
| `authentication` | Innloggingen ble avvist eller sesjonen er utløpt | avsluttes |
| `unavailable` | Runtimen svarer ikke (nettverk, TLS, tidsavbrudd) | avsluttes |

En feil uten `kind`, eller med en `kind` verten ikke kjenner, behandles som
uklassifisert og avslutter økten, slik alle feil gjorde før v1.4. Brudd i transporten
(plugin-krasj, svarfrist, ugyldig framing) blir vertens egen feiltype og sendes aldri
over protokollen. `RpcError::ends_session` i `crates/runtime` er fasiten.

Studio beholder tilkoblingen og statusen når feilen ikke avslutter økten, og forklarer
`identity_mismatch` i Watch med at bygget må lastes opp. HMI-gatewayen kobler bare til
på nytt når feilen avslutter økten.

LAB 16. november 2026: Studio 0.967.0 med OpenPLC-adapter v0.8.0 testet mot lokal
OpenPLC v4.3.1. De øvrige feiltypene er bare testet automatisk.

## Planlagt

- CNC-panelet på `runtime.subscribe` i stedet for polling.
- Tilgangsstyring for `runtime.write` i selve runtimen (`capability_denied`), og
  skriving fra HMI-gatewayen.
- Kildetidsstempel på lesinger fra enheter, `quality` i `runtime.update`, og skriving til
  enheter med prioritet (se `INTEGRASJONER.md`).
- `compiler.describe()` (dialekt, targets, typer og ABI-er), bygg av et helt
  prosjekt i stedet for én ST-fil, og strukturert diagnostikk og sourcemap i stedet
  for bare logg.
- `runtime.rollback(operation)` og backup-/recovery-status i planen; deploy av et
  artifact-ID fra `compiler.build` i stedet for en lokal sti.
- `converter`-rollen: `convert.import{source, output}` fra et leverandørformat til PLCopen
  XML / Studio-prosjekt, og `convert.export` tilbake, med en rapport over det som ikke kunne
  oversettes (se `INTEGRASJONER.md`, «Migrering»). CODESYS-importen flyttes hit.
- `debug.open(sessionId, artifactHash)` → separat DAP-kanal.
- `vcs.status(projectRoot)` og `vcs.diff(paths)` som valgfrie Git-funksjoner.


## Manifest og discovery

Pakkemanifestet (`package.toml`, schema 1) angir executable per OS. HMI-gatewayen
finner en plugin ut fra symboltabellens `runtime` og `packages/<id>/package.toml`. Byggestøtte oppgis med `[build] toolchain` i manifestet, ikke ut fra pakke-ID (se `PAKKER-OG-APP-STORE.md`).
Foreslått produksjonsmanifest (se `PAKKER-OG-APP-STORE.md`) legger til arkitektur,
kompatibelt API-intervall, SHA-256, capabilities og ønskede ressurser. Prosjektet
refererer plugin-ID og låst versjon; installasjonsstier ligger utenfor prosjektet.
Prosjektinnhold får aldri automatisk starte en plugin. Installasjon er en eksplisitt
brukerhandling. Verten starter bare en installert, betrodd executable, uten shell.

## Feil, deploy og isolasjon

Feiltypene er beskrevet under «Feil (v1.4)». `capability_denied` er planlagt sammen med
tilgangsstyring i runtimen, og `recovery_required` sammen med rollback. Ingen automatisk retry av skrivende
operasjoner. Ved mistet svar under deploy antar verten aldri at deploy feilet eller var
vellykket. Svarfristen stopper plugin-prosessen, så operasjonen kan ikke spørres etter
igjen; brukeren må kontrollere runtimen.

Prosessisolasjon hindrer at plugin-krasj direkte tar ned GUI, men er ikke en sandbox.
Manifesttillatelser er ikke sikkerhet uten håndheving. Før tredjepartsdistribusjon må
OS-sandbox eller broker begrense filer, nettverksmål, seriellporter og prosesskjøring.
En betrodd lokal labplugin kan kjøre uten dette med eksplisitt angitt tillitsnivå.
Hemmeligheter sendes kun når nødvendig og skal ikke logges. Ikke spre credentials
til compiler- eller Git-prosesser som ikke trenger dem.

Deploy må bindes til enhetsidentitet, hash og en uendret plan. Manglende rollback-
mulighet vises konkret i planen; det kan ikke erstattes med et fiktivt løfte om recovery.
Auditlogg lagres lokalt uten hemmeligheter. Automatisk runtime-flashing er utenfor MVP.
