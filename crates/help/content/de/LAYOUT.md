---
title: Fenster und Layouts
category: studio
keys:
---
Projektbaum, Dokumente, Symbole und Eigenschaften, das Meldungsfenster und Watch sind Fenster, die Sie selbst anordnen. Ein durcheinandergebrachtes Layout ist immer einen Klick vom Standard entfernt.

## Das Menüband

- Die Register oben (Start, Einfügen, Online, Debuggen, Analyse, Projekt, Ansicht) enthalten die Befehle in benannten Gruppen. In einem schmalen Fenster zeigen die Gruppen kleinere Befehle, dann nur die Symbole; der Name steht im Tooltip.
- Ein geöffnetes FBD-, Ladder- oder SFC-Programm und eine Visualisierung im Visu Designer haben ein eigenes Register (FBD, Ladder, SFC oder Visu) mit ihren Werkzeugen: bearbeiten, einfügen, anordnen, Ansicht und die übrigen. Es erscheint mit dem Dokument und verschwindet, wenn Sie es verlassen. Über der Zeichnung steht nur eine Zeile mit dem, was Sie ständig brauchen, etwa Rückgängig und Wiederholen.
- Symbole und Eigenschaften stehen neben Programmen. Einstellungsseiten, zum Beispiel Alarme und Rezepte, nutzen die ganze Breite, und das Panel kommt zurück, wenn Sie ein Programm öffnen. Ein Fragezeichen neben dem Namen einer Seite erklärt, wofür sie da ist.
- Erstellen, Erstellen und übertragen, Simulieren, Start, Stopp und Verbinden stehen immer rechts neben den Registern.
- Strg+F1 oder ein Doppelklick auf ein Register reduziert das Menüband auf die Register. Ein Klick auf ein Register zeigt dann seine Befehle, bis Sie einen verwenden.
- Strg+Umschalt+P findet jeden Befehl nach seinem Namen. Im ST-Editor öffnen dieselben Tasten die Befehle des Editors.
- Datei enthält die Projektbefehle und unter Alle Menüs die früheren Menüs.

## Fenster anordnen

- Ziehen Sie ein Fenster an seinem Reiter auf die erscheinenden Pfeile: links, rechts, oben, unten oder in die Mitte, um es als Reiter neben ein anderes Fenster zu legen.
- Ziehen Sie es aus den Fenstern heraus, um es als schwebendes Fenster zu lösen, und zurück auf die Pfeile, um es wieder anzudocken.
- Ziehen Sie die Linie zwischen zwei Fenstern, um die Größe zu ändern.
- Schließen Sie ein Fenster mit × an seinem Reiter; unter Ansicht holen Sie es zurück (Projektbaum, Meldungsfenster, Watch, Eigenschaften). Es erscheint dort, wo das Standardlayout es hat.
- Die Dokumente bleiben immer; sie lassen sich weder schließen noch lösen.
- Zwei Dokumente gleichzeitig: Ziehen Sie einen Dokumentreiter aus der Reiterleiste (weit unten im Fenster loslassen, um es darunter zu legen), Rechtsklick auf den Reiter → Daneben öffnen oder Darunter öffnen, oder Ansicht → Daneben öffnen. Das legt das aktive Dokument in ein eigenes Fenster, das Sie wie die anderen ziehen, stapeln oder lösen können. Klicken Sie in ein Fenster, um sein Dokument zu aktivieren (Symbole, Eigenschaften und Tastenkürzel folgen). Rechtsklick auf den Reiter → Zurück zu den Dokumenten, oder × schließt das Dokument. Daneben geöffnete Dokumente werden nicht mit einem Layout gespeichert.
- Watch: In eigenem Fenster öffnen legt Watch in ein echtes eigenes Fenster, das Sie auf einen anderen Bildschirm ziehen können; schließen Sie es oder wählen Sie Watch hierher zurückholen, um es ins Fenster zurückzubringen. Die Watch-Grafik hat ebenfalls eine eigene Fenstertaste.

## Layouts

- Ansicht → Arbeitsbereiche → Layout zurücksetzen: zurück zum Standard (Baum links, Dokumente in der Mitte, Symbole und Eigenschaften rechts, Meldungen und Watch als Reiter unten).
- Arbeitsbereiche: Programmierung ist der Standard; Inbetriebnahme gibt Watch ein hohes Fenster mit den Meldungen daneben und lässt Symbole und Eigenschaften weg.
- Aktuelles Layout speichern als: geben Sie einen Namen ein und wählen Sie es später unter Gespeicherte Layouts; × löscht es. Ein vorhandener Name wird ersetzt. Höchstens 20.
- Studio merkt sich Ihr Layout zwischen den Sitzungen, pro Benutzer (`.studio/layouts.json`). Schwebende Fenster öffnen sich wieder an einer Standardstelle.
- Im Visu-Designer und auf der CNC-Seite machen das Meldungsfenster, Watch sowie Symbole und Eigenschaften Platz (Symbole auch in Bibliotheken) und kehren zurück, wenn Sie die Seite verlassen.

## Hinweise

- Siehe auch [[GETTING_STARTED]] und [[WATCH]].
