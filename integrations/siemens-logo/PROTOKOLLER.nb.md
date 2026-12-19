# LOGO! – protokollavklaring og første test

English: [PROTOKOLLER.md](PROTOKOLLER.md).

## Identitet og avgrensning

Brukeroppgitt modell er 6ED1 052-1FB00-0BA8, en senere labkandidat.
Registrer maskinvarerevisjon, firmware, IP og eksisterende prosjekt før
transport eller adressekart låses. Det finnes foreløpig ingen Procerion-driver.

Ethernet og webserver er dokumentert i den konkrete produktoppføringen.
De angir ikke en verifisert lesekontrakt, autentisering eller symbolmodell.
S7-kommunikasjon, Modbus TCP, webbasert datalesing og andre tilgangsmetoder må
vurderes separat mot riktig manual og firmware. Ingen av disse er aktivert
som capabilities. WAGO 750-362-løpets Modbus-profil skal ikke gjenbrukes som
bevis på LOGO!-støtte.

## Foreslått første labløp

1. Bekreft bestillingsnummer og firmware i engineering-verktøy eller identitetsvisning.
2. Dokumenter hvilken kommunikasjon som er konfigurert og tillatt i enheten.
3. Velg ett kjent, lesbart punkt og dokumenter adresse, datatype og referanseverdi.
4. Lag en lokal protokollfixture før lesende adapterkode kjøres mot laben.
5. Sammenlign verdien og test timeout/brudd; ukjent verdi skal ikke vises som gyldig null.
6. Dokumenter testbevis og avgrensede capabilities i pakken.

Skriving, start/stopp, programlasting og debugging er egne senere oppgaver.
Installasjon av en framtidig pakke skal ikke automatisk starte nettverkstrafikk.
Dette er et foreslått testløp, ikke utført labverifikasjon.

Primærkilde: [Siemens – konkret produktoppføring](https://sieportal.siemens.com/en-ww/products-services/detail/6ED10521FB000BA8).
LOGO!-manual og firmwaretilpasset kommunikasjonsdokumentasjon må knyttes til
labprofilen når maskinvaren er tilgjengelig.
