---
title: Typumwandlung (INT_TO_REAL …)
category: functions
keys: *_TO_*, TRUNC, TRUNC_*
---
Umwandlungsfunktionen wandeln einen Wert von einem Datentyp in einen anderen um. Ihre Namen folgen dem Muster `QUELLE_TO_ZIEL`, zum Beispiel `INT_TO_REAL` oder `REAL_TO_INT`.

## Syntax

```
Ziel := QUELLE_TO_ZIEL(Wert);
```

## Beispiel

{{example CONVERSION}}

## Hinweise

- Typen werden nie automatisch gemischt; ein `INT` und ein `REAL` können erst addiert werden, wenn einer davon umgewandelt ist.
- `REAL_TO_INT` rundet auf die nächste ganze Zahl. `TRUNC` schneidet die Nachkommastellen stattdessen ab.
- `TRUNC_INT(x)`, `TRUNC_DINT(x)` und die anderen `TRUNC_`-Funktionen schneiden die Nachkommastellen ab und geben diesen Ganzzahltyp (Procerion-Runtime v0.32.1 oder neuer).
- Ein Wert, der nicht in den Zieltyp passt (zum Beispiel 40000 in einen `INT`), ergibt ein falsches Ergebnis. Wählen Sie einen größeren Typ wie `DINT`.
- Die Typen sind unter [[DATATYPES]] beschrieben.
