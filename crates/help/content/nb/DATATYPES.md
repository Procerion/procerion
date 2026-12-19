---
title: Elementære datatyper
category: declarations
keys: BOOL, BYTE, WORD, DWORD, LWORD, SINT, INT, DINT, LINT, USINT, UINT, UDINT, ULINT, REAL, LREAL, TIME, DATE, TIME_OF_DAY, TOD, DATE_AND_TIME, DT, STRING, WSTRING, TRUE, FALSE
---
De elementære typene er byggesteinene i alle deklarasjoner: sannhetsverdier, heltall, desimaltall, tid og tekst.

## Typer

- `BOOL`: `TRUE` eller `FALSE`.
- `BYTE`, `WORD`, `DWORD`, `LWORD`: bitmønstre på 8, 16, 32 og 64 bit, for eksempel `16#00FF`.
- `SINT`, `INT`, `DINT`, `LINT`: heltall med fortegn på 8, 16, 32 og 64 bit (`INT` er -32768 til 32767).
- `USINT`, `UINT`, `UDINT`, `ULINT`: heltall uten fortegn.
- `REAL`, `LREAL`: desimaltall, 32 og 64 bit, for eksempel `21.5`.
- `TIME`: en varighet, for eksempel `T#500MS`, `T#2S`, `T#1H30M`.
- `DATE`, `TIME_OF_DAY`, `DATE_AND_TIME`: kalenderverdier, for eksempel `D#2026-11-23`.
- `STRING`: tekst i enkle anførselstegn, for eksempel `'Pump 1'`.

## Eksempel

{{example DATATYPES}}

## Merknader

- Typer blandes ikke automatisk. Konverter med funksjoner som `INT_TO_REAL`, `REAL_TO_INT` og `INT_TO_DINT`.
- Hvilke typer et mål støtter, vises når programmet bygges.
