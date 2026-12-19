---
title: Bitschieben (SHL, SHR, ROL, ROR)
category: functions
keys: SHL, SHR, ROL, ROR
---
Die Schiebefunktionen verschieben die Bits in einem `BYTE`, `WORD`, `DWORD` oder `LWORD`. `SHL` und `SHR` schieben und füllen mit Nullen auf, `ROL` und `ROR` rotieren, sodass herausfallende Bits auf der anderen Seite wieder hereinkommen.

## Funktionen

- `SHL(Wert, N)`: N Bits nach links schieben.
- `SHR(Wert, N)`: N Bits nach rechts schieben.
- `ROL(Wert, N)` / `ROR(Wert, N)`: N Bits nach links / rechts rotieren.

## Beispiel

{{example BITS}}

## Hinweise

- Zusammen mit `AND`, `OR` und `XOR` ([[OPERATORS]]) werden einzelne Bits in Statuswörtern von Geräten ausgewertet und gesetzt.
- Verwenden Sie `16#` für Hexadezimalzahlen, zum Beispiel `16#00F0`.
