---
title: SFC als Text
category: pou
keys: INITIAL_STEP, STEP, END_STEP, TRANSITION, END_TRANSITION, ACTION, END_ACTION, FROM
---
Eine Ablaufsprache lässt sich als Text in einem PROGRAM oder FUNCTION_BLOCK schreiben: Schritte mit ihren Aktionen, Transitionen mit Bedingungen und die Anweisungen der Aktionen. Die Ablaufkette beginnt im INITIAL_STEP.

## Syntax

```
INITIAL_STEP Name : Action(N); Variable(S); END_STEP
STEP Name : Action(L, T#5s); END_STEP
TRANSITION [(PRIORITY := n)] FROM Step TO Step := Condition; END_TRANSITION
TRANSITION FROM (A, B) TO (C, D) := Condition; END_TRANSITION
ACTION Name :
    Statements
END_ACTION
```

## Beispiel

{{example SFC_TEXT}}

## Hinweise

- Bestimmungszeichen: N (oder keines) solange der Schritt aktiv ist, S gesetzt bis zu einem R, R rücksetzen, P oder P1 einmal beim Eintritt, P0 einmal beim Verlassen, und mit Zeit L (höchstens), D (nach), SD, DS und SL.
- Eine Zuordnung mit einem Namen, der keine ACTION ist, steuert diese BOOL-Variable: `Pump(N)`.
- `Schritt.X` ist TRUE, solange der Schritt aktiv ist, `Schritt.T` die Zeit seitdem. `Aktion.Q` ist TRUE, solange die Aktion aktiv ist.
- Nachdem eine Aktion aktiv war, läuft sie noch einmal mit `Aktion.Q` FALSE (letzter Durchlauf), wie die Norm es verlangt. Eine Impulsaktion (P, P1, P0) läuft daher zweimal: prüfen Sie `Aktion.Q` für das, was nur einmal geschehen soll.
- Mehrere Transitionen aus einem Schritt: es schaltet die mit der niedrigsten PRIORITY, sonst die zuerst geschriebene. `FROM (A, B) TO (C, D)` verzweigt und vereinigt parallele Zweige.
- Benötigt die Procerion-Runtime. Studio hat auch einen grafischen SFC-Editor; beide werden auf dieselbe Weise zu ST.
- Im grafischen Editor kann ein Diagramm einen Reset haben (Reset, wenn nichts ausgewählt ist): ein BOOL-Ausdruck, der das Diagramm im Anfangsschritt hält, solange er TRUE ist, wie SFCInit in CODESYS. Die Vorlage Home brewery (SFC) nutzt ihn für Abort.
