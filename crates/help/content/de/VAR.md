---
title: VAR-Abschnitte
category: declarations
keys: VAR, VAR_INPUT, VAR_OUTPUT, VAR_IN_OUT, VAR_GLOBAL, VAR_EXTERNAL, VAR_TEMP, END_VAR, CONSTANT, RETAIN, PERSISTENT, AT, VAR_CONFIG, VAR_ACCESS
---
Variablen werden in Abschnitten zwischen `VAR…` und `END_VAR` deklariert. Der Abschnitt legt fest, wer die Variable lesen und schreiben darf.

## Syntax

```
VAR
    Name : Typ;
    Name : Typ := Anfangswert;
    Eingang AT %IX0.0 : BOOL;
END_VAR
```

## Abschnitte

- `VAR`: lokale Variablen. In Programmen und Funktionsbausteinen behalten sie ihren Wert zwischen den Zyklen.
- `VAR_INPUT`: Eingänge, vom Aufrufer gesetzt.
- `VAR_OUTPUT`: Ausgänge, vom Aufrufer gelesen.
- `VAR_IN_OUT`: als Referenz übergeben; der Baustein liest und ändert die Variable des Aufrufers.
- `VAR_TEMP`: temporär, beginnt bei jedem Aufruf wieder mit dem Anfangswert.
- `VAR_GLOBAL` / `VAR_EXTERNAL`: im ganzen Projekt gemeinsam genutzt.
- `VAR CONSTANT`: Werte, die nicht geändert werden können. `VAR RETAIN` und `VAR PERSISTENT`: Die Procerion-Runtime behält beide über Neustart, Download und Update, nach Pfad und Typ. Objekt hinzufügen → Persistente Variablen … legt eine Liste `VAR_GLOBAL PERSISTENT RETAIN` an. RETAIN zurücksetzen … in der Karte Runtime der Runtime-Verbindung gibt einem gestoppten Programm wieder seine Anfangswerte, auch RETAIN und PERSISTENT, und löscht die gespeicherten Werte (Runtime v0.59.0). Eine solche Liste zeigt über dem Editor „Von der Runtime behalten“: alle RETAIN- und PERSISTENT-Variablen, die der letzte Build behält, auch in Funktionsbausteininstanzen (ihre Instanzpfade müssen nicht wie in CODESYS in der Liste stehen).

## Beispiel

{{example VAR}}

## Hinweise

- `AT %IX`, `%QX`, `%IW`, `%QW` verbinden eine Variable mit einem Ein- oder Ausgang im I/O-Mapping.
- `AT %I*`, `%Q*` oder `%M*` lässt die Adresse offen: `VAR_CONFIG` vergibt sie je Instanz, nach Ressource und Programminstanz (die Ressource darf fehlen). `VAR_CONFIG` kann einer Instanz auch einen eigenen Anfangswert geben. Benötigt die Procerion-Runtime; der Anfangswert wird beim ersten Lauf des Programms gesetzt, und `VAR_ACCESS` (`Name : MainInstance.Level : REAL READ_ONLY;` oder `READ_WRITE`) kommt beim Build in die Symbolkonfiguration der SPS, sodass das HMI-Gateway auf der SPS den Pfad lesen, mit `READ_WRITE` auch schreiben darf (nur wenn die SPS eine Symbolkonfiguration hat).

  ```
  Valve AT %Q* : BOOL;                       (* im Funktionsbaustein Pump *)
  VAR_CONFIG
      Res0.Main.P1.Valve AT %QX0.3 : BOOL;
      Res0.Main.P1.Limit : INT := 40;
  END_VAR
  ```
- Die Typen sind unter [[DATATYPES]], [[ARRAY]] und [[TYPE]] beschrieben.
