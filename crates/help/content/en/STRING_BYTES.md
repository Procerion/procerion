---
title: Text as bytes (STRING_TO_ARRAY_OF_BYTE)
category: functions
keys: STRING_TO_ARRAY_OF_BYTE, ARRAY_OF_BYTE_TO_STRING, WSTRING_TO_ARRAY_OF_BYTE, ARRAY_OF_BYTE_TO_WSTRING
---
A serial line, a network telegram or a device register holds bytes, not text. These functions put the characters of a text into an `ARRAY OF BYTE` and read them back.

## Functions

- `STRING_TO_ARRAY_OF_BYTE(S)`: the characters of S, one byte each, from the first element of the array. Elements after the text are 0; characters that do not fit are left out.
- `ARRAY_OF_BYTE_TO_STRING(A)`: the text in A, up to the first byte that is 0 or the end of the array.
- `WSTRING_TO_ARRAY_OF_BYTE(W)` and `ARRAY_OF_BYTE_TO_WSTRING(A)`: the same for a `WSTRING`, two bytes per character with the low byte first (UTF-16LE). A 0 character ends the text, and a lone last byte is left out.

## Example

{{example STRING_BYTES}}

## Notes

- The array may have any bounds, for example `ARRAY [1..32] OF BYTE`; the text starts at its lower bound.
- When the result goes into a shorter `STRING`, the start of the text is kept.
- IEC 61131-3:2025 also has `USTRING` (UTF-8), which the compiler does not have yet.
- These functions come with the Procerion Runtime (v0.33.0 or later); a build for OpenPLC does not have them.
