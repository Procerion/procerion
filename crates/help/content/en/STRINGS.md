---
title: Text functions (CONCAT, LEN …)
category: functions
keys: LEN, LEFT, RIGHT, MID, CONCAT, INSERT, DELETE, REPLACE, FIND, CHAR, WCHAR, USTRING, USTRING_TO_WSTRING, WSTRING_TO_USTRING
---
The text functions join, cut and search in `STRING` values, for example to build messages for a display or a log.

## Functions

- `CONCAT(A, B, …)`: A followed by B and the rest. On the Procerion runtime the result holds all of them (at least 254 characters).
- `LEN(S)`: the number of characters.
- `LEFT(S, L)` / `RIGHT(S, L)`: the first / last L characters.
- `MID(S, L, P)`: L characters from position P (the first character is position 1).
- `FIND(S, T)`: the position of T in S, 0 if not found.
- `INSERT`, `DELETE`, `REPLACE`: change a part of a text.

## Example

{{example STRINGS}}

## Notes

- Text is written in single quotes: `'Pump 1'`.
- A `STRING` has a fixed maximum length. Declare a longer one when needed, for example `STRING(200)`.
- `CHAR` and `WCHAR` hold one character (Procerion runtime): `C : CHAR := 'A';`. A character is a string of one, so it can go straight into the text functions. `CHAR_TO_BYTE(C)` gives its code, `BYTE_TO_CHAR(65)` the character for a code, `STRING_TO_CHAR(S)` the first character of S and `CHAR_TO_STRING(C)` a string. The character 0 is an empty string.
- `USTRING` holds text in UTF-8 (Procerion runtime): `U : USTRING := 'Blåbær €';`. `LEN(U)` counts bytes, so å and æ count 2 and € 3. `USTRING_TO_WSTRING(U)` gives one WSTRING character per character (two for a character beyond U+FFFF, such as an emoji), and `WSTRING_TO_USTRING(W)` turns it back; a character that does not fit is left out whole. `USTRING_TO_ARRAY_OF_BYTE` gives the UTF-8 bytes. Watch shows a USTRING as a STRING.
