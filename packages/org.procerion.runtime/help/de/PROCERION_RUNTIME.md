---
title: Procerion Runtime
category: extensions
keys: PROCERION
---
Procerion Runtime ist Procerions eigene quelloffene SPS-Runtime. Studio erstellt das Programm, überträgt es über den Steuerport und liest und forct Werte, während es läuft.

## Was sie kann

- Läuft auf einem WAGO PFC200 (750-8212) mit den lokalen K-Bus-Modulen und zum Testen auf einem PC.
- Übersetzt ST, FBD und Ladder mit STruC++ in ein natives Programm für das Ziel.
- Tauscht das Programm im laufenden Betrieb, wenn ein neuer Build übertragen wird. Ein neues Programm startet ohne Forces.
- Liest Koppler wie den WAGO 750-362 über Modbus TCP und KNX über ein KNXnet/IP-Gateway, das die Runtime startet und überwacht.
- Unterstützt Watch mit Live-Werten und Forcen, siehe [[WATCH]].

## Verbindung

- Der Steuerport verwendet TLS auf Port 7400, zum Beispiel `tls://192.168.1.10:7400`. Wählen Sie die CA-Datei der Runtime, wenn sie ein eigenes Zertifikat verwendet.
- Melden Sie sich mit dem Runtime-Benutzer an. Studio kann das Passwort im Schlüsselbund des Systems speichern; in der Projektdatei wird es nie gespeichert.

## Hinweise

- Der K-Bus ist für die Runtime nur frei, wenn die SPS-Runtime im Web-Management des PFC200 auf „None“ steht.
- Siehe auch [[GETTING_STARTED]].
