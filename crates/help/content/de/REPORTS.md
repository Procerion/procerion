---
title: Projektberichte
category: studio
keys:
---
Der Bericht beschreibt das Projekt so, wie es gerade in Studio ist: Projektinformationen, Steuerungen, E/A, Tasks, Objekte, Bibliotheken und was das Programm zur SPS mitnimmt. Er wird über die Seite Projektinformationen → „Bericht exportieren …" geöffnet.

## Formate

- **HTML** und **PDF**: ein lesbarer Bericht mit Inhaltsverzeichnis. „mit Quelltext und Diagrammen" enthält auch den ST-Code und die FBD-/LD-Diagramme.
- **JSON**: der ganze Schnappschuss mit exaktem Text zur Weiterverarbeitung.
- **Markdown**: eine versionierbare Inventarliste.
- **E/A-Adressen CSV**: eine Zeile je Kanal der Geräteansicht mit Station, Modul, Kanal, Adresse, Typ und der Variablen, die das Programm auf der Adresse hat.
- **E/A-Zuordnung CSV**: die älteren OpenPLC-Kanäle mit Modbus-Adressen.

## Was der Bericht zeigt

- **Schnappschuss**: Studio-Version, Zeitpunkt, SHA-256 des Projekts, ob ungespeicherte Änderungen enthalten sind, und der Git-Commit der Projektdatei (mit Branch und ob die Datei seither geändert wurde).
- **E/A-Adressen**: jede Station (die eigenen Module der SPS, Koppler und Feldgeräte) mit den Adressen, die die Geräteansicht berechnet, und der Variablen, die in Main, einer GVL oder einem Programm auf der Adresse deklariert ist.
- **Konfiguration auf der SPS**: Alarme, Rezepte, Symbolkonfiguration, SPS-Dienste (Modbus-Server, Statusseite, RTU), HMI auf der SPS, Traces und Blackbox.

## Hinweise

- Der Bericht entsteht aus dem Projekt, nicht aus dem, was läuft. Er liest die Module vor Ort nicht.
- Passwörter, der HMI-Schlüssel und andere Geheimnisse sind nie enthalten. Eingebettete Dokumente werden nur mit Namen genannt.
- Siehe auch [[DEVICE_VIEW]] und [[PROJECT_GIT]].
