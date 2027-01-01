---
title: Erste Schritte
category: studio
keys:
---
Vom leeren Projekt zum Programm, das auf der Steuerung läuft: Programm schreiben, prüfen, erstellen, übertragen und die Werte beobachten.

## Schritte

- Drücken Sie im Startfenster Neues leeres Projekt, oder wählen Sie eine Vorlage. Das Projekt hat dann eine SPS mit dem Programm `Main`; ein ganz leeres Projekt bekommt eine, wenn Sie zum ersten Mal Simulieren drücken.
- Drücken Sie im leeren Programm Beispiel: eine blinkende Lampe und dann Simulieren: Das Programm wird erstellt und läuft auf diesem PC, ohne SPS, und die Werte stehen neben den Variablen.
- Das erste Erstellen dauert einige Minuten, weil Studio die Compiler holt (unter Windows auch Node.js, wenn es auf dem PC fehlt). Ein Fehler im Programm steht unter Meldungen und ist in seiner Zeile markiert; beheben Sie ihn und drücken Sie erneut Simulieren.
- Öffnen Sie `Main (PRG)` im Projektbaum und schreiben Sie das Programm in Strukturiertem Text. Weitere Programme, Funktionsbausteine, FBD und Ladder kommen mit Objekt hinzufügen dazu.
- ST prüfen kontrolliert Syntax und Typen, ohne zu erstellen. Fehler und Warnungen stehen unter Meldungen und werden im Editor markiert.
- Verbinden Sie sich auf der Runtime-Seite des Geräts mit der Steuerung (Adresse, Benutzer und Passwort). Die Adresse allein genügt, zum Beispiel `192.168.1.10`. Beim ersten Mal zeigt Studio das Zertifikat der SPS; vergleichen Sie den Fingerabdruck und wählen Sie Der CA vertrauen und verbinden. Das Passwort wird nicht in der Projektdatei gespeichert.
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
