# OpenPLC-adapter og lokal API-test

English: [OPENPLC.md](OPENPLC.md).

Oppdatering 28. oktober 2026: ekte OpenPLC v4.3.1 på Windows har bestått lesende TLS/preflight gjennom adapteren. GUI-et har førstegangsoppsett. Autentisert live-status og programkjøring gjenstår. Historikken om manglende runtime nedenfor beskriver det opprinnelige fixture-oppsettet.

## Hva er implementert?

En selvstendig Rust-adapter i `plugins/openplc` kommuniserer med en
OpenPLC v4-lignende REST-API. IDE-en bruker den leverandørnøytrale `plc-runtime-client`
og starter adapteren som en separat prosess, valgt fra pakkemanifestet. GUI-en lenker
ikke inn adapteren, OpenPLC-runtime eller OpenPLC-editor.

Implementert: versjonskontroll før innlogging, innlogging, status, start og stopp.
Status leses etter start/stopp; et HTTP 200-svar alene regnes ikke som vellykket styring.
Bare identifiserbare v4-versjoner tillates. Det betyr ikke at alle v4-revisjoner er
kompatibilitetstestet. Ekte runtime er foreløpig ikke brukt i verifiseringen.

Programopplasting, ST-kompilering, standardbibliotek, variabelovervåking, forcing,
breakpoints og stepping er **ikke implementert**. Deploy/debug-capabilities er false.
Start/stopp på en ekte runtime gjelder programmet som allerede ligger på den;
det kjører ikke koden som vises i Main-editoren.

## Lokal testserver

Brukeren valgte lokal API-testserver som utviklingsmål. Docker og WSL er ikke
installert på utviklingsmaskinen. Ingen OS-komponenter eller OpenPLC-runtime er installert.

`procerion-api-fixture` er vår egen syntetiske HTTP-server, bundet bare til loopback.
Den etterligner de fem aktuelle API-endepunktene og en STOPPED/RUNNING-tilstand.
Den kjører ingen ST, ingen scan-loop og ingen I/O. Det er ingen OpenPLC-distribusjon.
Versjonen `v4.3.1-fixture` og `procerionTestServer=true` markerer dette tydelig i GUI.

Fra prosjektmappen på Windows:

```powershell
.\scripts\start-openplc-test.ps1
```

Skriptet bygger adapter og fixture, installerer adapteren i den ignorerte lokale
`packages/org.procerion.openplc/bin`-mappen, og kjører testserveren i terminalen.
Ctrl+C stopper testserveren. Port er 18080 som standard og kan endres med `-Port`.
Hvis porten er opptatt, feiler oppstarten; skriptet stopper ikke andre tjenester.

Start IDE-en fra en annen terminal:

```powershell
cargo run --locked --manifest-path crates/studio/Cargo.toml -- --open-runtime org.procerion.openplc --runtime-endpoint http://127.0.0.1:18080 --runtime-user test --allow-loopback-http
```

Skriv testpassordet `test` og velg «Koble til». Prøv Oppdater status, Start, Stopp og
Koble fra. Passord kan ikke gis som kommandolinjeargument. Argumentene over velger
bare visning og tilkoblingsvalg; de utfører ingen innlogging eller start/stopp automatisk.
Testbrukeren/passordet test/test er kun ment for denne lokale fixture-serveren.

Uten startargumenter: velg Runtime-pakker → OpenPLC v4 → Åpne tilkobling. Fyll inn
adresse, brukernavn og passord, og tillat localhost-HTTP hvis du bruker testserveren.

På Linux/macOS: bygg med `cargo build --locked -p procerion-openplc`, legg binæren
`target/debug/procerion-openplc` i pakkens `bin/`-mappe, og kjør
`target/debug/procerion-api-fixture 18080`. Native GUI/start er ikke testet der ennå.

## Ekte OpenPLC-instans

Bygg/installer vår adapter med `scripts/build-openplc.ps1`. Opprett runtime-instans og
bruker separat i OpenPLC. Velg `https://<vert>:8443` og legg om nødvendig til et betrodd
PEM CA-sertifikat. Sertifikatkjede og vertsnavn valideres; ingen «ignore TLS errors»-bryter
finnes. Selvsignert sertifikat må være korrekt utstedt for navnet som brukes.

Compiler og program.zip-format må verifiseres på en låst OpenPLC-revisjon før opplasting
legges til. Oppstrøms dokumenter beskriver både eldre iec2c- og nyere STruC++-pipeline;
disse skal ikke blandes. DAP-støtte i Procerion kan ikke utledes av at runtime har et
WebSocket-debuggrensesnitt.

## Prosessgrense og feil

JSON-RPC 2.0 over stdio med Content-Length i UTF-8-byte, API-major 1 og initialisering.
Maksimal melding 1 MiB, header 8 KiB, avgrensede køer og 20 sekunders prosessfrist.
Fristen omfatter også skriving til adapterens stdin. Ved timeout eller feil avsluttes
adapterprosessen; IDE-en beholder tekst og layout. Hemmeligheter sendes i pipe, aldri
i prosessargumenter. Ingen protokollmeldinger eller HTTP-bodyer logges.

GUI-arbeideren gjør nettverks-/prosessarbeid utenfor render-tråden. Bare én handling
er i arbeid om gangen. Ingen automatisk retry av start/stopp og ingen HTTP-redirects.
Hvis svar går tapt, kan handlingen allerede være utført; koble til og les status før
du prøver igjen. En brutt IDE-tilkobling stopper ikke runtime automatisk.

HTTP uten TLS krever eksplisitt valg og tillates bare for loopback-adresser/localhost.
Forbindelser bruker ikke systemproxy. HTTP-svar begrenses til 64 KiB. Feiltekster
gjengir ikke passord/token eller ubehandlede serverbodyer. Ugyldig/utløpt token krever
ny innlogging. Passord og token er bare i minnet; sikker nullstilling av alle kopier
i allocator/HTTP-bibliotek er ikke garantert.

Katalogen godtar relative executable-stier innenfor pakkens kanoniske rot og velger
binær per operativsystem. Binæren startes bare ved eksplisitt «Koble til», uten shell.
Dette er en lokal tillitsgrense, ikke en OS-sandbox, signaturvalidering eller et ferdig
system for installasjon av vilkårlige tredjepartspakker.

## Lisensgrense

Adapter, protokollvert og fixture er skrevet selv under Procerions lisens ([LICENSING.md](../LICENSING.md)). Ingen
OpenPLC-kilde, editor, runtime-binær eller GPL-bibliotek er kopiert inn. Tredjeparts-
Rust-avhengigheter har egne lisenser og er låst i Cargo.lock.

Kontrollert 28. oktober 2026: oppstrøms runtime har MIT-lisens, mens editor v4 har GPLv3.
Disse er separate komponenter. Før eventuell bundling av runtime, compiler eller
standardbibliotek må konkret revisjon og hele distribusjonens avhengigheter gjennomgås.
Prosess/container alene avgjør ikke om komponenter juridisk er separate verk.

## Verifisering

Integrasjonstester starter den ekte Rust-adapterbinæren som en child-prosess og en
egen lokal HTTP-fixture. De sjekker handshake, versjon, innlogging, status, start/stopp,
avvist deploy, feil passord og at feilet ny innlogging forkaster gammel sesjon.
Rammegrenser, UTF-8 og adresseregler testes separat. Testene er kontrakttester,
ikke en demonstrasjon av ST-eksekvering eller sertifisering mot ekte OpenPLC.

I en sandkasse uten nettverk kan localhost-testene trenge tilgang til lokale porter.

## Oppstrømskilder

- [Runtime-lisens](https://github.com/Autonomy-Logic/openplc-runtime/blob/main/LICENSE)
- [Editor-lisens](https://github.com/Autonomy-Logic/openplc-editor/blob/development/LICENSE)
- [Runtime README og programformat](https://github.com/Autonomy-Logic/openplc-runtime/blob/main/README.md)
- [REST API](https://github.com/Autonomy-Logic/openplc-runtime/blob/main/docs/API.md)
- [API-implementasjon og versjon](https://github.com/Autonomy-Logic/openplc-runtime/blob/main/webserver/restapi.py)
- [GNU om separate programmer](https://www.gnu.org/licenses/gpl-faq.en.html#MereAggregation)
