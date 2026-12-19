---
title: Tekstfunksjoner (CONCAT, LEN …)
category: functions
keys: LEN, LEFT, RIGHT, MID, CONCAT, INSERT, DELETE, REPLACE, FIND, CHAR, WCHAR, USTRING, USTRING_TO_WSTRING, WSTRING_TO_USTRING
---
Tekstfunksjonene skjøter, klipper og søker i `STRING`-verdier, for eksempel for å bygge meldinger til et display eller en logg.

## Funksjoner

- `CONCAT(A, B, …)`: A etterfulgt av B og resten. På Procerion-runtimen har resultatet plass til alle (minst 254 tegn).
- `LEN(S)`: antall tegn.
- `LEFT(S, L)` / `RIGHT(S, L)`: de første / siste L tegnene.
- `MID(S, L, P)`: L tegn fra posisjon P (første tegn er posisjon 1).
- `FIND(S, T)`: posisjonen til T i S, 0 hvis den ikke finnes.
- `INSERT`, `DELETE`, `REPLACE`: endrer en del av en tekst.

## Eksempel

{{example STRINGS}}

## Merknader

- Tekst skrives i enkle anførselstegn: `'Pump 1'`.
- En `STRING` har en fast maksimal lengde. Deklarer en lengre ved behov, for eksempel `STRING(200)`.
- `CHAR` og `WCHAR` holder ett tegn (Procerion-runtimen): `C : CHAR := 'A';`. Et tegn er en streng med ett tegn, så det kan brukes rett i tekstfunksjonene. `CHAR_TO_BYTE(C)` gir tegnkoden, `BYTE_TO_CHAR(65)` tegnet for en kode, `STRING_TO_CHAR(S)` første tegn i S og `CHAR_TO_STRING(C)` en streng. Tegnet 0 er en tom streng.
- `USTRING` holder tekst i UTF-8 (Procerion-runtimen): `U : USTRING := 'Blåbær €';`. `LEN(U)` teller byte, så å og æ teller 2 og € 3. `USTRING_TO_WSTRING(U)` gir ett WSTRING-tegn per tegn (to for et tegn over U+FFFF, som en emoji), og `WSTRING_TO_USTRING(W)` gjør det tilbake; et tegn som ikke får plass, utelates helt. `USTRING_TO_ARRAY_OF_BYTE` gir UTF-8-bytene. Watch viser en USTRING som STRING.
