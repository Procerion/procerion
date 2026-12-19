---
title: INTERFACE
category: pou
keys: INTERFACE, END_INTERFACE, IMPLEMENTS
---
Eine Schnittstelle listet Methoden (und Eigenschaften) ohne Code auf. Ein Funktionsbaustein oder eine Klasse, die die Schnittstelle nach `IMPLEMENTS` nennt, verspricht, sie zu haben, und eine Variable vom Schnittstellentyp kann jeden solchen Baustein aufnehmen. So kann eine Schleife eine Pumpe, einen Lüfter und ein Ventil auf dieselbe Weise starten.

## Syntax

```
INTERFACE I_Name
METHOD Name : Typ
VAR_INPUT
    Eingang : Typ;
END_VAR
END_METHOD
END_INTERFACE

FUNCTION_BLOCK FB_Name IMPLEMENTS I_Name
    (* dieselben Methoden, mit Code *)
END_FUNCTION_BLOCK
```

## Beispiel

{{example INTERFACE}}

Jedes Element von `Drives` enthält einen anderen Baustein; `Drives[I].Start()` führt die Methode des Bausteins aus, den es enthält.

## Zuweisungsversuch ?=

`Ziel ?= Quelle;` fragt, ob der Baustein hinter `Quelle` den Typ von `Ziel` hat. Wenn ja, verweist `Ziel` auf ihn, sonst ist `Ziel` `NULL`. `Ziel` ist eine Schnittstelle oder ein `REF_TO` auf einen Bausteintyp, `Quelle` eine Schnittstelle oder eine Referenz. Im Beispiel ist der erste Antrieb eine Pumpe, der zweite nicht.

## Hinweise

- In Studio ist eine Schnittstelle ein eigenes Objekt im Projektbaum; Methodenprototypen werden über ihr Menü hinzugefügt.
- Studio prüft, dass die Methoden eines Bausteins den Rückgabetyp und die Eingänge haben, die die Schnittstelle vorgibt.
- Eine Schnittstellenvariable, die nichts enthält, ist `NULL`; eine darüber aufgerufene Methode ist ein Fehler: Auf der Procerion-Runtime stoppt das Programm mit abgeschalteten Ausgängen im Zustand ERROR. Prüfen Sie daher `<> NULL`, wenn sie leer sein kann.
- Siehe [[METHOD]] für Methoden und Vererbung, [[PROPERTY]] für Eigenschaften und [[CLASS]] für Klassen.
- Schnittstellenvariablen und `?=` brauchen die Procerion-Runtime; OpenPLC-Builds haben sie nicht.
