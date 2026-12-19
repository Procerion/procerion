# SAIA Burgess PCD2.M5

English: [README.md](README.md).

Foreslått pakke-ID: `org.procerion.saia-pcd2-m5`. Status: planlagt, ingen driverkode.
Labmålet er PCD2.M5-familien; full modellkode, firmware og monterte moduler er uavklart.

Første adaptermål: identitet/status og lesing av et kjent punkt. S-Bus-transport
velges etter modell og faktisk konfigurert grensesnitt. Felles komponenter kan
deles med PCD1, men capabilities og testgrunnlag holdes modellspesifikke.

GUI-behov: CPU-identitet, tilkobling, modul-/I/O-oppsett, medie-/symbolmapping,
datatyper og diagnostikk. Ingen støtte for programlasting, ST/FBD-kompilering,
forcing eller debugging er implementert.

Første labrapport skal koble full CPU-kode og firmware til riktig manual, angi
eksisterende PG5-prosjekt/verktøyversjon og sammenligne et kjent lesepunkt.
Utvidelsesmoduler og adressering må registreres før rack-/kanalmodellen fryses.

Se [protokoller](PROTOKOLLER.md).
