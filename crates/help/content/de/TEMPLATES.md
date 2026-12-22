---
title: Vorlagen
category: studio
keys:
---
Eine Vorlage ist ein Ausgangspunkt auf der Startseite: ein ganzes Projekt zum Weiterarbeiten oder ein geführter Start, der Steuerung, Main und Bausteine hinzufügt. Vorlagen sind Dateien und nicht Teil von Studio: Sie können eigene erstellen, an andere senden und deren Vorlagen installieren.

## Mit einer Vorlage beginnen

- Wählen Sie auf der Startseite eine Vorlage und Projekt erstellen. Ein vollständiges Projekt (zum Beispiel Heimbrauerei) öffnet sich als neues, ungespeichertes Projekt: Speichern unter gibt ihm Namen und Ort.
- Das Startfenster zeigt alle Vorlagen auf einmal. Oben wechseln die empfohlenen von selbst (mit den Pfeilen blättern Sie); die Liste links zeigt Favoriten, eigene Vorlagen oder eine Kategorie, und die Suche findet eine Vorlage nach Name, Beschreibung oder Inhalt. Der Stern auf einer Karte macht die Vorlage zum Favoriten. Wird das Fenster ohne Projekt geschlossen, entsteht ein leeres Projekt.

## Teile einer Vorlage ins Projekt übernehmen

**Datei → Aus Vorlage importieren …** übernimmt Teile einer Vorlage in das offene Projekt, auf die im Projektbaum gewählte Steuerung. Wählen Sie links die Vorlage und kreuzen Sie an, was Sie übernehmen: das Hauptprogramm, Programme und Bausteine, Bibliotheken, Datenquellen, Einrichtungen von Erweiterungen (etwa OCPP), Alarme, Rezepte, Traces und HMI-Visualisierungen.

- Das Hauptprogramm der Vorlage wird ein eigenes Programm (mit dem Namen der Vorlage, den Sie ändern können), aufgerufen von der Task der Vorlage. Eine Task, die dem Projekt fehlt, wird hinzugefügt.
- Ein Name, den das Projekt schon hat, bekommt einen neuen, den Sie ändern können. Ein Teil, der unverändert im Projekt ist, wird ausgelassen.
- Bekommt eine Instanz einen neuen Namen, folgen ihr die Pfade der übernommenen HMI-Seiten, Traces, Rezepte und Datenquellen (zum Beispiel `MainInstance.Mode` → `EVChargingInstance.Mode`).
- Bibliotheken kommen aus dem Bibliothekskatalog, zusammen mit den Bibliotheken, die sie brauchen. Eine Bibliothek, die das Projekt in einer anderen Version hat, wird nicht geändert: Ändern Sie sie zuerst im Bibliothekskatalog.
- Die Alarme einer Steuerung laufen in einem Programm, ebenso ihre Datenquellen. Hat das Projekt Alarme in einem anderen Programm als die Vorlage, lassen sich die Alarme der Vorlage nicht ankreuzen.

## Eine Vorlage aus dem Projekt machen

- Datei → Als Vorlage speichern … fragt nach Name, Beschreibung, Kategorie, Höhepunkten (je eine Zeile) und einem PNG-Bild für die Karte.
- Die Vorlage wird in Ihrem Vorlagenordner gespeichert (Dokumente/Procerion/Templates oder der Ordner in `PROCERION_TEMPLATES`). Mein Vorlagenordner auf der Startseite öffnet ihn.
- Verbindungen (Adresse, Benutzer und Zertifikat) werden nie übernommen, und Passwörter stehen nie in einem Projekt. Die Projektinformationen über Kunde und Anlage (Kunde, Anlage, Kontakt, Notizen, Dokumente) kommen nur mit, wenn Sie es ankreuzen.

## Eine Vorlage weitergeben

- Wählen Sie die Vorlage auf der Startseite und Vorlage exportieren …: Sie wird zu einer Datei, `Name.procerion-template`.
- Der Empfänger wählt auf der Startseite Vorlage installieren …. Studio zeigt vor der Installation, was die Datei enthält; nichts darin wird ausgeführt. Eine bereits vorhandene Vorlage wird nur nach Bestätigung ersetzt.
- Jede Datei im Paket wird gegen ihre SHA-256 geprüft, und Dateien außerhalb des Vorlagenordners werden abgelehnt.
- Die Programme einer Vorlage laufen erst auf der SPS, wenn Sie sie erstellen und hochladen: Prüfen Sie eine fremde Vorlage, bevor Sie sie an einer echten Anlage verwenden.

## Hinweise

- Eine Vorlage kann ihre Texte in mehreren Sprachen mitbringen; das Startfenster zeigt sie in der Sprache, in der Studio läuft, und auf Englisch, wo ein Text fehlt.
- Im Ordner zeigen und Vorlage löschen … gelten für Ihre eigenen Vorlagen. Aus einer Vorlage erstellte Projekte ändern sich nicht, wenn die Vorlage gelöscht wird.
- Das Format ist in `templates/README.md` im Procerion-Repository beschrieben.
