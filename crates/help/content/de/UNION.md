---
title: UNION (gemeinsamer Speicher)
category: declarations
keys: UNION, END_UNION
---
Eine `UNION` ist ein Typ, dessen Elemente alle denselben Speicher teilen. Dasselbe Bitmuster lässt sich als verschiedene Typen lesen, zum Beispiel zwei Modbus-Register als `REAL`.

## Syntax

```
TYPE U_Name : UNION
    Element1 : Typ1;
    Element2 : Typ2;
END_UNION; END_TYPE
```

## Beispiel

{{example UNION}}

## Hinweise

- Alle Elemente beginnen bei Byte 0, und der Typ ist so groß wie sein größtes Element. Die Bytereihenfolge ist Little-Endian wie auf der SPS: `Words[0]` sind die unteren 16 Bit von `Value`.
- Ein Element ist ein elementarer Typ (BOOL, Ganzzahl, Bitfolge, REAL/LREAL) oder ein `ARRAY` davon mit festen Grenzen. Zeichenketten, Strukturen und Funktionsbausteine können keine Elemente sein.
- Ein Element darf einen Anfangswert haben, zum Beispiel `Bits : DWORD := 16#3F800000;`.
- Lesen und schreiben Sie ein Element nach dem anderen: `Register.Words[1]`, nicht das ganze Feld. Bitzugriffe wie `Register.Bits.%X3` und eine Union als Ausgang (`=>`) ergeben einen Fehler mit Zeilennummer.
- Eine Union kann in einer Struktur, einem Feld, einem Funktionsbaustein und in VAR_GLOBAL stehen.
- UNION braucht die Procerion-Runtime. OpenPLC baut mit STruC++ 0.7.0, und Studio bricht den Build mit einer Erklärung ab. Watch zeigt die Union als ihre Bytes.
- Siehe auch [[TYPE]] und [[BYTE_ORDER]].
