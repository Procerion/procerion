# OpenPLC – metoder og protokoller

English: [PROTOKOLLER.md](PROTOKOLLER.md).

Oppstrøms v4 dokumenterer et internt HTTPS/REST-API med JWT-innlogging. API-et må
versjonsfestes i vår adapter; dokumentasjonen beskriver det som en intern integrasjonsflate.
Dette er ikke Modbus-basert programlasting.

IDE → adapter: JSON-RPC 2.0 over stdio med Content-Length-framing. Dagens delsett
omfatter initialisering, tilkobling, status og start/stopp. Adapter → runtime: HTTPS/JSON.
Autentisering og sertifikatkontroll skal bli i adapteren; tokens skal ikke i prosjektfiler.

Programopplasting/kompilering og debuggrensesnitt er separate oppstrøms funksjoner
som vår adapter ikke implementerer. Vi må dokumentere artefakter, symbolkobling,
feiltilstander og API-revisjon før de kan annonseres i capabilities.
Den lokale fixturen tester bare det eksisterende kontroll-delsettet på loopback HTTP.

Kilder, kontrollert 28. oktober 2026:

- [Oppstrøms API](https://github.com/Autonomy-Logic/openplc-runtime/blob/main/docs/API.md).
- [Editor-integrasjon](https://github.com/Autonomy-Logic/openplc-runtime/blob/main/docs/EDITOR_INTEGRATION.md).
- [Eksisterende adapterbeskrivelse](../../docs/OPENPLC.md).

Før labtest: fest commit/release for dokumentasjonen og runtime-en i rapporten.
