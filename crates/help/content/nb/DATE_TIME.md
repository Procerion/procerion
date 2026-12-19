---
title: Dato- og tidsfunksjoner (CONCAT_DATE, SPLIT_DT …)
category: functions
keys: CONCAT_DATE, CONCAT_TOD, CONCAT_DT, SPLIT_DATE, SPLIT_TOD, SPLIT_DT, DAY_OF_WEEK, ADD_TOD_TIME, ADD_DT_TIME, SUB_DATE_DATE, SUB_TOD_TIME, SUB_TOD_TOD, SUB_DT_TIME, SUB_DT_DT
---
Disse funksjonene setter sammen datoer og klokkeslett av tall, tar dem fra hverandre igjen og regner med dem. `ADD_TIME`, `SUB_TIME`, `MUL_TIME`, `DIV_TIME` og `CONCAT_DATE_TOD` finnes også.

## Sette sammen og ta fra hverandre

- `CONCAT_DATE(år, måned, dag)` gir en `DATE`, `CONCAT_TOD(time, minutt, sekund, millisekund)` en `TOD`, `CONCAT_DT(år, måned, dag, time, minutt, sekund, millisekund)` en `DT`.
- `SPLIT_DATE(dato, år, måned, dag)`, `SPLIT_TOD(tod, time, minutt, sekund, millisekund)` og `SPLIT_DT(dt, år, måned, dag, time, minutt, sekund, millisekund)` skriver delene til variablene etter første argument.
- `DAY_OF_WEEK(dato)`: 0 er søndag, 6 lørdag.

## Regne

- `ADD_TOD_TIME`, `SUB_TOD_TIME`: et klokkeslett pluss eller minus en `TIME`; forbi midnatt går det rundt.
- `ADD_DT_TIME`, `SUB_DT_TIME`: dato og klokkeslett pluss eller minus en `TIME`.
- `SUB_DATE_DATE`, `SUB_TOD_TOD`, `SUB_DT_DT`: `TIME` mellom to av samme slag.

## Eksempel

{{example DATE_TIME}}

## Merk

- Tallene kan være en hvilken som helst heltallstype.
- SPLIT_-funksjonene tar utgangene i rekkefølge eller med navn (`YEAR => y`), og en utgang kan være en global variabel (Procerion Runtime v0.34.0 eller nyere). Kall dem som en setning; med navn kan utganger du ikke trenger, utelates.
- Funksjonene følger med Procerion-runtimen (v0.32.1 eller nyere); et bygg for OpenPLC har dem ikke.
