# Blink via OpenPLC og WAGO 750-362

English: [README.md](README.md).

Verifisert 1. november 2026 mot den lokale OpenPLC v4.3.1-runtime og WAGO
750-362 på 192.168.10.225:502, Unit ID 1. Enhetsnavnet i Blink-prosjektet er
openplc_v4_1; det kjørende runtime-programmet er NavigationDemo/MainInstance.

MainTask kjører hvert 100 ms. WAGO_Blink1 og WAGO_Blink2 veksler motsatt av
hverandre omtrent hvert andre sekund. Dette er de to første digitale utgangene,
på slot 3 (første 750-508 i det registrerte racket).

| Variabel | PLC-adresse | Modbus |
| --- | --- | --- |
| WAGO_Blink1 | %QX0.0 | FC15, offset 0, bit 0 |
| WAGO_Blink2 | %QX0.1 | FC15, offset 0, bit 1 |
| WAGO_Readback1 | %IX0.0 | FC01, offset 512, bit 0 |
| WAGO_Readback2 | %IX0.1 | FC01, offset 512, bit 1 |

OpenPLC sin modbus_master-plugin utfører både skriving og tilbakelesing hvert
100 ms. Procerion trenger ikke være åpen. FC15 skriver bare to biter og berører
ikke de øvrige ti digitale utgangene. Tilbakelesingen gjelder koblerens
utgangsbilde; fysisk terminalspenning og last er ikke målt av denne testen.

## Bygge en ny testpakke

Kjør build.ps1 i denne mappen fra PowerShell. Standardutdata er
.studio/wago-blink-build/program.zip med debug-map.json og artifact.toml ved siden
av. Bruk -SourceFile for en annen eksportert ST-fil med de samme I/O-adressene.
Scriptet bygger bare; det laster ikke opp eller starter runtime.

Pakken inneholder conf/modbus_master.json. Fra GUI v0.401 kan konfigurasjonen
importeres under Device setup > Runtime I/O in builds og aktiveres for bygg og
opplasting. Blink-prosjektet har dette oppsettet lagret og aktivert. ST-koden må ha
eksplisitte BOOL-adresser som matcher oppsettet. Endret konfigurasjon krever nytt
bygg før opplasting. Import alene kontakter ikke enheter.
JSON-oppsettet her er kun for dette bekreftede LAB-racket, ikke en generell driver.

## Resultat og backup

36 tilbakelesinger over cirka 14 sekunder viste begge motsatte utgangstilstander
og 7 overganger. De ti øvrige utgangene var av; koblerens to I/O-feilkoder var 0.
OpenPLC rapporterte STATUS:RUNNING. Prøveloggen ligger i verification.json og
blink-observations.json i denne mappen.

Før deploy ble Blink-prosjektet, forrige program-ZIP, programbiblioteket og
pluginoppsettet sikkerhetskopiert. Kanaladressene i Blink viser FC01-tilbakelesing 512 og 513;
flagg for fysisk bekreftet adresse er beholdt uendret.

WAGO-manualen, avsnitt 11.2.4, beskriver FC5/FC15-skriving på 0..511 og
FC1/FC2-tilbakelesing av utganger på 512..1023:
https://www.wago.com/wagoweb/documentation/750/eng_manu/coupler_controller/m07500362_xxxxxxxx_0en.pdf

Debug-adapteren verifiserte også programidentiteten fc77aa477f163a02fa0cd5592d5e0bfd og leste WAGO_Blink1/2 samt WAGO_Readback1/2. Tilbakelesing kan ligge én kommunikasjonsrunde etter programutgangen ved flanke; målingene er derfor ikke atomiske. Se debug-verification.json. Den reproduserte pakken er kontrollert for SHA-256, debug-identitet og medfølgende Modbus-konfigurasjon.
