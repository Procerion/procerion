---
title: Scope, Traces und Blackbox
category: studio
keys:
---
Das Scope zeichnet Variablen in jedem Zyklus auf der SPS auf, mit der eigenen Uhr der Runtime, und zeigt sie als Kurven mit Cursorn, Zoom und Analyse. Es benötigt die Procerion Runtime (v0.25.0 oder neuer).

## Aufzeichnen

- Öffnen Sie das Scope mit Debuggen → Oszilloskop oder mit Oszilloskop in Watch.
- Kanäle hinzufügen: im Feld über den Kanälen suchen, das alle Variablen des Programms findet, eine Variable aus Watch hierher ziehen, oder sie in Watch oder in einem Programm mit der rechten Maustaste anklicken und Zum Scope hinzufügen wählen. Bis zu 16 Kanäle: BOOL, Zahlen und TIME.
- Task, jeden n-ten Lauf und die Anzahl Samples wählen und Aufzeichnen drücken. Stopp beendet.
- Analoge Kanäle teilen eine Achse oder erhalten mit Eigene Skalen je eine. BOOL-Kanäle stehen als digitale Spuren darunter.
- Das Rad zoomt, Ziehen verschiebt, ein Doppelklick zeigt alles. Folgen hält die neuesten Sekunden im Bild. Die Zeitleiste unter dem Plot zeigt die ganze Aufzeichnung.
- Die Cursor A und B geben Zeit, Δt und Werte, und Zwischen A und B gibt Mittelwert, RMS, Min, Max und Frequenz.
- Abdocken legt das Scope in ein eigenes Fenster, zum Beispiel auf einem anderen Bildschirm.

## Trigger

- Normal gibt einen Ausschnitt bei jedem Trigger, Einzeln einen Ausschnitt und dann Stopp.
- Kanal, Flanke (steigend, fallend oder beide) und Pegel wählen; ein BOOL triggert auf seine Änderung. Davor ist der Anteil des Ausschnitts vor dem Trigger.
- Überschreitung statt Kanal triggert, wenn die aufgezeichnete Task ihren Zyklus überschreitet, sodass der Ausschnitt zeigt, was dazu führte (Procerion-Runtime v0.61.0).
- Auto gibt einen Ausschnitt auch, wenn so lange wie ein Ausschnitt nichts getriggert hat, sodass das Bild nie stillsteht; die Statuszeile sagt, wann ein Ausschnitt automatisch kam.
- Vor der Aufzeichnung ist der Pegel eine gestrichelte T-Linie im Plot: nach oben oder unten ziehen.

## Analyse

- Ansichten: über die Zeit, XY, FFT und Spektrogramm.
- Rechenkanal bildet einen Kanal aus anderen mit einem Ausdruck (zum Beispiel a - b, rms(x, 1) oder power(u, i)).
- Die Einstellungsschaltfläche auf der Kanalkarte (die Schieberegler neben ×) oder Rechtsklick auf den Kanalnamen: Frequenz und RMS über die Zeit, Leistung mit einem Stromkanal, THD über die Zeit, Flicker und Grenzen (oben und unten).
- In FFT: Leistung je Oberschwingung, Balken und Grenzen aus EN 50160 und IEC 61000.

## Eigene Ansichten

- Wählen Sie + Ansicht über der Werkzeugleiste für eine Ansicht Ihres Fachgebiets, eine Ihrer eigenen Vorlagen oder eine leere Ansicht. Kurven ist das gewöhnliche Oszilloskop.
- Diese Ansicht → Als Vorlage speichern … bewahrt eine Ansicht für andere Projekte auf, mit Fachgebiet und Symbol. Die Dateien liegen unter Meine Ansichtsvorlagen und lassen sich weitergeben; Ansichtsvorlage importieren … öffnet eine.
- + Bereich fügt einen Bereich hinzu. Am Namen ziehen teilt, stapelt oder verschiebt ihn; × entfernt ihn. Diese Ansicht benennt um, dupliziert und löscht.
- Das Paket Netzanalyse gibt Zeiger, symmetrische Komponenten, Unsymmetrie, Leistung und Oberschwingungen von drei Spannungen und Strömen. Die Kanäle wählen Sie unter Kanäle und Einstellungen; Studio schlägt sie nach Namen wie UL1 und IL1 vor.
- Leistung und Energie zeigt P, Q und S über der Zeit, das Leistungsdreieck und die bezogene und gelieferte Energie. Gezählt wird während der Aufzeichnung und nur für sie; ein dauerhaftes Register gehört ins SPS-Programm.
- In einem Netz ohne Neutralleiter (IT oder TT, 230 V zwischen den Phasen) stellen Sie Netz auf Ohne Neutralleiter und wählen die Spannungen zwischen den Phasen. Zwei Spannungen und zwei Ströme genügen; die Gesamtleistung stimmt, der Wert je Phase ist nur ein Anteil davon.
- Impedanz zeigt Z = U/I in der R/X-Ebene mit ihrem Verlauf und wählbaren Referenzzonen. Die Zonen dienen dem Vergleich und sind keine Einstellungen eines Schutzrelais.
- PID-Analyse (das Paket Regelungsanalyse) liest Totzeit, Anstieg, Überschwingen und Einschwingen aus einem Sprung des Sollwerts. Drücken Sie Als vorher behalten, ändern Sie die Einstellung und springen Sie erneut, um beide nebeneinander zu sehen. Regelgüte zeigt, wie gut der Sollwert im normalen Betrieb gehalten wird. Die Analyse schreibt nichts in die SPS.
- Das Paket Lüftungsanalyse hat Feuchte Luft (die Punkte des Geräts im Mollier- oder Wassergehaltsdiagramm, mit Taupunkt und Enthalpie) und Lüftungsgerät (Wärmerückgewinnung, SFP, Volumenstrom und Filter). ≈ kennzeichnet eine Feuchte, die nicht gemessen ist, sondern aus dem Punkt davor folgt.
- Nur Cursor A setzen zeigt einen Augenblick, A und B die Samples dazwischen.
- Kurven brauchen eine schnelle Task und einen schnellen Eingang: 1 ms gibt 20 Samples je 50-Hz-Periode. Mit einem Messmodul enthalten die Kanäle stattdessen Effektivwerte.
- + Ansicht → Ereignisse und Vergleich stellt Aufzeichnungen von Schutzgeräten (COMTRADE), gespeicherte und diese auf eine Zeitachse, ausgerichtet nach Uhren, Triggern, Kurvenformen oder von Hand, mit einer Liste aller Ereignisse. Im Oszilloskop öffnen macht Cursor, FFT und Netzanalyse für eine solche Aufzeichnung nutzbar.

## Messgeräte

- Die Schaltfläche **+ Instrument** neben dem Diagramm verbindet ein Messgerät, und seine Messwerte werden Kanäle neben denen der SPS. Die Geräte kommen mit der Erweiterung Messgeräte; sie enthält ein simuliertes zum Ausprobieren.
- **SCPI-Messgerät** ist für Multimeter, Netzgeräte, Leistungsanalysatoren und Logger am Netzwerk oder an einer seriellen Schnittstelle, und an USB und GPIB, wenn VISA installiert ist. Ohne andere Wahl wird gelesen, was das Gerät zu messen eingestellt ist; mit eigenen Fragen ist jede Zeile der Tabelle ein Kanal.
- **Modbus-Zähler** liest Energiezähler und andere Messgeräte über TCP oder RTU, mit einer Tabelle der Register oder einem bekannten Modell.
- Eine CSV-Datei eines Loggers wird mit Datei, Aufzeichnung öffnen geöffnet.
- Ohne Kanäle der SPS kann das Oszilloskop das Messgerät allein aufzeichnen, ohne Verbindung und ohne Übersetzung.
- Das schnellste von SPS und Messgeräten bestimmt die Abtastwerte. Die anderen behalten ihren letzten Wert bis zum nächsten.
- Unter Aufzeichnungsinformationen steht, wie weit die Zeiten von SPS und Messgerät auseinanderliegen können.
- Verliert das Messgerät den Kontakt, hat die Kurve eine Lücke, und Studio verbindet sich selbst wieder.
- Studio liest das Messgerät nur, es stellt nichts daran ein.

## Einregulierung und Prüfung

- **+ Ansicht → Fühler gegen Referenz** hält einen Fühler der Anlage gegen ein Referenzgerät. Die Referenz ist ein Kanal, oder Sie lesen sie am Gerät ab und tippen sie ein.
- Nehmen Sie einen Punkt bei niedrigen, mittleren und hohen Werten. Studio zeigt die Abweichung gegen Ihre Toleranz und berechnet die Korrektur: den Nullpunkt, oder Nullpunkt und Steigung, wenn die Punkte weit genug auseinander liegen. Kopieren Sie die ST-Zeile oder verwenden Sie die neue Skalierung, nicht beides.
- **+ Ansicht → Luftmenge je Ventil** enthält die Ventile einer Anlage mit ihrer Soll-Luftmenge. Fügen Sie sie einzeln hinzu oder aus einer Tabelle ein. Messen Sie die Luftmenge, oder den Druck und den k-Faktor des Ventils.
- Nach jeder Messung geht die Ansicht zum nächsten Ventil. Nächster Schritt sagt, welches Ventil wie weit zu schließen ist, und welche Drehzahl der Ventilator haben soll, wenn die Ventile die Luft wie geplant teilen. ▼ markiert das Ventil, das ganz offen bleibt.
- Eine Messung ist der Mittelwert der neuesten Sekunden während der Aufzeichnung. Warten Sie auf Stabil. In einer gestoppten oder aus einer Datei geöffneten Aufzeichnung setzen Sie die Cursoren A und B um den gewünschten Teil.
- **Einregulierungsbericht** erstellt eine PDF- oder HTML-Seite für den Kunden mit den Messgeräten, den Ergebnissen vorher und nachher und Platz für Unterschriften, dazu eine CSV-Datei mit jeder Messung. Die Messungen werden im Projekt gespeichert.

## Skalierung und Glättung

- Die Einstellungsschaltfläche auf der Kanalkarte → In eine Einheit skalieren: zwei Punkte (roh → angezeigt) und eine Einheit, zum Beispiel 0 → 0 ppm und 32760 → 2000 ppm. Werte, Cursor, Statistik, Rechenkanäle und der Triggerpegel erscheinen dann in der Einheit.
- Dasselbe Menü → Glätten: Median (entfernt kurze Spitzen und Einbrüche, Stufen bleiben scharf und zeitrichtig), Gleitender Mittelwert oder Tiefpass (läuft nach wie ein Filter in der SPS). Fenster oder Zeitkonstante in Sekunden. Die Rohkurve wird blass dahinter gezeigt.
- Das betrifft nur die Anzeige: Aufzeichnung, Trigger und Blackbox verwenden die Rohwerte, und gespeicherte Aufzeichnungen und Traces behalten die Rohwerte zusammen mit Skalierung und Glättung.
- In Ausdrücken gibt median(x, s) den mittleren Wert der letzten s Sekunden.

## Ereignisse und Notizen

- Die Marken im Plot zeigen Schreiben (W), Forcen (F), Freigeben (R), Überschreitungen (!), ein neues Programm (U), Alarme (A) und eigene Notizen (N). Ereignisse ({}) im Bereich rechts listet sie, mit Suche, Filter nach Typ und Sprüngen. Eine Variable, die immer wieder geschrieben wird, bekommt nur kurze Striche am oberen Rand und fehlt in der Liste; Wiederholte zeigt sie.
- Alarme kommen aus der Alarmkonfiguration (die Procerion Runtime v0.45.0 oder neuer markiert sie selbst), vom HMI-Gateway und aus der Visu-Vorschau.
- Rechtsklick im Plot → Hier eine Notiz hinzufügen… Mit einer Runtime ab v0.31.0 wird die Notiz auch in der Aufzeichnung auf der SPS gespeichert.
- Datei speichert und öffnet Aufzeichnungen (.pscope), exportiert CSV und hält eine Referenz zum Vergleich.

## Traces

Eine Scope-Einstellung kann mit der SPS im Projekt als Trace gespeichert werden: Kanäle, Task, Trigger und Ansicht, aber nicht die Samples.

- Objekt hinzufügen → Neuer Trace …, oder Datei → die Einstellung im Scope als Trace speichern. Die Traces stehen unter der SPS im Baum, unter Traces.
- Ein Klick auf einen Trace stellt das Scope so ein. Wenn die Einstellung geändert ist, bietet die Leiste oben In Trace speichern und Zurücksetzen.

## Blackbox

Die Blackbox ist eine Aufzeichnung, die immer auf der SPS läuft. Der Ausschnitt um einen Moment wird dort als Datei gespeichert und kann später abgeholt werden, auch wenn Studio nicht verbunden war. Sie benötigt die Procerion Runtime v0.27.0 oder neuer.

- Öffnen Sie sie mit Blackbox unter der SPS im Projektbaum, mit Blackbox öffnen … in der Alarmkonfiguration oder mit der Schaltfläche Blackbox in der Werkzeugleiste des Scopes (Gruppe Aufzeichnung). Der Bereich steht rechts unter den Kanälen.
- Kreuzen Sie Blackbox auf der SPS aufzeichnen an. Sie übernimmt Kanäle, Task und Trigger des Scopes; Kanäle und Auslöser des Scopes übernehmen holt sie erneut.
- Fenster und Davor geben die Länge des Ausschnitts in Samples und wie viel vor dem Moment liegt. Behalten ist, wie viele Aufzeichnungen die SPS aufbewahrt. Höchstens alle schont den Flash bei getriggerten Speicherungen und Alarmen.
- Sie speichert, wenn ihr Kanal triggert, mit Speichern, wenn der Watchdog das Programm stoppt, mit Speichern, wenn ein Alarm kommt (die Alarmkonfiguration mit Runtime v0.45.0, das HMI-Gateway auf der SPS ab v0.30.0), und wenn Sie Jetzt speichern drücken.
- Die Einstellung gehört zur SPS im Projekt und wird mit dem nächsten Hochladen gesendet.
- Die Liste zeigt die Aufzeichnungen auf der SPS mit Zeit und Grund. Öffnen zeigt eine im Scope mit dem Moment bei t = 0, und × löscht sie.

## Profiler

Debug → Profiler zeigt, was jede POU auf der SPS kostet (Procerion-Runtime v0.90.0 oder neuer).

- Schalten Sie Zeit jeder POU im Programm messen ein, dann bauen und hochladen. Jedes PROGRAM, FUNCTION_BLOCK, FUNCTION und METHOD wird gemessen; jeder Aufruf kostet zwei Ablesungen der Uhr, schalten Sie es also aus, wenn Sie fertig sind.
- Die Tabelle zeigt je POU ihre Eigenzeit im letzten Durchlauf einer Task (ohne die Aufrufe, die sie macht), die Zeit mit ihren Aufrufen, die Aufrufe in diesem Durchlauf, die Mittelwerte, den längsten Aufruf und alle Aufrufe. Anteil ist der Teil der POU an allen Eigenzeiten zusammen.
- Zählungen zurücksetzen setzt Aufrufe, Mittelwerte und längsten Aufruf auf 0. Tabelle kopieren gibt sie als Text für eine Tabellenkalkulation.
- Oszilloskop zeichnet die Zeit jedes Durchlaufs einer POU im Oszilloskop auf, neben den Signalen des Programms. Watch kann die Werte ebenfalls lesen: es sind die Variablen PROCERION_PROFILE.<POU>.<FELD>.

## Debugger

Debuggen → Debugger hält das Programm an einer Zeile an und lässt Sie es Zeile für Zeile durchgehen (Procerion-Runtime v0.91.0 oder neuer).

- Haken Sie Mit Debugging erstellen an, erstellen Sie und laden Sie hoch. Jede Zeile erhält eine Prüfung, das Programm wird also etwas langsamer; schalten Sie es vor der Inbetriebnahme aus.
- Klicken Sie in den Rand links im ST-Editor oder drücken Sie F9, um einen Haltepunkt zu setzen oder zu entfernen. Ein Haltepunkt auf einer Zeile ohne Anweisung (eine Deklaration, END_IF) nimmt die nächste Zeile mit einer Anweisung in derselben POU.
- Erreicht eine Task einen Haltepunkt, öffnet Studio die Zeile und markiert sie. Nur diese Task wartet; mit einem Thread pro Task laufen die anderen weiter.
- Fortsetzen (F5) läuft bis zum nächsten Haltepunkt. Prozedurschritt (F10) geht zur nächsten Zeile, Einzelschritt (F11) auch in einen aufgerufenen Baustein, eine Funktion oder Methode, Ausführen bis Rücksprung (Umschalt+F11) zur Zeile nach dem Aufruf.
- Die Aufrufliste zeigt die POUs von der Task bis zur Zeile; ein Klick öffnet eine.
- Solange das Programm steht, zeigen Watch und der Editor seine Werte dort, und ein Wert kann geschrieben (nicht geforct) werden. Die Ausgänge behalten ihre Werte, die E/A werden nicht ausgetauscht; ein Feldbuskoppler kann seine Ausgänge mit seinem eigenen Watchdog abschalten. Der Watchdog der Runtime lässt eine wartende Task in Ruhe.
- Ein Stopp, ein Hochladen oder Alle Haltepunkte entfernen lässt das Programm weiterlaufen.
- In einem FBD-, LD- oder SFC-Objekt haken Sie im Debugger-Fenster die Netzwerke oder Schritte an, an denen das Programm anhalten soll: ein FBD- oder LD-Netzwerk hält bei seiner ersten Anweisung, ein SFC-Schritt in jedem Zyklus, in dem er aktiv ist. Studio öffnet das Netzwerk, wenn das Programm dort anhält.
- Ein Haltepunkt kann eine Bedingung haben, etwa Zaehler > 10 AND NOT Fertig, und einen Trefferzähler: Er hält nur, wenn die Bedingung gilt, und nur jedes n-te Mal (Runtime v0.92.0 oder neuer). Ein Name ohne Pfad ist eine Variable der Instanz des Objekts, wenn das Objekt eine Instanz hat; sonst schreiben Sie den ganzen Pfad. Ein Haltepunkt mit Bedingung hat einen hohlen Punkt im Rand.

Siehe auch [[WATCH]] und [[HMI]].
