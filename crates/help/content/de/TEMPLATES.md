---
title: Vorlagen
category: studio
keys:
---
Eine Vorlage ist ein Ausgangspunkt auf der Startseite: ein ganzes Projekt zum Weiterarbeiten oder ein geführter Start, der Steuerung, Main und Bausteine hinzufügt. Vorlagen sind Dateien und nicht Teil von Studio: Sie können eigene erstellen, an andere senden und deren Vorlagen installieren.

## Mit einer Vorlage beginnen

- Wählen Sie auf der Startseite eine Vorlage und Projekt erstellen. Ein vollständiges Projekt (zum Beispiel Heimbrauerei) öffnet sich als neues, ungespeichertes Projekt: Speichern unter gibt ihm Namen und Ort.
- Das Startfenster zeigt alle Vorlagen auf einmal. Oben wechseln die empfohlenen von selbst (mit den Pfeilen blättern Sie); die Liste links zeigt Favoriten, eigene Vorlagen oder eine Kategorie, und die Suche findet eine Vorlage nach Name, Beschreibung oder Inhalt. Der Stern auf einer Karte macht die Vorlage zum Favoriten. Wird das Fenster ohne Projekt geschlossen, entsteht ein leeres Projekt.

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
