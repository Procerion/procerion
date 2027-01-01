---
title: CLASS
category: pou
keys: CLASS, END_CLASS, PUBLIC, PRIVATE, PROTECTED, INTERNAL
---
Eine Klasse hält Variablen zusammen mit den Methoden und Eigenschaften, die mit ihnen arbeiten, hat aber keinen eigenen Rumpf: Man ruft ihre Methoden auf, nicht die Instanz. Klassen erweitern einander und implementieren Schnittstellen wie Funktionsbausteine.

## Syntax

```
CLASS C_Name EXTENDS C_Basis IMPLEMENTS I_Name
VAR
    Variable : Typ;
END_VAR
METHOD PUBLIC Name : Typ
    ...
END_METHOD
END_CLASS
```

## Beispiel

{{example CLASS}}

## Hinweise

- Verwenden Sie eine Klasse für etwas, das über seine Methoden bedient wird (ein Zähler, eine Warteschlange, ein Rezept), und einen [[FUNCTION_BLOCK]] für Logik, die jeden Zyklus mit Ein- und Ausgängen läuft.
- `VAR PUBLIC` macht eine Variable von außen lesbar; der Compiler prüft `PRIVATE` und die anderen Wörter an Variablen noch nicht, daher sind alle Variablen erreichbar.
- `ABSTRACT` und `FINAL` wirken wie bei Funktionsbausteinen, siehe [[METHOD]]. Schnittstellen: [[INTERFACE]].
- In Studio ist eine Klasse ein eigenes Objekt im Projektbaum (Objekt hinzufügen → Klasse …), mit ihren Methoden und Eigenschaften darunter.
- Klassen brauchen die Procerion-Runtime: Der Build macht aus jeder Klasse einen Funktionsbaustein. Ein Build für OpenPLC bricht mit einer Meldung ab.
