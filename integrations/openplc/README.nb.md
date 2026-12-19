# OpenPLC

English: [README.md](README.md).

Pakke-ID: `org.procerion.openplc`. Status: kontrolladapter implementert og testet mot
vår egen API-fixture. Ekte OpenPLC v4.3.1 på Windows har nå bekreftet TLS, innlogging og statuslesing gjennom adapteren (brukerens skjermbilde 28. oktober 2026, tilstand Empty). Programoverføring, start/stopp og programkjøring er ikke verifisert.

Koden finnes i [plugins/openplc](../../plugins/openplc), verten i
[crates/runtime](../../crates/runtime), og den passive pakken i
[packages/org.procerion.openplc](../../packages/org.procerion.openplc).
Se [kjøreveiledningen](../../docs/OPENPLC.md).

## Nå og neste steg

Implementert: kontroll av v4-versjon, innlogging, status, start og stopp av programmet
som allerede ligger i runtime-en. API-fixturen utfører ingen PLC-kode.
ST/FBD-bygg, programoverføring, watch, forcing og debugging er ikke implementert.

API-testprofilen åpner implementerte editorfunksjoner til utvikling. Den vanlige
OpenPLC-profilen har foreløpig ST/POU-redigering. Ingen av disse profilene bekrefter
at editorinnholdet kan bygges eller lastes opp.

Neste labmål: registrer eksakt runtime-revisjon, verts-OS og arkitektur; verifiser
identitet, innlogging og status. Kontroller deretter start/stopp i en egen test.
Artifactformat og compiler-kjede må avklares før deploy tas inn.

GUI-behov: HTTPS-endepunkt, sertifikatvalg, innlogging, runtime-identitet/status,
tydelig fixture-merking og senere bygg-/overføringslogger.

Adapteren skal fortsatt distribueres separat fra runtime og IDE. Runtime installeres
uavhengig; en eventuell App Store-pakke leverer adapteren og metadata, ikke automatisk
en OpenPLC-installasjon.

Se [protokoller](PROTOKOLLER.md).

LAB 1. november 2026: Blink/openplc_v4_1 kjører NavigationDemo med WAGO_Blink1/2 på %QX0.0/0.1 og OpenPLC sin modbus_master-plugin mot 192.168.10.225. To utganger på slot 3 veksler omtrent hvert 2. sekund; FC01-tilbakelesing viste 7 overganger over 36 prøver, øvrige 10 utganger av og I/O-feilkoder 0/0. Reproduserbart eksempel og byggscript ligger i examples/openplc/wago-blink. Modbus-konfigurasjonen er foreløpig en eksplisitt del av denne LAB-pakken; automatisk inkludering av prosjektmapping i vanlig GUI-bygg/opplasting gjenstår. Fysisk terminalspenning/last er ikke målt.
