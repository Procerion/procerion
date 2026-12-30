---
title: Gerätesicht und E/A-Zuordnung
category: studio
keys:
---
Die Gerätesicht zeigt die SPS und ihre Koppler so, wie sie verbunden sind, mit den Modulen in einem Rack und einer Übersicht über jeden Kanal und jede Adresse. Dort ordnen Sie E/A zu, indem Sie einen Variablennamen eingeben und einen Typ wählen.

## Öffnen

- Unter dem Gerät im Projektbaum öffnet Gerätesicht das Netzwerk: die SPS oben, die Koppler darunter. Klicken Sie auf einen Kasten oder eine Station im Baum, um sie zu öffnen.
- Die Stationen sind die SPS mit ihren eigenen K-Bus-Modulen und jeder WAGO-Koppler 750-362. + Koppler 750-362 fügt einen neuen hinzu.

## Module

- Modul hinzufügen, Modul entfernen und die Pfeile bauen die Modulliste in derselben Reihenfolge wie auf der Schiene auf. Strg+Z macht rückgängig.
- Vom Koppler lesen liest die Modulliste, die der Koppler meldet, und zeigt Abweichungen pro Steckplatz. Modulliste des Kopplers verwenden übernimmt die Liste ins Projekt.
- Ein Weidmüller UR20-FBC-MOD-TCP legt seine Module in Steckplatzreihenfolge ab, byteweise, ein Modul mit zwei oder mehr Bytes auf einem ganzen Register. Der Koppler meldet die ID jedes Moduls und wo seine Daten liegen, daher zeigt Vom Koppler lesen auch eine Adresse, die von der in Studio abweicht.
- Auf der SPS-Station tun Vom Gerät lesen und Modulliste des Geräts verwenden dasselbe mit der K-Bus-Tabelle, die die Runtime gelesen hat. Dazu ist eine Verbindung zur Runtime nötig.

## Kanäle zuordnen

- Die Geräteübersicht hat eine Zeile pro Kanal mit fester Adresse. Geben Sie einen Variablennamen ein und wählen Sie einen Typ: BOOL für digitale Kanäle, INT, UINT, WORD oder REAL (skaliert) für analoge, einen Bytebereich oder Baustein für komplexe Module.
- Standardnamen eintragen gibt leeren Zeilen Namen wie S1_DI1.
- Wählen Sie unter Einfügen in ein Ziel (Main, eine GVL oder eine neue GVL) und drücken Sie Einfügen. Die Deklarationen landen dort; Skalierung und Bausteinaufrufe kommen immer in Main.
- Als Struktur einfügen erstellt für das gewählte Modul einen Datentyp mit einem Element pro Kanal.
- Zeilen, die schon eine Variable haben, zeigen deren Namen und wo sie deklariert ist.

## Feldgeräte über Modbus

- Eine Wärmepumpe, ein Lüftungsgerät oder ein Zähler wird als Feldgerät hinzugefügt: Wählen Sie es im Gerätekatalog unter + Gerät …, oder wählen Sie Generisch → Modbus-TCP-Gerät (eigene Registerliste).
- Ein Gerät an einer seriellen Leitung (RS-485) wird mit Generisch → Modbus-RTU-Gerät hinzugefügt. Wählen Sie den Anschluss an der SPS (/dev/ttyO0 am PFC200, RS-485 wird im WBM gewählt), Unit, Baudrate, Parität und Stoppbits. Die Geräte an einem Anschluss teilen sich die Leitung und brauchen dieselben Einstellungen, aber jedes seine eigene Unit.
- Registerliste importieren (CSV) … liest die Liste des Herstellers. Die erste Zeile benennt die Spalten; Name und Adresse sind nötig, Funktion (holding, input, coil, discrete), Format (int16, uint16, int32, uint32, float32), Skalierung, Einheit und Richtung (R, W, R/W) werden gelesen, wenn vorhanden. Modicon-Adressen wie 40001 werden verstanden, und Adressen beginnen bei 1 gilt für Listen, die ab 1 zählen.
- Die Punkte erhalten feste Adressen im Bereich des Geräts und erscheinen als Zeilen der Geräteübersicht. Ein Punkt mit R/W wird Eingang und Ausgang.
- Die Runtime liest die Eingänge in jedem Zyklus und schreibt einen Ausgang nur, wenn sich sein Wert ändert. Beim Stopp behält das Gerät den letzten Wert.
- CSV exportieren … und In den Gerätekatalog exportieren … schreiben die Liste wieder aus; Letzteres liefert die Tabellen, die ein Gerät im Katalog braucht.

## BACnet/IP-Geräte

- Ein Raumregler, ein Lüftungsgerät oder ein Zähler mit BACnet/IP wird mit Generisch → BACnet/IP-Gerät (eigene Objektliste) hinzugefügt. Geben Sie die IP-Adresse ein (mit :Port, wenn das Gerät nicht 47808 verwendet).
- Objektliste importieren (EDE) … liest die EDE-Datei des Herstellers oder Integrators. Hat die Datei mehrere Geräte, geben Sie zuerst die Instanz des Geräts unter BACnet-Gerät ein. Eingänge werden gelesen; Ausgänge und beschreibbare Werte werden Eingang und Ausgang. Zeitpläne, Kalender und Trendlogs werden ausgelassen.
- Unter BACnet-Gerät wählen Sie die Schreibpriorität (16 niedrigste, Standard; 8 ist Handbedienung), was beim Programmstopp geschieht (letzten Wert halten oder Priorität freigeben) sowie Netzwerk und MAC eines Geräts hinter einem BACnet-Router.
- Werte bei Änderung (COV) unter BACnet-Gerät lässt das Gerät Gegenwartswert und Statusflags bei Änderung senden, statt dass die Runtime sie in jedem Zyklus liest (Runtime v0.56.0). Das Abonnement wird nach der halben Lebensdauer erneuert, alle Objekte werden trotzdem alle 10 Sekunden gelesen, und ein Objekt ohne Abonnement wird wie bisher gelesen (der Status meldet es). Statusflags hinzufügen ergibt einen BYTE-Punkt „…_Status“ je Objekt: Alarm %X0, Fehler %X1, übersteuert %X2, außer Betrieb %X3. Ein Objekt mit Fehler oder außer Betrieb macht das Gerät im Status rot.
- Netzwerk durchsuchen (Who-Is) oder Gerät abfragen (Who-Is) lässt die Runtime die Geräte von der SPS aus finden und Instanz, Name, Hersteller und Modell anzeigen; Übernehmen übernimmt Adresse und Instanz. Die Spalte Gerätekatalog zeigt, welches Katalog-Gerät geantwortet hat (Hersteller-ID und Modellname); bei einem generischen Gerät übernimmt Punkte übernehmen die Objektliste des Katalogs, und bei einem Katalog-Gerät meldet die Spalte, wenn das antwortende Gerät nicht das des Projekts ist.
- Die Runtime liest die Werte in jedem Zyklus (Standard 1 s) mit ReadPropertyMultiple und schreibt einen Ausgang mit WriteProperty, wenn sich sein Wert ändert. Benötigt Runtime v0.55.0 oder neuer.

## EtherNet/IP-Geräte

- Ein Adapter, ein Frequenzumrichter oder eine Ventilinsel mit EtherNet/IP wird mit Generisch → EtherNet/IP-Gerät (eigene Assemblies) hinzugefügt. Geben Sie die IP-Adresse ein (mit :Port, wenn der Adapter nicht 44818 verwendet).
- Geben Sie Instanz und Größe der Eingangs-, Ausgangs- und Konfigurations-Assembly aus dem Handbuch oder der EDS-Datei des Geräts ein. Die Eingangs-Assembly wird zur Zeile In (ARRAY OF BYTE ab %IB im Adressbereich), die Ausgangs-Assembly zur Zeile Out (ab %QB). Ausgangsgröße 0 ergibt eine reine Eingangsverbindung; die Instanz ist dann die Heartbeat-Instanz des Adapters.
- Der RPI gibt an, wie oft die Daten in beide Richtungen gesendet werden (Standard 10 ms). Die Verbindung gilt nach RPI × (4 << Multiplikator) ohne Daten als verloren, und die Runtime öffnet sie nach einer Sekunde erneut. Der Run/Idle-Header an den Ausgängen meldet RUN, während das Programm läuft, sonst IDLE.
- EDS-Datei importieren … liest die EDS-Datei des Herstellers und listet die I/O-Verbindungen (Exclusive Owner, Input Only, Listen Only …) mit Assemblies, Größen, Konfiguration und RPI. Übernehmen füllt die Einstellungen aus, mit dem Produkt der Datei als elektronischem Schlüssel (abschaltbar). Eine Verbindung, die die Runtime nicht öffnen kann (zum Beispiel nur Multicast), ist markiert. Nennt die Datei keine Größe (modulare Geräte), wird sie danach eingegeben. In den Gerätekatalog exportieren … schreibt Identität und Verbindung für procerion-devices.
- Elektronischer Schlüssel lässt den Adapter die Verbindung ablehnen, wenn Hersteller-ID, Gerätetyp, Produktcode oder Revision nicht stimmen.
- Netzwerk durchsuchen (ListIdentity) oder Adapter abfragen (ListIdentity) lässt die Runtime die Adapter von der SPS aus finden; Übernehmen übernimmt die Adresse, Schlüssel zusätzlich die Identität als elektronischen Schlüssel. Die Spalte Gerätekatalog zeigt, ob der Adapter, der geantwortet hat, das Katalog-Gerät des Projekts ist oder welches Katalog-Gerät er ist; Katalog-Gerät verwenden macht ein generisches Gerät dazu (Verbindung und Schlüssel aus dem Katalog, rückgängig machbar). Ein Adapter aus dem Katalog unter + Gerät … bringt die Verbindung des Katalogs mit.
- Die Runtime öffnet eine Klasse-1-Verbindung (Forward_Open) und tauscht die Daten über UDP 2222 aus. Eine Assembly kann höchstens 505 Byte haben. Benötigt Runtime v0.57.0 oder neuer.

## EtherCAT-Klemmen hinter einem EK1100

- Die EL-Klemmen hinter einem EK1100 sind eigene EtherCAT-Slaves. Fügen Sie sie als Module der EK1100-Station hinzu. Der Gerätekatalog hat ihre Identität und ihr Prozessabbild als rohe Bytes; die typisierten PDO-Einträge stammen aus der ESI-Datei des Herstellers, die Sie importieren (unten).
- Jeder PDO-Eintrag wird eine Zeile: ein Bit ein BOOL (%IX), ein Feld aus mehreren Bits ein BOOL je Bit, ein Wort auf einer ganzen Wortadresse %IW mit dem Typ aus der Datei (INT für Analogwerte). Jede Klemme beginnt beim nächsten Vielfachen ihres breitesten Worts, damit die Adressen ganz sind; der Treiber legt die Daten genauso ab.
- ESI-Datei importieren … an einem EtherCAT-Koppler liest die XML-Datei des Herstellers und listet ihre Geräte mit Ein- und Ausgangsbytes und ob der Katalog sie hat. Zu eigenen Geräten hinzufügen speichert die gewählten als eigene Geräte (unten), mit ihren PDO-Einträgen; Im Katalogordner speichern … schreibt sie als Gerätedateien an einen anderen Ort.
- Die Runtime prüft, dass die Klemmen in der Reihenfolge des Projekts stecken, mit gleichem Produktcode und gleicher Datenmenge, bevor die Linie in Betrieb geht. Ein EK1100 mit Klemmen muss vorerst allein an seiner EtherCAT-Linie sein, und sein Adressbereich muss bei einem Vielfachen von 8 beginnen. Benötigt Runtime v0.62.0 oder neuer (EtherCAT-Treiber 0.2.0).

## Eigene Geräte aus den Dateien der Hersteller

- Der Gerätekatalog, den Studio holt, enthält nur eigene Daten: was die Handbücher der Hersteller sagen und was die Geräte selbst melden. Was nur in der Beschreibungsdatei eines Herstellers steht, kommt aus der Datei, die Sie importieren; Studio speichert es als eigenes Gerät in Documents/Procerion/Devices (oder im Ordner aus PROCERION_DEVICES), über dem Katalog.
- PROFINET: Modulkatalog → GSDML-Datei importieren … liest die GSDML-Datei, die Sie vom Hersteller heruntergeladen haben. Wählen Sie den Zugangspunkt (Koppler und Firmware) und Zu eigenen Geräten hinzufügen. Ein WAGO 750-375 erhält dann Module, Submodule und Parameter; vorher wird er beim Scan erkannt, kann aber nicht geplant werden.
- EtherCAT: ESI-Datei importieren … an einem EtherCAT-Koppler, dann Zu eigenen Geräten hinzufügen (oben).
- Modulkatalog zeigt, wie viele eigene Geräte es gibt, Dateien, die nicht verwendet werden können, mit Grund, Ordner anzeigen und Erneut lesen. Ein eigenes Gerät ersetzt das Gerät des Katalogs mit demselben Artikel; löschen Sie seine Datei, um zurückzukehren.

## Import aus einer Elektroplanung

- Projekt → Elektroplanung importieren … holt E/A-Karten, Kanäle, Signalnamen und Funktionstexte einer Elektroplanung auf die ausgewählte SPS. Ein OpenECraft-Projekt (.oec) braucht das Paket OpenECraft und OpenECraft selbst auf diesem Computer; das Projekt wird nur gelesen.
- Legen Sie Zeichnung und SPS-Projekt in denselben Projektordner, zum Beispiel plc/ neben oder in den Ordner des OpenECraft-Projekts. Studio findet die Zeichnung dann selbst: im Ordner des Projekts, in dessen Unterordnern, im Ordner darüber und in den Ordnern daneben. Gibt es mehrere, wählen Sie aus. Andere Datei wählen … nimmt eine Datei von anderswo.
- Das Projekt merkt sich die Datei mit einem relativen Pfad, der ganze Ordner kann also verschoben oder geteilt werden. Solange Studio im Vordergrund ist, beobachtet es die Datei. Elektroplanung unter dem Gerät im Projektbaum zeigt «geändert», wenn Karten, Kanäle oder Texte anders sind als beim letzten Import. Klicken Sie auf die Zeile, um die Änderungen zu sehen.
- Sollen Änderungen von selbst übernommen werden, klicken Sie mit der rechten Maustaste auf die Zeile und wählen Änderungen beim Speichern der Planung übernehmen. Studio beobachtet die Zeichnung dann auch, während Sie im anderen Fenster arbeiten. Ist etwas zu entscheiden, etwa bei einem fehlenden Kanal, öffnet sich stattdessen das Importfenster. Klicken Sie auf die Zeile, um die letzte Übernahme zu sehen und rückgängig zu machen. Nur das Projekt ändert sich; das Hochladen auf die SPS bleibt immer ein eigener Schritt.
- OpenECraft lässt einen fremden Unterordner beim Speichern in Ruhe, nimmt ihn beim Kopieren oder Archivieren des Projekts aber nicht mit. Kopieren Sie den ganzen Ordner, wenn das SPS-Projekt dabei sein soll.
- Das Fenster zeigt die Änderungen, bevor etwas geändert wird: welches Modul jede Karte wird, neue Variablen mit Namen und Variablen, die mit ihrem Modul wandern. Wählen Sie das Modul selbst, wo Studio die Bestellnummer nicht kennt, entfernen Sie das Häkchen bei dem, was Sie nicht wollen, und wählen Sie die Liste für neue Variablen.
- Die Planung besitzt Karten, Kanäle und Funktionstexte; das Programm besitzt den Namen einer Variablen, sobald es sie gibt. Die Adressen berechnet Studio aus der Reihenfolge der Module; sie können von denen in der Zeichnung abweichen.
- Das Projekt merkt sich, was aus jedem Kanal wurde, daher zeigt der nächste Import derselben Planung nur die Änderungen. Fehlt eine Karte in der Planung, bleiben ihr Modul und ihre Variablen stehen, bis Sie etwas anderes sagen. Import rückgängig machen geht, solange das Fenster offen ist.

## Diagramme für die Elektroplanung

- Projekt → Diagramme für die Elektroplanung … schreibt die FBD- und Kontaktplan-Netzwerke und SFC-Diagramme als Seiten (SVG) in den Ordner diagrams neben der Projektdatei, bei jedem Speichern des Projekts. OpenECraft oder ein anderes Planungswerkzeug kann sie in seinem Zeichnungssatz zeigen. DIAGRAM-EXPORT in der Dokumentation beschreibt die Dateien.
- Jedes Diagramm hat eine ID, die beim Umbenennen, Verschieben oder Ändern des Netzwerks oder Programms bleibt. Eine Kopie erhält ihre eigene. ID kopieren gibt sie zum Einfügen in das andere Programm.
- Wählen Sie A3, A4 oder ANSI B. Ein Diagramm, das für eine Seite zu groß ist, wird zwischen den Bausteinen in Blätter geteilt, die aufeinander verweisen. Makroschritte erhalten eigene Blätter.
- Nur geänderte Diagramme werden neu geschrieben, so sieht das andere Programm, was neu ist.
- Studio 0.999.373 und älter kann ein Projekt nicht öffnen, sobald der Export eingeschaltet war.

## Geräte, die eingestellt statt programmiert werden

- Schutzrelais, Antriebe und Ähnliches können ihre Einstellungen im Projekt haben, wenn ein Paket dafür installiert ist. Geräteeinstellungen → Einstellungen aus Datei im Projektbaum liest die Herstellerdatei. WRITING-AN-EXTENSION beschreibt, wie ein solches Paket entsteht; das Repository enthält ein Beispiel mit einem erfundenen Relais.
- Die Seite zeigt die Einstellungen je Abschnitt mit Bereich, Einheit und Beschreibung. Durchsuchen Sie alle Einstellungen oder zeigen Sie nur die vom Standard abweichenden oder die mit Problemen. Logikgleichungen werden unter der Tabelle geschrieben. Die Erweiterung prüft sie eine halbe Sekunde nach der letzten Eingabe.
- Als Datei speichern … schreibt die Herstellerdatei, Datei erneut lesen … übernimmt die Werte einer Datei in dasselbe Gerät. Studio sendet nie Einstellungen an das Gerät; verwenden Sie dafür das Programm des Herstellers.
- Die Einstellungen werden im Projekt gespeichert und in Versionen verglichen. Sie sind auch ohne die Erweiterung lesbar.
- Eine Erweiterung kann auch Änderungen am Projekt vorschlagen, etwa Konstanten, die den Einstellungen eines Relais folgen. Vorgeschlagene Änderungen zeigt jede Änderung, bevor sie ausgeführt wird; die letzte Übernahme lässt sich rückgängig machen. Vorschläge ohne Rückfrage übernehmen gilt nur auf diesem Computer und überschreibt nie, was Sie seither geändert haben.

## Hinweise

- Ein Koppler oder Feldgerät wird mit Entfernen … neben dem Namen entfernt, oder mit einem Rechtsklick auf die Station in der Geräteansicht oder im Projektbaum. Studio fragt vorher. Entfernen rückgängig holt das letzte zurück; Variablen im Programm auf seinen Adressen bleiben stehen.
- Ein Koppler erhält einen eigenen Adressbereich, zum Beispiel ab Byte 1000, damit seine Adressen nicht mit den eigenen Modulen der SPS kollidieren. Eigenen Bereich ab Byte geben verschiebt einen älteren Koppler.
- Die Adressen gelten für Procerion Runtime. Ein OpenPLC-Gerät ordnet entfernte E/A mit E/A-Konfiguration (OpenPLC) zu.
- Siehe auch [[KNX_SETUP]] und [[WATCH]].
