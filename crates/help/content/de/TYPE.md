---
title: TYPE (Strukturen und Aufzählungen)
category: declarations
keys: TYPE, END_TYPE, STRUCT, END_STRUCT
---
`TYPE` definiert eigene Datentypen: Aufzählungen mit benannten Werten und Strukturen, die mehrere Variablen zu einer zusammenfassen.

## Syntax

```
TYPE
    E_Name : (Wert1, Wert2, Wert3);
    ST_Name : STRUCT
        Element : Typ;
    END_STRUCT;
END_TYPE
```

## Beispiel

{{example TYPE}}

## Hinweise

- Elemente einer Struktur werden mit einem Punkt gelesen und geschrieben: `Pump.Speed := 50.0;`.
- Aufzählungen machen [[CASE]]-Anweisungen gut lesbar.
- Die Typdefinitionen stehen vor den Programmen, die sie verwenden, oder in einem eigenen Objekt.
- Eine Struktur kann jedem Element seinen Platz geben, für ein Telegramm oder einen Kommunikationspuffer: `Head AT %B0 : INT;`. Eine Variable des Typs auf einer Byteadresse hat dann jedes Element auf dieser Adresse plus seiner eigenen (Procerion-Runtime; in VAR eines PROGRAM oder in VAR_GLOBAL). %W, %D und %L zählen 2, 4 und 8 Bytes, und ein Element muss auf einem ganzen Vielfachen seiner Größe beginnen.

  ```
  TYPE Telegram : STRUCT
      Head AT %B0 : INT;
      Ready AT %X2.1 : BOOL;
      Value AT %D1 : DINT;
  END_STRUCT; END_TYPE

  Rx AT %IB8 : Telegram;      (* Head %IW4, Ready %IX10.1, Value %ID3 *)
  ```
