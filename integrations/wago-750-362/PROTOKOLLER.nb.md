# Modbus TCP – avgrensning og testmetode

English: [PROTOKOLLER.md](PROTOKOLLER.md).

Første transport er Modbus TCP, ikke UDP eller RTU. Biblioteket følger Modbus Application Protocol V1.1b3 for lesefunksjoner og MBAP-innramming for TCP.

## Adresser og datatyper

- Adresse er eksplisitt nullbasert wire-adresse (0–65535). Referansenotasjon som 40001 skal aldri sendes direkte som wire-adresse uten dokumentert oversettelse.
- FC01 leser coils; FC02 leser discrete inputs; FC03 leser holding registers; FC04 leser input registers.
- Hvilke funksjoner og områder som faktisk støttes av 750-362 må bekreftes mot riktig manual og fysisk variant. Transportstøtte betyr ikke produktverifisering.
- Registertransport er 16-bit big-endian og returneres som rå `u16`. INT-tolkning, skalering og eventuell 32-bit word order er separate kanalegenskaper, ikke transportgjetning.
- FC01/02-biter dekodes LSB først. BOOL i et register trenger en eksplisitt bitindeks.

## Transportgrunnlag

`crates/modbus` er en selvstendig crate med egen Cargo-workspace. Fra GUI v0.221.0 brukes den også av I/O-fanens direkte enkeltleser. Den er ikke integrert i adapterprosess eller OpenPLC-I/O.

En eksplisitt labkommando har formen:

```text
procerion-modbus IP:PORT UNIT FUNCTION ADDRESS COUNT
```

Alle argumenter må angis. Adresser og antall er desimale. Ingen fysisk adresse eller antatt WAGO-register er lagt inn som standard. Opprett TCP-forbindelse, send én lesing, valider svar og avslutt. Standard frister er tre sekunder; ingen automatisk retry.

Svar kontrolleres for transaksjons-ID, protokoll-ID, Unit ID, funksjonskode, MBAP-lengde og eksakt byteantall. Exception-svar og avbrutte meldinger blir feil, ikke prosessverdier. Fragmenterte TCP-svar støttes.

## Videre mapping

Enhetsbeskrivelsen skal inneholde dokumenterte modulprofiler. Prosjektet skal lagre konkret rackrekkefølge og mapping, og låse enhetsbeskrivelsens versjon. Beregnet prosessbilde skal sammenlignes med koblerens faktiske prosessbilde før verdier bindes til PLC-variabler.

Transportmodulen har ingen FC05/06/15/16/23 og kan ikke skrive utganger. Et senere runtime-I/O-løp må definere scanrekkefølge, timeout, foreldet kvalitet, watchdog og utgangsoppførsel separat.

## Verifikasjon til nå

Automatiske tester bruker bare en kortvarig server på 127.0.0.1 og syntetiske protokollmeldinger. Ingen fysisk WAGO er kontaktet. Tester dekker wire-adresser, grenser, bit-/registerdekoding, feilheader, exceptions, trunkerte meldinger og fragmentert TCP-respons.

Kilder: [Modbus Application Protocol V1.1b3](https://www.modbus.org/docs/Modbus_Application_Protocol_V1_1b3.pdf), [Modbus-spesifikasjoner og TCP-guide](https://www.modbus.org/modbus-specifications).
