---
title: Erste Schritte
category: studio
keys:
---
Vom leeren Projekt zum Programm, das auf der Steuerung läuft: Programm schreiben, prüfen, erstellen, übertragen und die Werte beobachten.

## Schritte

- Legen Sie auf der Startseite ein Projekt aus einer Vorlage an, zum Beispiel Procerion Runtime. Die Vorlage fügt die Steuerung und das Programm `Main` hinzu.
- Öffnen Sie `Main (PRG)` im Projektbaum und schreiben Sie das Programm in Strukturiertem Text. Weitere Programme, Funktionsbausteine, FBD und Ladder kommen mit Objekt hinzufügen dazu.
- ST prüfen kontrolliert Syntax und Typen, ohne zu erstellen. Fehler und Warnungen stehen unter Meldungen und werden im Editor markiert.
- Verbinden Sie sich auf der Runtime-Seite des Geräts mit der Steuerung (Adresse, Benutzer und Passwort). Das Passwort wird nicht in der Projektdatei gespeichert.
- Erstellen übersetzt das Programm für die Steuerung. Build übertragen und starten sendet und startet es. Erstellen und übertragen (Strg+F7) erledigt beides in einem Schritt, wenn eine SPS verbunden ist.
- Öffnen Sie Watch, um die Werte zu sehen: Live-Werte lesen (nur Lesen) oder Einmal lesen.

## Hinweise

- Drücken Sie im ST-Editor F1 auf einem Schlüsselwort oder Standardbaustein, um die Hilfeseite zu öffnen, siehe [[PROGRAM]] und [[FUNCTION_BLOCK]].
- Werte können zum Testen überschrieben werden, siehe [[WATCH]].
- Kurven jedes Zyklus, Traces und die Blackbox auf der SPS: [[SCOPE]].
- Ein neues Gerät (Steuerung oder E/A-Koppler) kommt mit Gerät hinzufügen … dazu.
- E/A werden in der Gerätesicht zugeordnet, siehe [[DEVICE_VIEW]]; KNX in [[KNX_SETUP]].
- Bedienpanels: [[HMI]]. Versionen und Teilen mit Git: [[PROJECT_GIT]].
- Kommen Sie nicht weiter, fragen Sie den Assistenten: [[ASSISTANT]].
- Fenster anordnen und zum Standardlayout zurückkehren: [[LAYOUT]].
- Eigene Vorlagen erstellen und teilen: [[TEMPLATES]].
- Erweiterungen und die Einstellungen von Studio: [[EXTENSIONS]].
- Berichte über das Projekt, seine E/A-Adressen und die Konfiguration auf der SPS: [[REPORTS]].
- Werte, die die SPS von Webdiensten holt (Preise, Wetter): [[DATA_SOURCES]].
