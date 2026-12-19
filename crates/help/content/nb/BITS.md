---
title: Bitskift (SHL, SHR, ROL, ROR)
category: functions
keys: SHL, SHR, ROL, ROR
---
Skiftfunksjonene flytter bitene i en `BYTE`, `WORD`, `DWORD` eller `LWORD`. `SHL` og `SHR` skifter og fyller med nuller, `ROL` og `ROR` roterer slik at bitene som faller ut, kommer inn igjen på den andre siden.

## Funksjoner

- `SHL(Verdi, N)`: skift N bit mot venstre.
- `SHR(Verdi, N)`: skift N bit mot høyre.
- `ROL(Verdi, N)` / `ROR(Verdi, N)`: roter N bit mot venstre / høyre.

## Eksempel

{{example BITS}}

## Merknader

- Sammen med `AND`, `OR` og `XOR` ([[OPERATORS]]) plukker de ut og setter enkeltbit i statusord fra enheter.
- Bruk `16#` for heksadesimale tall, for eksempel `16#00F0`.
