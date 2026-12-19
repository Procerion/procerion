# PCD2.M5 – metoder og protokoller

English: [PROTOKOLLER.md](PROTOKOLLER.md).

PCD2.M5-manualen og SBCs S-Net-dokumentasjon er grunnlaget for å velge kommunikasjons-
profil. Ether S-Bus er kandidat på riktig Ethernet-utstyrt modell; seriell tilkobling
må beskrives separat hvis den er aktuell. Verifiser fysisk port og konfigurasjon i laben.

Adapteren foreslås delt i transport, medie-/symboltilgang og modellprofil. Identitet,
status og lesing kommer først. Registerbredde, fortegn, symboladresse, skalering og
feiltilstander må dokumenteres med et kjent PG5-prosjekt og konkrete testverdier.

S-Bus-tilgang gir ikke automatisk compiler, programoverføring eller en kompatibel
ST-runtime. Eventuell PG5-bro må være en egen valgfri adapter med egne verts- og
verktøykrav. Runtime-erstatning er en separat undersøkelse av maskinvare/boot/I/O.

Kilder, kontrollert 28. oktober 2026:

- [PCD2.M5-manual, 26-856](https://prod-edam.honeywell.com/content/dam/honeywell-edam/hbt/en-us/documents/regulatory-documents/certificates-of-approval/sbc/26-856_EN_Manual_PCD2M5.pdf).
- [SBC S-Net / Ether S-Bus](https://sbc-support.com/uploads/tx_srcproducts/26-215_ENG18_ChB0200_S-Net.pdf).

Åpent: komplett modellkode, firmware, transport-/portkonfigurasjon, moduler og
tilgjengelig symbol-/prosjekteksport. Kildene må matches mot akkurat labens revisjon.
