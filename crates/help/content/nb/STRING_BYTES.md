---
title: Tekst som byte (STRING_TO_ARRAY_OF_BYTE)
category: functions
keys: STRING_TO_ARRAY_OF_BYTE, ARRAY_OF_BYTE_TO_STRING, WSTRING_TO_ARRAY_OF_BYTE, ARRAY_OF_BYTE_TO_WSTRING
---
En seriell linje, et nettverkstelegram eller et register i en enhet inneholder byte, ikke tekst. Disse funksjonene legger tegnene i en tekst inn i en `ARRAY OF BYTE` og leser dem tilbake.

## Funksjoner

- `STRING_TO_ARRAY_OF_BYTE(S)`: tegnene i S, én byte hver, fra første element i tabellen. Elementene etter teksten blir 0; tegn som ikke får plass, blir utelatt.
- `ARRAY_OF_BYTE_TO_STRING(A)`: teksten i A, fram til første byte som er 0, eller til slutten av tabellen.
- `WSTRING_TO_ARRAY_OF_BYTE(W)` og `ARRAY_OF_BYTE_TO_WSTRING(A)`: det samme for en `WSTRING`, to byte per tegn med den minst signifikante byten først (UTF-16LE). Et 0-tegn avslutter teksten, og en enslig siste byte blir utelatt.

## Eksempel

{{example STRING_BYTES}}

## Merknader

- Tabellen kan ha hvilke grenser som helst, for eksempel `ARRAY [1..32] OF BYTE`; teksten starter ved nedre grense.
- Når resultatet går til en kortere `STRING`, beholdes starten av teksten.
- IEC 61131-3:2025 har også `USTRING` (UTF-8), som kompilatoren ikke har ennå.
- Funksjonene følger med Procerion Runtime (v0.33.0 eller nyere); et bygg for OpenPLC har dem ikke.
