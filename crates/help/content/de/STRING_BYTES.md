---
title: Text als Bytes (STRING_TO_ARRAY_OF_BYTE)
category: functions
keys: STRING_TO_ARRAY_OF_BYTE, ARRAY_OF_BYTE_TO_STRING, WSTRING_TO_ARRAY_OF_BYTE, ARRAY_OF_BYTE_TO_WSTRING
---
Eine serielle Leitung, ein Netzwerktelegramm oder ein Geräteregister enthält Bytes, keinen Text. Diese Funktionen legen die Zeichen eines Textes in ein `ARRAY OF BYTE` und lesen sie zurück.

## Funktionen

- `STRING_TO_ARRAY_OF_BYTE(S)`: die Zeichen von S, je ein Byte, ab dem ersten Element des Arrays. Elemente nach dem Text sind 0; Zeichen, die nicht passen, entfallen.
- `ARRAY_OF_BYTE_TO_STRING(A)`: der Text in A bis zum ersten Byte mit dem Wert 0 oder bis zum Ende des Arrays.
- `WSTRING_TO_ARRAY_OF_BYTE(W)` und `ARRAY_OF_BYTE_TO_WSTRING(A)`: dasselbe für einen `WSTRING`, zwei Bytes pro Zeichen mit dem niederwertigen Byte zuerst (UTF-16LE). Ein Zeichen 0 beendet den Text, ein einzelnes letztes Byte entfällt.

## Beispiel

{{example STRING_BYTES}}

## Hinweise

- Das Array darf beliebige Grenzen haben, zum Beispiel `ARRAY [1..32] OF BYTE`; der Text beginnt an der unteren Grenze.
- Geht das Ergebnis in einen kürzeren `STRING`, bleibt der Anfang des Textes erhalten.
- IEC 61131-3:2025 kennt auch `USTRING` (UTF-8), den der Compiler noch nicht hat.
- Diese Funktionen gehören zur Procerion Runtime (ab v0.33.0); ein Build für OpenPLC hat sie nicht.
