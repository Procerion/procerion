---
title: Bytereihenfolge und Prüfungen (TO_BIG_ENDIAN, IS_VALID, ASSERT)
category: functions
keys: TO_BIG_ENDIAN, TO_LITTLE_ENDIAN, FROM_BIG_ENDIAN, FROM_LITTLE_ENDIAN, IS_VALID, IS_VALID_BCD, ASSERT
---
Geräte an einem Bus speichern Zahlen nicht immer in derselben Bytereihenfolge, und eine Rechnung kann einen Wert ergeben, der keine Zahl ist. Diese Funktionen drehen die Bytes um und prüfen Werte.

## Bytereihenfolge

- `TO_BIG_ENDIAN(x)` gibt `x` mit dem höchstwertigen Byte zuerst, wie Modbus und die meisten Netze es senden; `FROM_BIG_ENDIAN(x)` liest einen solchen Wert zurück.
- `TO_LITTLE_ENDIAN(x)` und `FROM_LITTLE_ENDIAN(x)` tun dasselbe mit dem niedrigstwertigen Byte zuerst.
- Sie arbeiten mit allen Ganzzahl-, Bit- und Gleitkommatypen und geben denselben Typ zurück.

## Prüfungen

- `IS_VALID(x)` ist FALSE für ein `REAL` oder `LREAL`, das keine Zahl (NaN) oder unendlich ist, zum Beispiel nach einer Division durch null.
- `IS_VALID_BCD(x)` ist FALSE, wenn eine Ziffer der Bitfolge größer als 9 ist.
- `ASSERT(Bedingung)` gibt die Bedingung zurück. Gilt sie nicht, schreibt die Runtime sie ins Protokoll, einmal je Stelle im Programm; das Programm läuft weiter.

## Beispiel

{{example BYTE_ORDER}}

## Hinweise

- Die Funktionen kommen mit der Procerion-Runtime (v0.32.1 oder neuer); ein Build für OpenPLC hat sie nicht.
