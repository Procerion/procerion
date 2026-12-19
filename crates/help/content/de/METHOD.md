---
title: METHOD und Vererbung
category: pou
keys: METHOD, END_METHOD, THIS, SUPER, EXTENDS, OVERRIDE, ABSTRACT, FINAL
---
Eine Methode ist ein benanntes Codestück in einem Funktionsbaustein oder einer Klasse, aufgerufen mit `Instanz.Methode(...)`. Sie kann die Variablen ihrer Instanz lesen und ändern. Ein Baustein, der einen anderen mit `EXTENDS` erweitert, hat dessen Variablen und Methoden und kann eine Methode durch seine eigene ersetzen (`OVERRIDE`).

## Syntax

```
FUNCTION_BLOCK FB_Basis
METHOD PUBLIC Name : Typ
VAR_INPUT
    Eingang : Typ;
END_VAR
    Anweisungen;
    Name := Ergebnis;
END_METHOD
END_FUNCTION_BLOCK

FUNCTION_BLOCK FB_Speziell EXTENDS FB_Basis
METHOD PUBLIC OVERRIDE Name : Typ
    ...
END_METHOD
END_FUNCTION_BLOCK
```

## Beispiel

{{example METHOD}}

`FB_SlowValve` öffnet nie mehr als 80 %: sein `Open` begrenzt die Anforderung und gibt sie mit `SUPER.Open(...)` an die Methode von `FB_Valve` weiter.

## Wörter

- `THIS.Variable` ist die eigene Variable der Instanz; `THIS` kann entfallen, wenn der Name eindeutig ist.
- `SUPER.Methode()` ruft die Methode des erweiterten Bausteins auf; `SUPER()` führt dessen Rumpf aus.
- `ABSTRACT` an einem Baustein: Er kann keine eigenen Instanzen haben, nur Bausteine, die ihn erweitern. `ABSTRACT` an einer Methode: kein Code, jeder erweiternde Baustein muss ihn liefern.
- `FINAL` an einem Baustein: Kein anderer Baustein kann ihn erweitern. An einer Methode: Sie kann nicht überschrieben werden.
- `PUBLIC`, `PRIVATE`, `PROTECTED` und `INTERNAL` legen fest, wer eine Methode aufrufen darf.

## Hinweise

- Eine Methode ohne Rückgabetyp wird als Anweisung aufgerufen: `Valve.Close();`.
- Variablen im eigenen `VAR` einer Methode beginnen bei jedem Aufruf neu.
- In Studio ist eine Methode ein eigenes Objekt unter ihrem Baustein im Projektbaum (Rechtsklick auf den Baustein: Add method…).
- Eine Methode darf nicht wie ein Operator oder eine Standardfunktion heißen (`ADD`, `MIN` …), und eine Variable des Programms sollte nicht denselben Namen wie eine Methode eines verwendeten Bausteins haben.
- `SUPER` braucht die Procerion-Runtime.
