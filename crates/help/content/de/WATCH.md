---
title: Watch und Forcen
category: studio
keys:
---
Watch zeigt die Werte der Programmvariablen, während das Programm auf der Steuerung läuft. Forcen überschreibt einen Wert zum Testen, zum Beispiel um einen Eingang zu simulieren.

## Werte lesen

- Erstellen und übertragen Sie das Programm zuerst, damit Studio seine Variablen kennt.
- Live-Werte lesen (nur Lesen) aktualisiert die Werte laufend; Einmal lesen macht eine Momentaufnahme.
- Watch zeigt die Variablen, die Sie gewählt haben, und ist am Anfang leer. Suchen Sie im Feld oben nach Name oder Typ und wählen Sie mit Enter oder Klick. Variablen wählen … öffnet ein Fenster, um viele auf einmal hinzuzufügen.
- In einem Programm (ST, FBD, Ladder, SFC) oder einer Variablenliste: Klicken Sie mit der rechten Maustaste auf eine Variable und wählen Sie Zu Watch hinzufügen oder Zum Scope hinzufügen.
- Liste → Variablen des geöffneten Programms hinzufügen übernimmt das ganze Programm. × in der Zeile nimmt die Variable wieder heraus. Die Liste wird mit dem Projekt gespeichert.
- Die Kurve in der Zeile zeigt die letzten Messwerte. Ziehen Sie die Variable in das Oszilloskop, um sie in jedem Zyklus aufzuzeichnen; das Schild am Mauszeiger sagt, ob sie dort abgelegt werden kann.
- Geänderte Werte werden hervorgehoben. Fahren Sie mit der Maus über einen Wert, um den vorherigen zu sehen.
- Die Online-Werte eines geöffneten Programms werden zuerst gelesen, ohne die Watch-Liste zu ändern. Hat das Programm mehr Variablen, als die Runtime auf einmal liest, bekommt die Liste den restlichen Platz.

## Forcen

- Aktivieren Sie Forcen für diese Verbindung erlauben. Der Schalter ist nach einer neuen Verbindung oder Übertragung wieder aus.
- Klicken Sie mit der rechten Maustaste auf einen Wert, wählen Sie Wert forcen …, geben Sie den neuen Wert ein und bestätigen Sie.
- Eine geforcte Variable behält ihren Wert, bis sie freigegeben wird, auch wenn Studio die Verbindung trennt. Freigeben gibt eine Variable frei, Alle freigeben alle.
- Verbinden, Trennen oder Übertragen bei geforcten Werten gibt zuerst eine Warnung; beim zweiten Mal wird es ausgeführt. Ein neues Programm in Procerion Runtime startet ohne Forces.
- Jedes Forcen und Freigeben wird mit Zeit, Benutzer und Wert protokolliert.
- STRING-Variablen (ab Procerion Runtime v0.9) werden als Text angezeigt und können geschrieben und geforct werden: Geben Sie den Text ein, wie er ist, oder als IEC-Literal in einfachen Anführungszeichen ('It$'s', $N für eine neue Zeile). Höchstens 126 Byte.

## Rezepte

Objekt hinzufügen → Recipe Manager … unter einer SPS ergibt eine Rezeptdefinition: Zeilen sind Variablen, Spalten sind Rezepte (Wertesätze).

- Variablen hinzufügen … wählt aus dem letzten Build; ein Wert wird bei der Eingabe gegen den Typ der Variable geprüft.
- Schreiben in der Spalte eines Rezepts setzt die Variablen der SPS nach einer Bestätigung einmal auf seine Werte. Das ist normales Schreiben, kein Forcen: Das Programm kann sie wieder ändern. Ein leerer Wert bleibt, wie er ist. Höchstens 64 Werte werden zwischen zwei Zyklen übernommen, dann die nächsten 64.
- Lesen übernimmt die Werte der SPS in das Rezept; Von der SPS als neues Rezept lesen legt eine neue Spalte an.
- CSV exportieren… und CSV importieren… gehen zu und von einer Tabellenkalkulation (Semikolon, erste Zeile Variable;Type;Comment;Rezepte).
- Jeder geschriebene Wert wird mit Zeit, Benutzer und Wert protokolliert, wie beim Forcen.

### Rezepte auf der SPS

Mit **Auf der SPS** gehen die Rezepte mit dem Programm auf die SPS (Procerion-Runtime v0.60.0 oder neuer), und das Programm lädt und speichert sie selbst, auch ohne Studio. Beim Bauen deklariert Studio vier INT-Variablen im gewählten Programm (dem ersten, das die Task aufruft, wenn kein anderes gewählt ist), für eine Definition namens Beer:

- `Recipe_Beer_Load`: auf die Nummer eines Rezepts setzen (1, 2, … in der Reihenfolge der Spalten), und die Runtime schreibt seine Werte zwischen zwei Zyklen.
- `Recipe_Beer_Save`: auf die Nummer eines Rezepts setzen, und die Runtime speichert die Werte des Programms in diesem Rezept, in einer Datei auf der SPS, die Neustart und Hochladen behalten.
- `Recipe_Beer_Loaded`: das zuletzt geladene Rezept.
- `Recipe_Beer_Status`: 1 geladen, 2 gespeichert, −1 kein solches Rezept, −2 nicht geschrieben, −3 nicht gespeichert.

Die Runtime setzt Load und Save auf 0 zurück, wenn sie fertig ist; setzen Sie sie also einmal (auf eine Flanke), nicht in jedem Zyklus. Ein vom Programm gespeicherter Wert wird geladen, bis das Projekt diesem Wert einen neuen gibt: die letzte Änderung gewinnt. **Von der SPS holen** übernimmt die Werte, die die SPS jetzt lädt, in die Rezepte in Studio.

In einem HMI wählen Sie die Definition unter **Rezepte** in einer Parameterliste (Visu Designer → Parameter). Studio setzt Zeilen an den Anfang der Liste und hält sie in Einklang: **Rezept laden** und **In Rezept speichern**, wo der Bediener ein Rezept nach Namen wählt, sowie das geladene Rezept und den Status. Speichern überschreibt das Rezept auf der SPS sofort. Mit dem HMI-Gateway auf der SPS muss Schreiben eingeschaltet sein.

## Hinweise

- Forcen überschreibt das Programm und die Eingänge. Verwenden Sie es nur an einer Anlage, an der das sicher ist.
- Nicht jede Runtime unterstützt Forcen; Studio zeigt, was die verbundene kann.
- Siehe auch [[GETTING_STARTED]].
