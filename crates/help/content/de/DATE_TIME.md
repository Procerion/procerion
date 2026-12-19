---
title: Datums- und Zeitfunktionen (CONCAT_DATE, SPLIT_DT …)
category: functions
keys: CONCAT_DATE, CONCAT_TOD, CONCAT_DT, SPLIT_DATE, SPLIT_TOD, SPLIT_DT, DAY_OF_WEEK, ADD_TOD_TIME, ADD_DT_TIME, SUB_DATE_DATE, SUB_TOD_TIME, SUB_TOD_TOD, SUB_DT_TIME, SUB_DT_DT
---
Diese Funktionen bilden Datum und Uhrzeit aus Zahlen, zerlegen sie wieder und rechnen damit. `ADD_TIME`, `SUB_TIME`, `MUL_TIME`, `DIV_TIME` und `CONCAT_DATE_TOD` gibt es ebenfalls.

## Zusammensetzen und zerlegen

- `CONCAT_DATE(Jahr, Monat, Tag)` ergibt ein `DATE`, `CONCAT_TOD(Stunde, Minute, Sekunde, Millisekunde)` ein `TOD`, `CONCAT_DT(Jahr, Monat, Tag, Stunde, Minute, Sekunde, Millisekunde)` ein `DT`.
- `SPLIT_DATE(Datum, Jahr, Monat, Tag)`, `SPLIT_TOD(tod, Stunde, Minute, Sekunde, Millisekunde)` und `SPLIT_DT(dt, Jahr, Monat, Tag, Stunde, Minute, Sekunde, Millisekunde)` schreiben die Teile in die Variablen nach dem ersten Argument.
- `DAY_OF_WEEK(Datum)`: 0 ist Sonntag, 6 Samstag.

## Rechnen

- `ADD_TOD_TIME`, `SUB_TOD_TIME`: eine Uhrzeit plus oder minus eine `TIME`; über Mitternacht geht es herum.
- `ADD_DT_TIME`, `SUB_DT_TIME`: Datum und Uhrzeit plus oder minus eine `TIME`.
- `SUB_DATE_DATE`, `SUB_TOD_TOD`, `SUB_DT_DT`: die `TIME` zwischen zweien derselben Art.

## Beispiel

{{example DATE_TIME}}

## Hinweise

- Die Zahlen dürfen jeden Ganzzahltyp haben.
- Die SPLIT_-Funktionen nehmen ihre Ausgänge in der Reihenfolge oder mit Namen (`YEAR => y`), und ein Ausgang darf eine globale Variable sein (Procerion Runtime ab v0.34.0). Rufen Sie sie als Anweisung auf; mit Namen dürfen nicht benötigte Ausgänge entfallen.
- Die Funktionen kommen mit der Procerion-Runtime (v0.32.1 oder neuer); ein Build für OpenPLC hat sie nicht.
