---
title: Der Assistent
category: studio
keys:
---
Der Assistent ist ein Chat in Studio, der Sie durch das ganze Projekt begleitet: Planung, E/A-Zuordnung, ST-Code, Build-Fehler, Hochladen und Testen. Er verwendet Claude von Anthropic oder ein lokales Modell in Ollama.

## Erste Schritte

- Öffnen Sie ihn mit Ansicht → Assistent oder Assistenten fragen … im selben Register.
- Drücken Sie Einstellungen im Bereich und fügen Sie einen API-Schlüssel von Anthropic ein. Er wird im Schlüsselbund des Systems gespeichert, nie im Projekt. Die Umgebungsvariable ANTHROPIC_API_KEY wird verwendet, wenn sie gesetzt ist.
- Soll nichts den Rechner verlassen, wählen Sie in Einstellungen Dienst → Ollama (lokales Modell) und ein Modell mit Werkzeugen, zum Beispiel qwen3:14b. Ollama braucht keinen Schlüssel.
- Geben Sie eine Frage ein und drücken Sie Enter. Umschalt+Enter fügt eine Zeile ein.

## Was er kann

- Die Hilfeseiten und Beispiele lesen und mit denselben Schaltflächennamen antworten, die Studio zeigt.
- Eine Projektvorlage von der Startseite vorschlagen und ihre README und Quellen lesen, damit Sie mit einem funktionierenden Programm beginnen.
- Mit Claude: das ganze Projekt erstellen und ändern. Er arbeitet an einem Entwurf, einer Kopie des Projekts, wie es in Studio geöffnet ist, und kann ST schreiben, FBD, Ladder und SFC zeichnen, Bedienbilder (HMI), Alarme, Rezepte, Traces und Tests anlegen, eine SPS und Bibliotheken hinzufügen und die Tasks einrichten.
- Den Entwurf auf Ihrem Computer prüfen, erstellen, testen und simulieren, bevor er Ihnen etwas zeigt. Nichts wird hochgeladen, und Ihr eigener letzter Build bleibt.
- Alles als einen Vorschlag zeigen, mit dem, was neu, geändert und entfernt ist. Klicken Sie auf eine geänderte ST-Quelle, um sie Zeile für Zeile zu sehen. „Ins Projekt übernehmen“ setzt ihn ein, „Zurücknehmen“ entfernt ihn wieder, solange Sie das Projekt danach nicht geändert haben, und „Ablehnen“ verwirft den Entwurf.
- Fehler und Warnungen, die Watch-Werte und die geforcten Variablen lesen, während Sie testen. Er kann nicht in die SPS schreiben oder forcen.
- Mit einem lokalen Modell in Ollama: das Projekt lesen, ST prüfen und probeweise erstellen und jeweils eine Änderung an Main oder einem ST-Objekt vorschlagen. „Änderung übernehmen“ setzt sie ein, und Strg+Z macht sie rückgängig.

## Gut zu wissen

- Ein Vorschlag ist nicht gespeichert: Speichern Sie das Projekt nach dem Übernehmen. Sind Sie mit der SPS verbunden, wird die Verbindung beim Übernehmen getrennt; das Programm auf der SPS bleibt unverändert.
- Ändern Sie das Projekt, während der Assistent arbeitet, sagt die Karte das vor dem Übernehmen.
- Um das Programm ohne SPS auszuprobieren, übernehmen Sie den Vorschlag und drücken Simulieren.

## Was er nicht kann

- Speichern, hochladen, forcen oder die Steuerung starten und stoppen. Das tun Sie selbst.
- E/A-Module, Koppler und KNX einrichten. Das tun Sie in der Geräteansicht.

## Datenschutz

- Mit Claude werden Ihre Fragen und was der Assistent liest, an Anthropic gesendet. Mit Ollama auf diesem Rechner verlässt nichts den Rechner. Passwörter und Schlüssel werden nie gesendet.
- Das Gespräch wird lokal pro Projektdatei in .studio/assistant gespeichert, damit Sie beim nächsten Mal weitermachen können. Neues Gespräch löscht es.
- Wenn Sie Assistent darf Projekt und Meldungen lesen ausschalten, sieht er nur die Hilfe und was Sie schreiben.
- Siehe auch [[GETTING_STARTED]] und [[WATCH]].
