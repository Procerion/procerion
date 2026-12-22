---
title: Datenquellen
category: studio
keys: UTC_SECONDS, FB_TIME_SERIES
---
Mit Datenquellen holt die SPS Werte von Webdiensten: Strompreise, Wettervorhersagen, Sollwerte aus einem Gebäudesystem. Die SPS ruft jede Adresse mit HTTP GET ab, liest die Antwort als JSON und schreibt die gewählten Werte in Programmvariablen. Dafür ist die Procerion Runtime (v0.65.0 oder neuer) nötig.

## Einrichten

- Objekt hinzufügen → Data Sources … an einer SPS. Die Datenquellen erscheinen im Projektbaum unter der SPS.
- Geben Sie jeder Quelle einen Namen, die Adresse (http:// oder https://) und wie oft sie abgerufen wird (10 s bis 24 h).
- Unter Werte wählen Sie jeden Wert mit einem JSON-Zeiger: `/price` ist das Feld price, `/data/0/value` das Feld value des ersten Elements des Arrays data. Ein leerer Zeiger nimmt die ganze Antwort.
- Wählen Sie die Zielvariable nach einem Erstellen mit «…» oder schreiben Sie ihren Namen. Ein Name ohne Punkt ist eine Variable des Programms; `GVL.Price` ist eine globale Variable.
- Mit Elemente über 0 füllt ein Array der Antwort eine Array-Variable: Element i geht an Index Erstes + i, Feld wählt einen Wert in jedem Element, und Länge nach erhält die Anzahl der Elemente der Antwort. Fehlende Elemente werden 0.

## Datum und Variablen in der Adresse

Ab Runtime v0.93.0 füllt die SPS bei jedem Abruf Platzhalter in der Adresse aus, nur im Pfad und in der Abfrage:

- `{date:YYYY-MM-DD}`: das heutige Datum. `YYYY`, `YY`, `MM`, `DD`, `hh`, `mm` und `ss` werden ersetzt, andere Zeichen bleiben. `{date+1:…}` ist morgen, `{date-1:…}` gestern.
- `{Zone}`: der Wert einer Variablen des Programms (ein Name ohne Punkt gehört dem Programm), kurz vor dem Abruf gelesen.
- `{secret:Key}`: ein Geheimnis auf der SPS, für einen Dienst, der seinen Schlüssel in der Abfrage will.
- Zeitzone: die eigene Uhr der SPS oder eine für die Quelle gewählte Zone (die SPS läuft oft in UTC).
- Tage: eine Quelle kann dieselbe Adresse für mehrere Tage nacheinander abrufen. Jedes `{date…}` rückt pro Tag einen Tag weiter, und die Arrays der Antworten werden zu einem zusammengefügt (Zusammenfügen bei wählt das Array; leer ist die ganze Antwort). Ein späterer Tag, den der Server noch nicht hat (HTTP 404), wird ausgelassen; Länge nach sagt, wie viele Elemente kamen.

Strompreise für heute und morgen von hvakosterstrommen.no (Norwegen), ein Element pro Stunde:

```
https://www.hvakosterstrommen.no/api/v1/prices/{date:YYYY/MM-DD}_{PriceArea}.json
```

mit Tage 2, Zeitzone Mitteleuropa und `PriceArea : STRING := 'NO3';` im Programm. «Preisreihe hinzufügen …» mit leerem Array und den Feldern `/time_start`, `/time_end` und `/NOK_per_kWh` füllt einen `FB_PRICE_SERIES` (siehe Preisreihen).

## Im Programm

Für jede Quelle deklariert Studio drei Variablen im Programm (dem ersten, das eine Task aufruft, oder dem gewählten):

- `Data_<Name>_Status : INT`: 0 OK, 1 wartet auf den ersten Abruf, −1 keine Verbindung, −2 der Server antwortete mit einem Fehler, −3 die Antwort war zu groß, −4 kein JSON, −5 ein Wert fehlte oder passte nicht, −6 ein Geheimnis fehlt auf der SPS, −7 eine Variable konnte nicht geschrieben werden.
- `Data_<Name>_Age : DINT`: Sekunden seit dem letzten erfolgreichen Abruf, −1 davor. Damit kann das Programm auf einen sicheren Wert zurückfallen, wenn die Daten alt werden.
- `Data_<Name>_Fetch : BOOL`: auf TRUE setzen, um jetzt abzurufen; die Runtime setzt sie auf FALSE zurück.

Ein fehlgeschlagener Abruf behält die alten Werte. Die Runtime ruft in einem eigenen Thread ab, nie in einem Zyklus, sodass ein langsamer Server das Programm nie verzögert.

```
IF Data_Prices_Status <> 0 OR Data_Prices_Age > 7200 THEN
    Price := 1.0; (* kein frischer Preis: teure Stunde annehmen *)
END_IF
```

## MQTT-Broker

Mit Runtime v0.66.0 oder neuer kann die SPS auch Werte von einem MQTT-Broker (MQTT 3.1.1) übernehmen, zum Beispiel von Sensoren, einem anderen System oder einem Server für Hausautomation.

- Unter MQTT-Broker fügen Sie einen Broker mit seiner Adresse hinzu: `mqtt://broker:1883`, oder `mqtts://broker:8883` mit TLS. Benutzername und der Name eines Geheimnisses für das Passwort sind optional; das Passwort wird als Geheimnis auf der SPS gespeichert, nie im Projekt.
- Fügen Sie die zu abonnierenden Topics hinzu. `+` steht für eine Ebene des Topics und `#` (zuletzt) für den Rest: `anlage/+/temperatur`, `anlage/#`. Mit QoS 1 sendet der Broker jede Nachricht, bis die SPS sie genommen hat.
- Jedes Topic hat seine Werte, gewählt mit JSON-Zeigern wie oben. Eine Nachricht, die kein JSON ist, wird als Text genommen: mit leerem Zeiger füllt sie einen STRING, oder eine als Text geschriebene Zahl oder TRUE/FALSE.
- Die SPS bleibt verbunden, abonniert nach jeder neuen Verbindung erneut und versucht es nach 1 s wieder, dann nach bis zu 30 s, wenn der Broker weg ist.

Für jeden Broker deklariert Studio `Mqtt_<Name>_Status : INT` (0 verbunden und abonniert, −1 keine Verbindung, −8 der Broker hat die Verbindung oder ein Topic abgelehnt, die anderen Codes wie bei Webquellen) und `Mqtt_<Name>_Age : DINT` (Sekunden seit der letzten Nachricht, −1 davor). «Alter in» bei einem Topic gibt einem eigenen DINT die Sekunden seit der letzten Nachricht dieses Topics. Die Werte der letzten guten Nachricht bleiben erhalten, wenn die Verbindung verloren geht.

### Veröffentlichen

Mit Runtime v0.67.0 oder neuer kann ein Broker auch Programmvariablen veröffentlichen. Unter Veröffentlichen geben Sie jeder ein Topic ohne Platzhalter und die Variable. Die SPS veröffentlicht den Wert als Text (eine Zahl, `true`/`false` oder den STRING selbst), wenn er sich ändert, höchstens einmal pro «Höchstens alle», und erneut nach «Erneut alle», wenn das nicht 0 ist. Nach jeder neuen Verbindung wird jeder Wert einmal veröffentlicht. «Behalten (retain)» lässt den Broker den letzten Wert für spätere Abonnenten behalten. Ein Status-Topic erhält `online` (gespeichert), solange die SPS verbunden ist, und der Broker setzt `offline`, wenn die Verbindung verloren geht. Ein Broker kann auch nur veröffentlichen, ohne Topics zu abonnieren. Hat die SPS eine Symbolkonfiguration, darf MQTT nur Variablen veröffentlichen, die dort stehen (Lesen genügt): Der Build stoppt, bis sie dort stehen («Hinzufügen, was MQTT veröffentlicht»), und Runtime v0.77.0 oder neuer lehnt ein Paket ab, das andere veröffentlicht.

## Home Assistant

**Objekt hinzufügen → Erweiterung auf der SPS … → Home Assistant** richtet Home Assistant in einem
eigenen Fenster ein (die Baumzeile «Home Assistant» unter der SPS öffnet es wieder). Setzen Sie die
Adresse auf den MQTT-Broker, den Home Assistant nutzt (oft das Mosquitto-Add-on). Was Sie im Fenster
ändern, kommt sofort ins Projekt; die Entitäten erscheinen nach dem nächsten Hochladen von selbst unter
der MQTT-Integration, als ein Gerät. **Home Assistant von dieser SPS entfernen …** im Fenster nimmt es
aus dem Projekt.

**Im Netzwerk suchen** (und eine neue Einrichtung von selbst) fragt das lokale Netzwerk per
Multicast-DNS, so wie ein Drucker gefunden wird: einen Broker, der sich selbst meldet, und Home
Assistant, dessen Rechner angeboten wird, wenn dort ein Broker auf Port 1883 antwortet (das
Mosquitto-Add-on meldet sich nicht selbst). **Verwenden** übernimmt die IP-Adresse, da die SPS
`.local`-Namen nicht immer findet; geben Sie diesem Rechner im Router eine feste Adresse. Die Suche
geht nicht über Router.

Klicken Sie im ST-Editor, im Symbolbereich oder in Watch mit der rechten Maustaste auf eine Variable
und wählen Sie **In Home Assistant zeigen**: Das Fenster öffnet sich mit der Variablen als neuer
Entität (benannt nach ihrem Kommentar) oder zeigt die Entität, die sie schon hat.

- **+ Aus dem Programm …** schlägt nach einem Build für jede eigene und globale Variable eine
  Entität vor; **Alle hinzufügen** übernimmt alle. Der Kommentar gibt Namen und Einheit:
  `Temp : REAL; (* Wohnzimmer [°C] *)` wird der Sensor «Wohnzimmer» in °C mit der Klasse
  temperature.
- **Art**: Sensor und Binärsensor zeigen nur an; Schalter, Zahl, Auswahl und Taste können aus Home
  Assistant gesetzt werden. Eine Taste schreibt TRUE; das Programm setzt sie auf FALSE zurück.
- **+ Thermostat** ist ein Raum: seine Temperatur, der Sollwert, den Home Assistant setzt (innerhalb
  min–max), und optional Heizung und Ein/Aus.
- Was Home Assistant setzt, wird gegen Typ und Grenzen geprüft, bevor das Programm es bekommt; jeder
  Befehl ist eine Zeile im Log der SPS.
- Das Status-Topic ist die Verfügbarkeit des Geräts: Ist die SPS weg, zeigen die Entitäten
  *nicht verfügbar*.
- Mit einer Symbolkonfiguration muss lesbar sein, was Home Assistant zeigt, und schreibbar, was es
  setzt.
- Home Assistant ist eine Erweiterung, die auf der SPS neben der Runtime läuft (Runtime v0.79.0
  oder neuer). Studio installiert sie beim Hochladen auf der SPS, beim ersten Mal und wenn ihr
  Paket neuer ist.

## Apple Home

**Objekt hinzufügen → Erweiterung auf der SPS … → Apple Home** macht die SPS zu einer HomeKit-Bridge,
eingerichtet in einem eigenen Fenster (die Baumzeile unter der SPS öffnet es wieder). Nach dem
nächsten Hochladen findet die Home-App auf einem iPhone, iPad oder Mac im selben Netz die Bridge
selbst: **+ → Gerät hinzufügen → Weitere Optionen …**, die Bridge wählen und den
**Einrichtungscode** aus dem Fenster eingeben. Die Home-App meldet, dass das Gerät nicht
zertifiziert ist (die Bridge gehört nicht zu Apples MFi-Programm); trotzdem hinzufügen.

- **Art**: Schalter, Steckdose, Licht (mit Helligkeit) oder Ventilator werden von der Home-App
  gesetzt; Temperatur-, Feuchte-, Licht-, Kontakt-, Bewegungs- und Lecksensoren zeigen nur.
  **+ Thermostat** ist ein Raum: seine Temperatur, der Sollwert, den die Home-App setzt (im
  Bereich), und optional Heizen und Ein/Aus. Eine Beschattung hat ihre Position und die gewünschte
  Position.
- **+ Aus dem Programm …** und **In Apple Home zeigen** an einer Variablen funktionieren wie bei
  Home Assistant: Ein BOOL wird ein Schalter, eine Zahl ein Sensor, dessen Art die Einheit im
  Kommentar bestimmt (`[°C]`, `[%]`, `[lx]`).
- Was die Home-App setzt, wird vor dem Programm gegen Typ und Bereich geprüft. Die **ID** benennt
  das Gerät in der Home-App; behalten Sie sie, sonst erscheint das Gerät als neues.
- **Neuer Code** gibt einen neuen Einrichtungscode zum erneuten Koppeln; eine gekoppelte Home-App
  funktioniert weiter. **Alle Kopplungen vergessen …** lässt die SPS beim nächsten Hochladen jede
  Home-App vergessen.
- Die Bridge lauscht auf Port 51826 (TCP) und meldet sich per Multicast-DNS (UDP 5353); eine
  Firewall auf der SPS muss beides durchlassen. Sie reicht nicht über Router hinaus.
- Mit einer Symbolkonfiguration muss lesbar sein, was die Home-App zeigt, und schreibbar, was sie
  setzt.
- Apple Home ist eine Erweiterung, die auf der SPS neben der Runtime läuft (Runtime v0.79.0 oder
  neuer).

## Ladestationen (OCPP)

**Objekt hinzufügen → Erweiterung auf der SPS … → OCPP-Zentralsystem** macht die SPS zu einem
OCPP-1.6-Zentralsystem für Ladestationen, eingerichtet in einem eigenen Fenster. Jede Ladestation
hat eine **Kennung** (die Ladepunkt-ID, mit der sie sich meldet) und Variablen im Programm: was das
Programm setzt (die **Stromgrenze** in A, **Start** und **Stopp** als steigende Flanken) und was die
Ladestation liefert (verbunden, Status, Fahrzeug angeschlossen, lädt, Leistung, Zähler, Sitzung,
Strom, Spannung, Transaktion, Ausweis, Fehlercode, ob die Grenze angenommen wurde).
**Standardnamen** benennt sie `Ev1_LimitA`, `Ev1_Status` …, und **Deklarationen kopieren** gibt sie
als ST zum Einfügen ins Programm.

- In den OCPP-Einstellungen der Ladestation (bei einer Vestel EVC04 in ihrer Webkonfiguration) ist
  die Adresse des Zentralsystems `ws://<IP-Adresse der SPS>:8887/ocpp` und die Ladepunkt-ID die aus
  der Einrichtung; manche Ladestationen wollen die Kennung am Ende der Adresse.
- Die Grenze geht als Ladeprofil in Ampere an die Ladestation, wenn sie sich ändert und nach jeder
  Verbindung; unter 6 A ist sie 0, eine Pause. **Status** ist 0 frei, 1 vorbereitend, 2 lädt,
  3 von der Ladestation pausiert, 4 vom Fahrzeug pausiert, 5 beendend, 7 nicht verfügbar, 8 Fehler,
  und −1, wenn die Ladestation nicht verbunden ist.
- **Wer darf laden**: jede Karte und App oder nur die Ausweise der Liste; ein Start aus dem
  Programm darf immer.
- Ein Passwort (OCPP-Sicherheitsprofil 1) ist ein Geheimnis auf der SPS: Geben Sie seinen Namen in
  der Einrichtung an und speichern Sie es unter **Geheimnisse auf der SPS**; dasselbe Passwort kommt
  in die Ladestation. Ohne Passwort kann sich jeder im Netz, der die Kennung einer Ladestation
  kennt, als sie ausgeben.
- Das Zentralsystem lauscht auf Port 8887 (TCP) ohne TLS; halten Sie die Ladestationen in einem
  eigenen Netz. Mit einer Symbolkonfiguration müssen Grenze, Start und Stopp lesbar und der Rest
  schreibbar sein.
- OCPP ist eine Erweiterung, die auf der SPS neben der Runtime läuft (Runtime v0.79.0 oder neuer).
  Die Aufteilung der Leistung zwischen mehreren Ladestationen und dem Haus geschieht im Programm,
  zum Beispiel mit `FB_EV_POWER_ALLOCATION` aus der Bibliothek Energy EV.

## Reihen: Vorhersagen, Messungen und Preise

Mit Runtime v0.68.0 oder neuer wird eine Zeit in der Antwort, etwa `2026-12-09T13:00:00+01:00` oder `2026-12-09T12:00:00Z`, zu Sekunden seit 1970-01-01 in UTC, wenn die Variable ein Ganzzahltyp ist (LINT oder DINT); eine Unix-Zeit hat diese Form bereits. `UTC_SECONDS()` gibt die Uhr der SPS in derselben Form als LINT. Eine Zeit ohne Versatz gilt als UTC. Mit Runtime v0.94.0 oder neuer ist null in einem REAL oder LREAL, oder ein Feld, das in einem Array-Element für ein REAL oder LREAL fehlt, NaN: kein Wert. Bei anderen Typen bricht es den Abruf ab, wie bisher.

«Reihe hinzufügen …» unter den Werten einer Webquelle oder eines MQTT-Themas füllt einen Baustein aus einem Array der Antwort:

- **Zeitreihe**: `FB_TIME_SERIES` aus der Bibliothek Data Series, bis zu 192 Punkte mit Zeit und Wert, für Wetter, Pollen, Meeresspiegel und andere Vorhersagen oder Messungen. Zeiten und Werte kommen aus einem Array von Objekten (dasselbe Array zweimal mit je einem Feld, wie `/properties/timeseries` von MET Norwegen mit `/time` und `/data/instant/details/air_temperature`) oder aus zwei parallelen Arrays (`/hourly/time` und `/hourly/temperature_2m` von Open-Meteo, Felder leer). Der Baustein gibt `Value` jetzt und `ValueAhead` bei Now + Ahead (gehalten oder mit Interpolate linear), sowie `Minimum`, `Maximum`, `Mean` und `Sum` über Window ab jetzt. Punkte ohne Wert werden ausgelassen (`HasValue`, `Samples`).
- **Preisperioden**: `FB_PRICE_SERIES` aus der Bibliothek Energy Prices, bis zu 192 Perioden mit Beginn, Ende und Preis, und `FB_PRICE_OPTIMIZER` zum Laden in den günstigsten Perioden vor einer Frist.

Beide Bausteine prüfen jede neue Reihe und behalten die zuletzt genehmigte, wenn eine neue falsch ist; `Valid` ist nur TRUE, solange die Reihe Now abdeckt, sodass eine alte Vorhersage nie als neue gilt.

```
Now := UTC_SECONDS();
Temperature(Now := Now, Interpolate := TRUE, Window := T#12h);
Frost := Temperature.Samples > 0 AND Temperature.Minimum < 0.0;
Prices(Now := Now);
Charging(Series := Prices, Now := Now, EnergyNeeded := 20.0, Power := 11.0, ChargeBelow := 0.0);
```

### Fertige Beispiele

«Aus einem Beispiel …» neben «+ Source» legt die ganze Quelle an, fügt die Bibliothek hinzu und deklariert und ruft die Bausteine im oben gewählten Programm auf (mit eigenen Namen, wenn die Namen vergeben sind):

| Beispiel | Bausteine | Dienst |
| --- | --- | --- |
| Wettervorhersage (MET Norwegen) | WeatherTemperature, WeatherWind, WeatherPressure, WeatherRain | api.met.no, neun Tage, für Latitude und Longitude |
| Wettervorhersage (Open-Meteo) | dieselben | api.open-meteo.com, drei Tage |
| Pollenvorhersage (Open-Meteo, Europa) | PollenBirch, PollenGrass, PollenAlder, PollenMugwort | air-quality-api.open-meteo.com |
| Meeresspiegel und Gezeiten (Open-Meteo) | SeaLevel | marine-api.open-meteo.com; Modellwerte, nicht für die Navigation |
| Strompreise (hvakosterstrommen.no) | Prices | zwei Tage, für PriceArea |

Prüfen Sie die Bedingungen jedes Dienstes. MET Norwegen möchte wissen, wer fragt: die Runtime sendet den User-Agent procerion-runtime mit ihrer Version, und das Beispiel ruft alle 30 Minuten ab. Open-Meteo ist für nicht-kommerzielle Nutzung kostenlos. Die amtlichen norwegischen Gezeitentafeln (Kartverket) kommen als XML, das Datenquellen nicht lesen.

Die Vorlage **E-Auto laden mit Strompreisen** verbindet Preise mit einem Ladeplan und einer OCPP-Wallbox (siehe `templates/15-ev-charging/README.md`).

## Geheimnisse

- Ein API-Schlüssel steht nie in der Projektdatei. Geben Sie dem Header (zum Beispiel `Authorization`) die Art Geheimnis auf der SPS, den Namen des Geheimnisses und ein Präfix wie `Bearer `.
- Verbinden Sie sich mit der SPS und speichern Sie das Geheimnis unter Geheimnisse auf der SPS. Die Runtime speichert es in einer Datei, die nur sie lesen kann; Studio kann ein Geheimnis setzen und entfernen, aber nie zurücklesen, und sein Wert wird nie protokolliert.

## Testen

- Jetzt aus Studio abrufen ruft die Adresse von Ihrem PC ab und zeigt die Werte, die die SPS schreiben würde, bevor etwas hochgeladen ist. Ein für den Test eingegebenes Geheimnis wird einmal verwendet und nicht gespeichert.
- Bei bestehender Verbindung zeigt Auf der SPS den Status jeder Quelle, den letzten erfolgreichen Abruf, den HTTP-Status und die Anzahl der Abrufe.

Die SPS braucht einen Weg ins Internet und einen DNS-Server für Adressen mit Namen. Weiterleitungen werden nicht verfolgt: Verwenden Sie die Adresse, auf die der Server verweist.
