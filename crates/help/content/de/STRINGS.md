---
title: Textfunktionen (CONCAT, LEN …)
category: functions
keys: LEN, LEFT, RIGHT, MID, CONCAT, INSERT, DELETE, REPLACE, FIND, CHAR, WCHAR, USTRING, USTRING_TO_WSTRING, WSTRING_TO_USTRING
---
Die Textfunktionen verbinden, schneiden und durchsuchen `STRING`-Werte, zum Beispiel um Meldungen für ein Display oder ein Protokoll zu bilden.

## Funktionen

- `CONCAT(A, B, …)`: A gefolgt von B und den übrigen. Auf der Procerion-Runtime fasst das Ergebnis alle (mindestens 254 Zeichen).
- `LEN(S)`: die Anzahl der Zeichen.
- `LEFT(S, L)` / `RIGHT(S, L)`: die ersten / letzten L Zeichen.
- `MID(S, L, P)`: L Zeichen ab Position P (das erste Zeichen ist Position 1).
- `FIND(S, T)`: die Position von T in S, 0, wenn nicht gefunden.
- `INSERT`, `DELETE`, `REPLACE`: ändern einen Teil eines Textes.

## Beispiel

{{example STRINGS}}

## Hinweise

- Text steht in einfachen Anführungszeichen: `'Pump 1'`.
- Ein `STRING` hat eine feste Höchstlänge. Deklarieren Sie bei Bedarf einen längeren, zum Beispiel `STRING(200)`.
- `CHAR` und `WCHAR` enthalten ein Zeichen (Procerion-Runtime): `C : CHAR := 'A';`. Ein Zeichen ist ein String mit einem Zeichen und kann direkt in den Textfunktionen verwendet werden. `CHAR_TO_BYTE(C)` liefert den Code, `BYTE_TO_CHAR(65)` das Zeichen zu einem Code, `STRING_TO_CHAR(S)` das erste Zeichen von S und `CHAR_TO_STRING(C)` einen String. Das Zeichen 0 ist ein leerer String.
- `USTRING` enthält Text in UTF-8 (Procerion-Runtime): `U : USTRING := 'Blåbær €';`. `LEN(U)` zählt Bytes, å und æ zählen also 2 und € 3. `USTRING_TO_WSTRING(U)` gibt ein WSTRING-Zeichen je Zeichen (zwei für ein Zeichen über U+FFFF, etwa ein Emoji), `WSTRING_TO_USTRING(W)` wandelt zurück; ein Zeichen, das nicht passt, entfällt ganz. `USTRING_TO_ARRAY_OF_BYTE` liefert die UTF-8-Bytes. Watch zeigt einen USTRING als STRING.
