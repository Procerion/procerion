---
title: Versionen des Projekts
category: studio
keys:
---
Studio bewahrt Versionen der Projektdatei mit Git auf: eine Liste gespeicherter Versionen, ein Vergleich dessen, was sich in ST, FBD und Ladder geändert hat, und Synchronisierung mit einem Server. Für die tägliche Arbeit müssen Sie Git nicht kennen.

## Öffnen

- Datei → Versionen … oder Versionen … unter Projektinformationen.
- Die Karte oben zeigt, ob es Änderungen seit der letzten Version gibt, welche Version die letzte ist und ob das Projekt einem Server folgt.
- Liegt das Projekt noch in keiner Versionshistorie, legt Versionshistorie beginnen eine im Projektordner auf diesem PC an. Nichts wird irgendwohin gesendet.

## Eine Version speichern

- Als Version speichern … fragt, was sich geändert hat. Version speichern bewahrt den jetzigen Stand des ganzen Projekts. Hat der Editor ungespeicherte Änderungen, wird das Projekt zuerst gespeichert.
- Beim ersten Mal fragt Studio nach Name und E-Mail, die mit jeder Version gespeichert werden.
- Mit der letzten Version vergleichen zeigt die Änderungen je ST-Quelle, FBD- und Ladder-Netzwerk und Einstellungsbereich, vorher und nachher.

## Die Liste der Versionen

- Jetzt ist das Projekt, wie es ist; darunter stehen die gespeicherten Versionen, die neueste zuerst.
- Zeigen Sie auf eine Version: Mit jetzt vergleichen zeigt, was sich seitdem geändert hat, Als Kopie öffnen öffnet diese Version als neues, ungespeichertes Projekt. Die Historie wird nicht geändert, und das offene Projekt bleibt, wie es ist, bis Sie wählen.

## Mit einem Server synchronisieren

- Server verbinden … öffnet die Servereinstellungen unter Erweitert.
- Synchronisieren holt neue Versionen vom Server und sendet Ihre. Hat nur der Server neue Versionen, wird das Projekt aktualisiert und neu geöffnet. Speichern Sie Ihre Änderungen zuerst als Version.
- Haben Sie und der Server beide neue Versionen, führt Studio sie nicht selbst zusammen; Mit dem Server vergleichen zeigt den Unterschied.

## Erweitert

- Erweitert (Git) enthält Branches, Staging, die Serververbindung, den Autor und die ganze Historie, mit den Begriffen von Git.
- Studio aktualisiert nur vorwärts (Fast-Forward) und erzwingt nie einen Push.
- Projektpakete (Datei → Projektpaket exportieren …) sind eine Alternative ohne Git.
- Siehe auch [[GETTING_STARTED]].
