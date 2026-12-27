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
- Das Projekt lesen: Geräte, Objekte, ST-Quellen, FBD und Ladder sowie Fehler und Warnungen aus ST-Prüfung und Build.
- Einen Vorschlag mit derselben Prüfung wie „ST prüfen“ kontrollieren, bevor Sie ihn sehen, ohne das Projekt zu ändern.
- Einen Probe-Build mit dem echten Compiler für Ihre Steuerung machen, von einem Vorschlag oder vom Projekt, wie es ist, um zu finden, was „ST prüfen“ nicht sieht. Nichts wird hochgeladen, und Ihr eigener letzter Build bleibt.
- Die Watch-Werte lesen und sehen, welche Variablen geforct sind, während Sie testen. Er kann nicht schreiben oder forcen.
- Eine Änderung an Main oder einem ST-Objekt vorschlagen. Sie sehen die Änderung Zeile für Zeile und wählen Änderung übernehmen oder Ablehnen. Eine übernommene Änderung lässt sich mit Strg+Z rückgängig machen.

## Was er nicht kann

- Speichern, einen Build behalten, hochladen, forcen oder die Steuerung starten und stoppen. Das tun Sie selbst.
- FBD und Ladder ändern.

## Datenschutz

- Mit Claude werden Ihre Fragen und was der Assistent liest, an Anthropic gesendet. Mit Ollama auf diesem Rechner verlässt nichts den Rechner. Passwörter und Schlüssel werden nie gesendet.
- Das Gespräch wird lokal pro Projektdatei in .studio/assistant gespeichert, damit Sie beim nächsten Mal weitermachen können. Neues Gespräch löscht es.
- Wenn Sie Assistent darf Projekt und Meldungen lesen ausschalten, sieht er nur die Hilfe und was Sie schreiben.
- Siehe auch [[GETTING_STARTED]] und [[WATCH]].
