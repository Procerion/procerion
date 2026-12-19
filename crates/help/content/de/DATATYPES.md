---
title: Elementare Datentypen
category: declarations
keys: BOOL, BYTE, WORD, DWORD, LWORD, SINT, INT, DINT, LINT, USINT, UINT, UDINT, ULINT, REAL, LREAL, TIME, DATE, TIME_OF_DAY, TOD, DATE_AND_TIME, DT, STRING, WSTRING, TRUE, FALSE
---
Die elementaren Typen sind die Bausteine jeder Deklaration: Wahrheitswerte, Ganzzahlen, Dezimalzahlen, Zeiten und Text.

## Typen

- `BOOL`: `TRUE` oder `FALSE`.
- `BYTE`, `WORD`, `DWORD`, `LWORD`: Bitmuster mit 8, 16, 32 und 64 Bit, zum Beispiel `16#00FF`.
- `SINT`, `INT`, `DINT`, `LINT`: vorzeichenbehaftete Ganzzahlen mit 8, 16, 32 und 64 Bit (`INT` ist -32768 bis 32767).
- `USINT`, `UINT`, `UDINT`, `ULINT`: vorzeichenlose Ganzzahlen.
- `REAL`, `LREAL`: Dezimalzahlen mit 32 und 64 Bit, zum Beispiel `21.5`.
- `TIME`: eine Zeitdauer, zum Beispiel `T#500MS`, `T#2S`, `T#1H30M`.
- `DATE`, `TIME_OF_DAY`, `DATE_AND_TIME`: Kalenderwerte, zum Beispiel `D#2026-11-23`.
- `STRING`: Text in einfachen Anführungszeichen, zum Beispiel `'Pump 1'`.

## Beispiel

{{example DATATYPES}}

## Hinweise

- Typen werden nicht automatisch gemischt. Umrechnen mit Funktionen wie `INT_TO_REAL`, `REAL_TO_INT` und `INT_TO_DINT`.
- Welche Typen ein Ziel unterstützt, wird beim Übersetzen angezeigt.
