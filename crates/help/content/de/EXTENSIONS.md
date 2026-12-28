---
title: Erweiterungen und Einstellungen
category: studio
keys:
---
Erweiterungen bringen Ansichten für das Oszilloskop, Dienste auf der SPS (etwa Home Assistant oder ein Zentralsystem für Ladestationen), Werkzeuge und Geräte. Die Einstellungen von Studio selbst stehen in einem Fenster.

## Erweiterungen

Öffnen Sie die Seite mit **Online → Erweiterungen** im Menüband oder im Projektbaum. Die Liste links zeigt alle, die installierten, die mit einer Aktualisierung oder eine Kategorie; die Suche durchsucht Namen und Beschreibungen. Drücken Sie auf eine Karte, um zu lesen, was die Erweiterung tut und wo Sie sie danach in Studio finden.

- **Installieren** und **Aktualisieren** laden die Erweiterung und nehmen sie sofort in Gebrauch. Studio prüft, dass der Katalog von Procerion signiert ist und das Paket dem Katalog entspricht.
- **Aus einer Datei** installiert ein Paket, das Sie auf anderem Weg bekommen haben: ein Zip oder einen Ordner mit `package.toml`. Wer ein solches Paket erstellt hat, kann Studio nicht erkennen; hat es eigene Programme, fragt es, ob Sie der Quelle vertrauen.
- **Entfernen …** steht auf der Seite einer Erweiterung, die Sie installiert haben. Was Projekte dafür eingerichtet haben, bleibt in ihnen, und auf einer SPS läuft sie weiter.
- Eine mitgelieferte Erweiterung lässt sich nicht entfernen, aber eine neuere Version aus dem Katalog wird an ihrer Stelle verwendet. Die Runtimes Procerion und OpenPLC folgen Studio.

Ohne Netzwerk zeigt die Seite die installierten Erweiterungen und den Katalog vom letzten Mal.

## Einstellungen

**Strg+,** oder die Schaltfläche **Einstellungen** oben rechts öffnet die Einstellungen auf diesem Computer: Sprache, womit Studio startet, Design, Zoom und Menüband, laufende Prüfung von ST, der Assistent, Erweiterungen, der Modulkatalog und wo Studio seine Dateien ablegt. Eine Änderung gilt sofort.

Einstellungen, die zu einem Projekt oder einer SPS gehören, stehen im Projektbaum, nicht hier.

Siehe auch [[GETTING_STARTED]], [[LAYOUT]] und [[ASSISTANT]].
