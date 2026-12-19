# Labintegrasjoner

English: [README.md](README.md).

Mappene er utviklingsgrunnlag og avtalt scope, ikke ferdige eller installerte drivere.
Adapterkode finnes foreløpig bare for OpenPLC; resten av mappene beskriver arbeidet
før implementasjon. Alle enhetsspesifikke funksjoner trenger dokumentert modell,
firmware og testgrunnlag før de annonseres som støttet.

- [OpenPLC](openplc/README.md) – kontrolladapter og lokal API-fixture.
- [SAIA Burgess PCD1.M2160](saia-pcd1/README.md).
- [SAIA Burgess PCD2.M5](saia-pcd2-m5/README.md).
- [Siemens IOT2000](siemens-iot2000/README.md).
- [Siemens LOGO! 6ED1 052-1FB00-0BA8](siemens-logo/README.md) – senere kandidat.
- [WAGO 750-362](wago-750-362/README.md) – første fjern-I/O-mål mot OpenPLC.

Hver mappe har README og PROTOKOLLER med metoder, GUI-behov, avklaringer og kilder.
Nye integrasjoner kan starte fra [malen](_template/README.md).

Identifikatorene `org.procerion.saia-pcd1`, `org.procerion.saia-pcd2-m5`
og `org.procerion.siemens-iot2000` er foreslåtte framtidige pakke-ID-er.
Ingen av dem registreres automatisk i dagens GUI av disse dokumentene.

Protokollnotatene skiller leverandørdokumentasjon fra forslag til vår adapter.
Kildekontroll: 28. oktober 2026. En dokumentert egenskap i en produktfamilie er
ikke en bekreftelse på at akkurat labenheten har funksjonen eller riktig lisens/firmware.

M4 er oppdatert fra brukerens plan 31. oktober 2026. LOGO! er planlagt, og
750-362 er en feltbusskobler/fjern-I/O, ikke en ny IEC-runtime. Eksisterende
750-849- og 750-362-løp holdes separate. Ingen nye driver-capabilities aktiveres.
