---
title: Byte-rekkefølge og kontroller (TO_BIG_ENDIAN, IS_VALID, ASSERT)
category: functions
keys: TO_BIG_ENDIAN, TO_LITTLE_ENDIAN, FROM_BIG_ENDIAN, FROM_LITTLE_ENDIAN, IS_VALID, IS_VALID_BCD, ASSERT
---
Enheter på en buss lagrer ikke alltid tall i samme byte-rekkefølge, og en utregning kan gi en verdi som ikke er et tall. Disse funksjonene snur bytene og kontrollerer verdier.

## Byte-rekkefølge

- `TO_BIG_ENDIAN(x)` gir `x` med den mest signifikante byten først, slik Modbus og de fleste nettverk sender den; `FROM_BIG_ENDIAN(x)` leser en slik verdi tilbake.
- `TO_LITTLE_ENDIAN(x)` og `FROM_LITTLE_ENDIAN(x)` gjør det samme med den minst signifikante byten først.
- De virker på alle heltalls-, bit- og flyttallstyper og gir samme type tilbake.

## Kontroller

- `IS_VALID(x)` er FALSE for en `REAL` eller `LREAL` som ikke er et tall (NaN) eller er uendelig, for eksempel etter en divisjon med null.
- `IS_VALID_BCD(x)` er FALSE når et siffer i bitstrengen er over 9.
- `ASSERT(betingelse)` gir betingelsen. Når den ikke holder, skriver runtimen den i loggen, én gang for hvert sted i programmet; programmet går videre.

## Eksempel

{{example BYTE_ORDER}}

## Merk

- Funksjonene følger med Procerion-runtimen (v0.32.1 eller nyere); et bygg for OpenPLC har dem ikke.
