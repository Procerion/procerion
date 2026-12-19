# PCD1.M2160 – metoder og protokoller

English: [PROTOKOLLER.md](PROTOKOLLER.md).

SBC beskriver S-Bus som sin proprietære kommunikasjon for blant annet engineering
og overordnet systemtilgang. Brukeren har oppgitt PCD1.M2160, HW F og FW 1.16.52; se [labidentitet](IDENTITET.md). PCD1.M2-manualen er derfor
relevant familiegrunnlag, men er ikke bevis på porter eller funksjoner i en
fullstendig, firmwareverifisert labprofil.
Ether S-Bus er relevant for enheter med passende Ethernet-støtte; seriell S-Bus
krever egen transport-/portprofil. Ikke velg variant bare fra familienavnet.

Foreslått adapterdeling: felles S-Bus-framing/feiltolkning i en separat gjenbrukbar
komponent, med PCD1-spesifikk modellprofil og validering. Stasjonsadresse, portvalg,
medieområder og tilgangsnivå dokumenteres fra riktig manual og faktisk konfigurasjon.

Planlagte operasjoner: identitet, status og begrenset lesing. Skriving, online-endring,
programlasting og PG5-debugging er egne uavklarte grensesnitt. FUPLA/PG5-funksjoner
skal ikke fremstilles som direkte kompatible med Procerions FBD.

Kilder, kontrollert 28. oktober 2026:

- [PCD1.M2 hardwaremanual, 26-875](https://sbc-support.com/uploads/tx_srcproducts/26-875_ENG_Manual_PCD1M2.pdf).
- [SBC S-Net / Ether S-Bus](https://sbc-support.com/uploads/tx_srcproducts/26-215_ENG18_ChB0200_S-Net.pdf).

Åpent: konfigurert transport, adressering, tilgang, medie-/symbolkart og eventuell
eksportmulighet fra eksisterende prosjekt. Protokollimplementasjonen er ikke påbegynt.

## Avklart transportgrunnlag, 31. oktober 2026

SBCs oversikt (26-215, kapittel 2.5.2) oppgir UDP port 5050 for Ether S-Bus.
Dette bekrefter ikke at transporten er aktivert på labenheten. Oversikten alene
er ikke tilstrekkelig som telegramspesifikasjon. Modbus-mapping er konfigurerbar
(kapittel 2.6.2), og må hentes fra faktisk prosjekt før adressevalg.
