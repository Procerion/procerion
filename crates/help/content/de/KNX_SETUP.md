---
title: KNX
category: studio
keys:
---
Ein Gerät mit Procerion Runtime kann KNX-Gruppenadressen über KNXnet/IP lesen und schreiben. Ein KNX-Gateway auf der SPS übersetzt zwischen KNX und Variablen in Main.

## Einrichten

- Wählen Sie KNX unter dem Gerät im Projektbaum und drücken Sie KNX für dieses Gerät aktivieren.
- Wählen Sie unter Verbindung Tunnel (KNX-IP-Schnittstelle) mit der IP-Adresse der Schnittstelle oder Routing (Multicast) mit der Netzwerkschnittstelle.
- Punkt hinzufügen legt eine Zeile an: Signalname, Gruppenadresse (zum Beispiel 1/1/1), Datenpunkttyp (zum Beispiel 9.001) und Richtung. Ein ist KNX zur SPS, Aus ist SPS zu KNX.
- Beim Start lesen fragt den Wert ab, wenn die Verbindung steht. Bei Ausgängen antwortet Leseanfragen beantworten mit dem letzten Wert, und Wiederholen schreibt den Wert in festem Abstand erneut.

## Aus ETS importieren

- Exportieren Sie die Gruppenadressen in ETS als CSV oder XML und wählen Sie Aus ETS importieren ….
- Die Namen werden zu Signalnamen (æ, ø und å werden zu ae, oe und aa), DPST-9-1 wird zu 9.001. Alles kommt als Eingang herein; legen Sie die Richtung der Ausgänge danach fest.

## Im Programm verwenden

- In Main einfügen fügt die fehlenden Knx_-Variablen in Main ein, mit Rückgängig im ST-Editor.
- Der Build bricht mit einer Meldung ab, wenn die Konfiguration Fehler hat oder Main Variablen fehlen. Sonst geht die KNX-Konfiguration mit dem Programm mit, und die Runtime startet das Gateway beim Hochladen.
- KNX-Gateway auf der SPS zeigt, ob das Gateway läuft, solange Studio verbunden ist.
- Konfiguration exportieren … schreibt die erzeugten Dateien in einen Ordner, zur Kontrolle oder für den manuellen Betrieb.

## Hinweise

- WAGOs KNX-Module (753-646/753-1646) werden noch nicht direkt verwendet; nutzen Sie eine KNX-IP-Schnittstelle oder einen IP-Router.
- Siehe auch [[DEVICE_VIEW]] und [[GETTING_STARTED]].
