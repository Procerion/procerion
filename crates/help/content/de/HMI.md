---
title: Visualisierungen und HMI
category: studio
keys:
---
Eine Visualisierung ist ein Bedienpanel mit eigenem Design. Ein Projekt kann mehrere haben, zum Beispiel eines im Technikraum, eines am Empfang und eines pro Zone. Dasselbe Design läuft als natives Panel, im Browser und auf Android.

## Erstellen und zeichnen

- Einfügen → Neue Visualisierung … legt eine an. Sie erscheint unter Visualisierungen im Projektbaum, mit einer HMI-ID, die sich beim Umbenennen nicht ändert.
- Klicken Sie auf die Visualisierung, um den Visu Designer zu öffnen. Wählen Sie Komponenten aus der Palette, platzieren Sie sie auf der Fläche und stellen Sie die Eigenschaften der gewählten Komponente ein.
- Binden Sie Komponenten mit SPS-Variablen durchsuchen an Variablen. Die Liste stammt aus dem letzten Build; vor dem Build zeigt Studio die Pfade aus den Deklarationen.
- Alarm hinzufügen bindet einen Alarm an ein BOOL-Signal. Er wird angezeigt, solange das Signal an ist.
- Vorschau führt die Panels aus: mit Live-Daten, wenn Studio verbunden und etwas an eine Variable gebunden ist, sonst mit Beispieldaten. Mit Live-Daten zeigt sie stattdessen die Werte der verbundenen Runtime: erstellen, hochladen und verbinden (Online → Runtime-Verbindung …), dann liest die Vorschau die gebundenen Signale neben der Watch-Liste, ohne sie zu ändern, und zuerst, wenn die Runtime nicht alles auf einmal lesen kann. Befehle schreiben aus der Vorschau nur, wenn Befehle schreiben in die SPS eingeschaltet ist (siehe unten). Eine Vorlage zeigt ihre erste Instanz. Ein an eine einzelne Variable gebundener Trend zeichnet die Werte seit dem Verbinden der Vorschau oder des HMI (die letzte Minute). Ist Studio beim Einschalten von Live-Daten nicht verbunden, fragt es, ob es jetzt verbinden, die Verbindungseinstellungen öffnen oder warten soll.
- Eine Schaltfläche kann unter Actions → In SPS schreiben in die SPS schreiben: Setzen (TRUE), Rücksetzen (FALSE), Umschalten, Taster (TRUE solange gedrückt) oder Wert schreiben, wahlweise mit Bestätigung. Das HMI-Gateway schreibt nur mit --allow-writes (das einen Zugriffsschlüssel braucht), nur was das Design festlegt, und protokolliert jeden Befehl. In der Vorschau schreiben Befehle nur mit Live-Daten und eingeschaltetem Befehle schreiben in die SPS, einmal über die Runtime-Verbindung von Studio, und jedes Schreiben wird im Prüfprotokoll des Projekts festgehalten (.studio/audit/writes.jsonl).
- Eine Numeric-Komponente kann den Bediener ihre Variable setzen lassen (Bindings → Bedienereingabe), wahlweise zwischen einem Minimum und Maximum. Im HMI markiert ein Stift das; ein Klick auf den Wert fragt nach einem neuen, und das Gateway schreibt ihn nur als Zahl innerhalb der Grenzen.
- Eine Numeric-Komponente kann eine Einheit hinter dem Wert zeigen (Bindings → Einheit) und ihn nach Grenzen färben (Bindings → Grenzen): jenseits einer Warngrenze gelb, jenseits einer Alarmgrenze rot.
- Die Bedienereingabe kann einen Ziffernblock für Touch-Panels zeigen, ein Passwort oder eine PIN sein (Eingabe als ●●●●, nie angezeigt, veröffentlicht oder protokolliert) und nur bestimmte Zeichen erlauben, zum Beispiel 0123456789. Eine PIN wird in eine Ganzzahlvariable geschrieben, die das Programm prüft; führende Nullen gehen verloren. Das Feld Einheit hat eine Liste gängiger Einheiten wie °C.
- Jedes Design wählt, wie Zahlen angezeigt werden, 17.9 oder 17,9 (Dezimalzeichen im Register Visu); Bediener können Punkt oder Komma eingeben, und der Ziffernblock zeigt das Trennzeichen des Designs.
- Die Bedienereingabe kann benannte Optionen anbieten (Bindings → Bedienereingabe → Auswahl), etwa Auto = 0, Hand = 1, Aus = 2: die Komponente zeigt den Namen des aktuellen Werts, ein Klick zeigt eine Schaltfläche je Option, und nur deren Werte werden geschrieben.
- Jede Komponente kann nur angezeigt werden, solange ein Signal an ist (Bindings → Sichtbarkeit → Sichtbar wenn, ein BOOL), etwa ein Alarmsymbol; im Editor und mit Beispieldaten wird sie immer angezeigt. Gauge, Bar, Progress und Tank nehmen Grenzen wie Numeric: die Füllung wird bei einer Warnung gelb und bei einem Alarm rot.
- Ein an eine Zahl 0–100 gebundenes Ventil zeigt seine Stellung als Balken und Prozent. Ein Rohr mit Volle Geschwindigkeit bei (Bindings) bewegt sich je nach Wert schneller oder langsamer, bei diesem Wert mit voller Geschwindigkeit.
- Ein Rohr kann Bögen haben (Bindings → Verlauf → Bogen erstellen): ziehen Sie seine Punkte auf der Fläche oder setzen Sie sie in der Liste; der Fluss läuft den ganzen Verlauf entlang, bei positivem Wert vom ersten zum letzten Punkt.
- Ziehen Sie ein Ende des Rohrs an eine Pumpe, ein Ventil, einen Tank, Ventilator, eine Klappe, einen Motor oder ein anderes Rohr, dann rastet es in der Mitte einer Seite oder am Punkt des Rohrs ein (T-Stück). Das Rohr wächst oder verschiebt sich, damit der ganze Verlauf passt, auch wenn ein Punkt aus dem alten Rahmen gezogen wird.
- „Lüftungskanal“ zeichnet das Rohr als breiteren Kanal mit geraden Enden und Ecken.
- Ein angeschlossenes Rohr folgt: Verschieben oder vergrößern Sie Pumpe, Ventil, Tank, Ventilator, Klappe oder Motor, und die Rohrenden daran wandern mit (ein Rückgängig-Schritt); verschieben Sie ein ganzes Rohr, folgen die an seinen Punkten angeschlossenen T-Stücke. Ziehen Sie ein Ende weg, um es zu lösen.
- Ein Rohr ohne Bindung übernimmt den Fluss von der Pumpe oder dem Ventilator, an dem es angeschlossen ist: Läuft sie, fließt es von ihr weg, auch in weiter angeschlossene T-Stücke. „Flussrichtung umkehren“ dreht die Richtung eines Rohrs um.
- Rohre, die sich ohne Verbindung kreuzen, werden mit einer Brücke gezeichnet: Das Rohr weiter oben in Ebenen lässt eine Lücke im darunterliegenden. Enden, die sich treffen, sind eine Verbindung, keine Kreuzung.
- Eine Bedienereingabe mit Min und Max kann einen Schieberegler zeigen (Bindings → Bedienereingabe → Schieberegler, mit optionalem Schritt) neben dem Textfeld.
- Jede Komponente kann unter Properties → Stil ein eigenes Aussehen erhalten: Hintergrund, Rahmenfarbe und -breite, Eckenradius und Textfarbe, bei Schaltflächen auch Schaltflächenhintergrund und -text. Eine Farbe ohne Haken verwendet das Thema.
- Rohre und Energy flow zeigen die Flussrichtung nach dem Vorzeichen des gebundenen Werts (eine Zahl mit oder ohne Einheit, oder Ein/Aus). Im Editor markiert ein Pfeil die Richtung; in der Vorschau, mit Live-Daten und im HMI bewegt sich der Fluss. In Energy flow speisen PV, Batterie und Netz bei positivem Wert in den Knoten, und die Last bezieht daraus.
- Ein laufender Lüfter dreht seine Flügel, eine laufende Pumpe oder ein laufender Motor zeigt einen sich drehenden Punktring, und Alarmlampen in einer Statusliste blinken, in der Vorschau, mit Live-Daten und im HMI.
- Energy flow kann jeden Zweig einzeln binden (Bindings → Jeden Zweig einzeln binden): je eine Variable und Einheit für PV, Batterie, Netz und Last.
- Eine Statusliste kann ein Signal pro Lampe binden (Bindings → Lampen), meist ein BOOL, mit der Farbe, die sie im Ein-Zustand zeigt: Grün, Gelb oder Rot. Ein Statuswort wie Fault oder Trip setzt die Farbe selbst.

## Vorlagen für mehrere Zonen

- Schreiben Sie `{parameter}` in Signalpfade, Titel oder Zeilentexte, zum Beispiel `MAININSTANCE.{zone}.TEMP`. Die Visualisierung wird dann zur Vorlage.
- Instanzen … fügt eine Instanz pro Zone hinzu. Jede Instanz wird ein eigenes HMI mit eigenen Werten und eigener HMI-ID.

## An der SPS betreiben

- Erstellen Sie das Programm und wählen Sie Symboltabelle exportieren … in Watch. Exportieren Sie nach jeder Programmänderung erneut.
- Starten Sie procerion-hmi-gateway mit --project (die Projektdatei), --symbols (die Symboltabelle) und --endpoint (die Adresse der Runtime). Das Gateway liest die Runtime und verwaltet den Alarmzustand für alle Panels.
- Verbinden Sie das Panel mit Adresse und HMI-ID mit dem Gateway, zum Beispiel `procerion-visu ws://plc:8790/sone-2`.
- Das HMI-Gateway auf einer Procerion-SPS (Runtime v0.72.0 oder neuer, TLS am Steuerport) ist mit dem Zertifikat der Runtime verschlüsselt: Browser öffnen `https://plc:8790/sone-2`, ein natives Panel verwendet `procerion-visu wss://plc:8790/sone-2 --ca ca.pem` mit dem CA-Zertifikat der Runtime. Eine Erneuerung in der Karte Zertifikate gilt ab der nächsten Verbindung.

## Alarmkonfiguration

Objekt hinzufügen → Alarmkonfiguration … unter einer SPS ergibt die Alarme der SPS. Sie werden im SPS-Programm ausgewertet, nicht in der HMI: Studio schreibt sie beim Erstellen in das Programm, nach den Deklarationen und in derselben Zeile (die Zeilennummern des Programms bleiben), und sie laufen zu Beginn jedes Zyklus. Sie laufen im ersten Programm, das eine Task aufruft, oder in dem unter Programm gewählten.

- Jeder Alarm hat einen Namen, eine Meldung, einen Schweregrad (High, Medium, Low, Info), eine Bedingung und eine Einschaltverzögerung. Die Bedingung ist ein BOOL, der TRUE oder FALSE ist, ein Wert über oder unter einem Grenzwert (eine Zahl oder eine Variable) mit Hysterese, oder ein ST-Ausdruck im Gültigkeitsbereich des Programms, etwa Level > 80 AND Pump.Run.
- Das Programm erhält Alarm_<Name>_Active, Alarm_<Name>_Unacked, Alarm_<Name>_Ack und Alarm_<Name>_Count. Schreiben Sie TRUE in _Ack, um zu quittieren; das Programm setzt es zurück. Ein Alarm ohne Haken bei Quittieren ist nie unquittiert.
- Alarms_Active und Alarms_Unacked zählen sie, Alarms_Highest gibt den höchsten Schweregrad der aktiven (4 hoch … 1 Info, 0 keiner), und Alarms_AckAll quittiert alle Alarme.
- Online liest ihren Zustand aus der SPS; Quittieren und Alle quittieren schreiben aus Studio, im Prüfprotokoll.
- In einer HMI: Wählen Sie eine Alarmliste und setzen Sie unter Alarme den Haken bei Alarme aus der Alarmkonfiguration der SPS. Die Liste zeigt dann alle Alarme der Konfiguration, mit ihr abgeglichen, neben ihren eigenen Zeilen. Die SPS besitzt ihren Zustand: Die Liste zeigt, was das Programm sagt (aktiv, quittiert, gegangen, aber nicht quittiert), und Quittieren schreibt TRUE in das _Ack jedes Alarms. Dafür muss das HMI-Gateway schreiben dürfen (HMI auf der SPS: Schreiben; auf einem PC: --allow-writes); ein nur lesendes Gateway lässt sie unquittiert, und das Panel erhält eine Meldung mit dem Grund (auch wenn die SPS nicht erreicht wird oder das Schreiben ablehnt). In der Visu-Vorschau schalten Sie Befehle schreiben in die SPS mit Live-Daten ein.
- Meldungen je Sprache: Fügen Sie in der Alarmkonfiguration mit + Sprache Sprachen hinzu und schreiben Sie die Meldung in jede Spalte. Eine HMI zeigt die Meldung ihrer eigenen Sprache, sonst die Meldung selbst: die Webseite die Sprache des Browsers (oder ?lang=de in der Adresse), procerion-visu --language de (oder PROCERION_LANGUAGE), die Visu-Vorschau die Sprache von Studio. Texte exportieren… und Texte importieren… bringen die Meldungen als CSV (Name;Message;de;fr …) zu einem Übersetzer und zurück.
- Alarmhistorie auf der SPS: Die Procerion-Runtime (v0.43.0 oder neuer) führt, was mit den Alarmen der Alarmkonfiguration geschieht (gekommen, gegangen, quittiert), in einer Datei auf der SPS, auch wenn niemand verbunden ist; die letzten 1000 Ereignisse bleiben erhalten. Historie auf der SPS in der Alarmkonfiguration zeigt sie mit den neuesten zuerst, mit Filter und CSV exportieren…. Ein Alarm, der sehr oft kommt und geht, gibt höchstens 120 Ereignisse pro Minute; der Rest wird in einem Ereignis «Ausgelassen» gezählt.
- Löschen und exportieren: Exportieren CSV… in Historie auf der SPS speichert alles, was die SPS führt (es wartet, bis alles gelesen ist). Auf der SPS löschen… löscht die Historie dort nach einer Bestätigung (Procerion-Runtime v0.44.0 oder neuer); ein Ereignis sagt, wer sie wann gelöscht hat, und die jetzt aktiven Alarme bleiben darin. Das HMI-Gateway kann nicht löschen.
- Marken in den Aufzeichnungen: Ab Procerion-Runtime v0.45.0 markiert die Runtime die Alarme der Alarmkonfiguration selbst im Scope und in der Blackbox, und ein kommender Alarm speichert die Blackbox, wenn «Speichern, wenn ein Alarm kommt» gewählt ist, auch ohne HMI. Gateway und Vorschau markieren dann nur die eigenen Alarme des HMI. Siehe [[SCOPE]].
- Historie in der HMI: Eine Alarmliste mit den Alarmen der SPS erhält auf der Webseite und in procerion-visu die Schaltfläche History neben Acknowledge (über procerion-hmi-gateway 0.999.199 oder neuer). Sie zeigt die Historie der eigenen Alarme der Liste, neueste zuerst, mit Datum und Uhrzeit in der Zeit des Panels, und neue Ereignisse kommen von selbst; drücken Sie History erneut für die aktuellen Alarme. Die Meldung erscheint in der Sprache des Panels. Die Visu-Vorschau in Studio hat dieselbe Schaltfläche bei eingeschalteten Live-Daten, wenn die verbundene Runtime eine Historie führt.

## Bedieneranmeldung

Kreuzen Sie Bediener melden sich zum Schreiben an unter Bedieneranmeldung im Register Visu des Menübands (das Schloss) an, damit nur angemeldete Bediener an den Panels schreiben und quittieren. Sie melden sich mit Log in am Panel (Webseite und procerion-visu) als Benutzer der Runtime an (Benutzer und Rollen) und erhalten dessen Rolle.

- Die dort gewählte Rolle gilt für jedes Schreiben; eine Schaltfläche, ein Wert oder eine Zeile einer Parameterliste kann unter Rolle eine eigene haben, zum Beispiel Ingenieur für ein Rücksetzen.
- Abmelden nach: der Bediener wird nach dieser Zeit ohne Schreiben oder Quittieren abgemeldet (0: bis Log out).
- Das Gateway prüft jedes Schreiben und schreibt in das Journal, wer es war; fünf falsche Anmeldungen lassen das Panel 30 s warten.
- Wer sieht welche Seite: Eine Seite kann für eine Rolle sein, zum Beispiel eine Serviceseite für Ingenieure. Das Gateway sendet ihre Werte nur an Panels, die mit dieser Rolle oder höher angemeldet sind; bis dahin zeigt das Panel statt der Seite ein Schloss.
- Bediener dürfen sich mit einer PIN anmelden: Das Panel bietet ein Tastenfeld. Ein Administrator gibt jedem Benutzer unter Benutzer und Rollen eine PIN mit 4 bis 8 Ziffern (Runtime v0.76.0 oder neuer); zwei Benutzer können nicht dieselbe haben.
- Eine Berührung des Panels hält die Anmeldung aktiv, sodass ein Bediener, der nur schaut, nicht abgemeldet wird.
- In der Vorschau zeigt Vorschau als die Seiten und lässt die Schreibvorgänge zu, die eine Anmeldung mit dieser Rolle hätte.
- Braucht procerion-hmi-gateway 0.999.273 und auf der SPS Procerion Runtime v0.75.0 oder neuer. Seitenrollen, PIN-Codes und Aktivität brauchen 0.999.274 und v0.76.0. Das Zugriffstoken wird weiterhin gebraucht.

## OPC UA auf der SPS

Andere Systeme (SCADA, Gebäudeleittechnik, UaExpert) können das SPS-Programm über OPC UA lesen. Aktivieren Sie OPC-UA-Server auf der SPS ausführen in der Karte OPC UA auf der SPS unter Runtime-Verbindung und laden Sie hoch; die Procerion-Runtime (v0.73.0 oder neuer, TLS am Steuerport) startet den Server neben sich.

- Clients verbinden sich mit `opc.tcp://plc:4840` über Basic256Sha256 (signieren und verschlüsseln). Die Variablen des Programms liegen im Ordner PLC, ein Ordner pro Teil des Pfads.
- Ein neuer Client wird abgelehnt, bis ein Administrator sein Zertifikat in der Karte Zertifikate vertraut, wo es bei den abgelehnten steht.
- Clients melden sich mit Benutzername und Passwort eines Runtime-Benutzers an (Benutzer und Rollen) und erhalten dessen Rolle. Schreiben erfordert Clients dürfen in das Programm schreiben, die Rolle Bediener oder höher und eine Variable, die die Symbolkonfiguration zum Schreiben freigibt (alle ohne Symbolkonfiguration). Die Runtime protokolliert jeden Schreibvorgang.
- Clients ohne Benutzernamen dürfen nur lesen, wenn das aktiviert ist. Der Endpunkt ohne Verschlüsselung ist nur für ein geschlossenes Netz: Dort nimmt der Server nur anonyme Leser an.

## Der Lebensrand

Der Rand um das HMI zeigt, dass das SPS-Programm wirklich läuft. Er atmet grün, solange die Runtime über das Gateway neue Zyklen meldet. Steht er still und grau, sind die Werte nicht verlässlich. Das ist der Fall, wenn das Programm gestoppt ist, die Verbindung unterbrochen ist, das Gateway hängt oder die Runtime fehlt. Den Grund zeigen die Statuszeile von procerion-visu und der Tooltip am Rand im Browser. Erfordert Gateway 0.999.248 und Procerion Runtime v0.64.0 oder neuer. Bei reduzierter Bewegung (Browsereinstellung oder `PROCERION_REDUCED_MOTION=1` für procerion-visu) bleibt der Rand gleichmäßig grün, statt zu atmen.

## Hinweise

- **Symbol Configuration** (Objekt hinzufügen → Symbolkonfiguration … unter einer Procerion-SPS) begrenzt, was das HMI-Gateway auf der SPS lesen und schreiben darf: nur die aufgeführten Variablen, und schreiben nur die mit «Lesen und schreiben» markierten. Studio selbst ist nicht begrenzt. Was MQTT veröffentlicht, muss ebenfalls dort stehen (Studio 0.999.278, Runtime v0.77.0). «Signale der HMI hinzufügen» führt auf, was die HMI auf der SPS verwendet; der Build stoppt, wenn ein Signal fehlt. Procerion-Runtime v0.42.0 oder neuer. Zugriffspfade, die das Programm mit `VAR_ACCESS` deklariert, kommen bei jedem Build hinzu (`READ_WRITE` erlaubt Schreiben).
- Design als JSON exportieren … und Web-Vorschau exportieren … stehen im Menü Datei des Designers.
- Siehe auch [[WATCH]] und [[GETTING_STARTED]].
