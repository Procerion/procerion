# Pakker og enhetsbeskrivelser

English: [ENHETSKATALOG.md](ENHETSKATALOG.md).

Oppdatering: runtime-pakker kan nå ha `status="adapter-ready"` og en `executables`-
mapping per OS. GUI-en starter først en slik lokal binær ved eksplisitt tilkobling.
OpenPLC-kontrolladapteren bruker denne veien. Device-import er fortsatt passiv, og
beskrivelsen av metadataimport nedenfor er uendret. Se OPENPLC.md for prosessverten;
den eldre beskrivelsen av bare metadataoppdagelse gjelder den første iterasjonen.

## Beslutning: IDE, runtime og biblioteker er separate

IDE-en eier dokumenter, workspaces, LSP/DAP-klienter, prosjektmodell og katalogtjenester.
En runtime er et kjørbart miljø. Et ST-standardbibliotek inneholder typer, funksjoner og
funksjonsblokker. Disse kan distribueres i én soft-PLC-pakke, men er ulike komponenter.
En pakke kan binde dem sammen med compiler og debug-adapter uten at GUI kjenner leverandøren.

Pakken som følger med som standard skal være utskiftbar. Prosjekter låser pakke-ID,
versjon og etter hvert innholdshash. Ingen implicit fallback til en annen compiler/runtime.
IDE-en skal kunne redigere og organisere et prosjekt selv når pakken ikke er installert.

## Konkret status i koden

GUI avhenger av `plc-catalog` og `st-language`, ikke fixture-simulatoren i `plc-core`.
Den viser ikke en hardkodet leverandørliste eller simulatorhandlinger. Ved oppstart
leser den `packages/*/package.toml` relativt til arbeidsmappen. Ingen pakkeprosesser
startes, og bare passive metadatafelter aksepteres. Duplikat-ID-er rapporteres.

`packages/org.procerion.runtime/package.toml` beskriver Procerion-runtimen og adapteren mot kontrollporten (se `PROCERION-RUNTIME.md`). Den tidligere planlagte referansepakken `org.procerion.softplc` er fjernet. Listen kan være tom uten at editoren
slutter å virke. CLI-ens tick-fixture og kandidatoversikt er fortsatt utviklingsverktøy;
de brukes ikke av GUI eller som krav ved prosjektlasting.

Før faktisk kjøring implementeres prosessvert og API-kontrakten fra PLUGIN-API.md.
Metadataoppdagelse er ikke plugin-eksekvering eller sandboxing. Ingen installatør,
DLL, vendor script eller CODESYS-runtime kjøres ved device-import.

## Hva en device file gir

En enhetsbeskrivelse kan beskrive identitet, modulvalg, parametere, I/O-kanaler og
kommunikasjonsstruktur. Den erstatter ikke nødvendigvis compiler, runtime, feltbuss-
master, bibliotek eller nedlastingsprotokoll. Proprietære leverandørpakker kan inneholde
flere slike avhengigheter; disse må vurderes separat.

CODESYS Device Repository støtter devdesc og egne importveier for andre formater.
Vi etterligner skillet mellom registry og formatimportører, ikke CODESYS interne registry.
Procerion skal aldri endre et installert CODESYS-register direkte.

## Formatprioritet

1. **CODESYS `.devdesc.xml`:** første metadataimport er implementert. Videre: schema-
   versjoner, teksttabeller, refererte filer, moduler, typer, parametere og connectors.
2. **EDS/DCF:** egne importører for CANopen; EDS kan også beskrive EtherNet/IP og må
   identifiseres fra innhold/protokoll. Filendelsen alene er ikke tilstrekkelig.
3. **EtherCAT ESI og PROFINET GSDML:** separate XML-formatimportører med egne semantikker.
4. **IODD, PROFIBUS GSD og leverandørpakker:** senere, etter reelle brukerfiler og behov.

ESI og GSDML er siden implementert som egne enheter (se den engelske siden, «The device
catalog»): Studio lagrer det som bare står i produsentens fil i `Documents/Procerion/Devices`, lagt
oppå enhetskatalogen, som bare har egne data. EDS (EtherNet/IP) er også implementert. Resten av
punkt 2–4 er planlagt og ikke implementert. Ingen generell kompatibilitet med alle
CODESYS device files eller `.package`-arkiver påstås.

## Første importsteg som kan prøves nå

Åpne «Enhetsbeskrivelser …» i GUI (het «Enhetskatalog …» før 0.999.6). Velg fil med «Bla gjennom …» (eller lim inn en filsti), og velg «Les og forhåndsvis».
Du kan også velge den syntetiske demofilen. For devdesc vises Type, Id, Version, Name og
Vendor fra direkte Device-barn. Deretter kan metadata legges i øktens katalog.
Identitetsduplikater avvises uten overskriving. Katalogen er kun i minnet; ingen permanent
installasjon eller gjenåpning av registry er implementert.

Original XML beholdes uendret i importresultatet. Ukjent innhold gir ingen capabilities.
Refererte filer åpnes ikke, og innhold lastes ikke ned fra nettverket. UTF-8, maksimalt
2 MiB og maksimal nøstingsdybde 64 gjelder i første versjon. DTD avvises. Navnerom
normaliseres foreløpig via lokale elementnavn; XSD, navnromsversjoner og komplette
vendor-utvidelser er ikke validert. Importresultatet er derfor alltid **metadata-only**.
Ingen ekte leverandørfil er brukt som kompatibilitetsbevis; demofilen er egen syntetisk fixture.

Lokaliserte tekst-ID-er vises rått og tolkes ikke. Name/Vendor kan være tomme dersom
leverandøren bruker andre representasjoner. Full parameter-/I/O-import krever en senere,
skjemabevisst importer. Vis advarsler i stedet for å late som uforstått innhold støttes.

## Normalform og vedvarende registry – neste steg

Normalisert DeviceDescriptor: originalformat/importørversjon, rå identitet, leverandør,
produkt, revisjon, moduler/connectors, kanaler med type/retning/enhet, parametere med
grenser/default/tilgang, filer og bibliotek-/driverkrav. Skill leverandørdeklarerte
egenskaper fra testede capabilities og fra lokal policy.

Installer original + normalform + tillatte referanser i et innholdsadressert registry.
Bevar identitet/tallbredde; ikke konverter alle parametere til f64. Native beskrivelser
bruker lesbar TOML; prosjektet refererer eksakt ID/versjon/importør/hash i en lock-fil.
Behandle samme identitet med ulikt innhold som konflikt. Ikke endre filer på stedet.
Relative referanser må forbli innenfor kildepakken, med begrenset størrelse og filantall.
Arkivutpakking krever tilsvarende sti- og ressursgrenser. Distribusjonsrettigheter må
avklares før en leverandørs device files legges offentlig i prosjektet.

## Kilder

- [CODESYS Device Repository](https://content.helpme-codesys.com/en/CODESYS%20Development%20System/_cds_cmd_device_repository.html)
- [CODESYS: Installing Devices](https://content.helpme-codesys.com/en/CODESYS%20Development%20System/_cds_installing_device.html)
- [CODESYS EtherNet/IP: informasjon fra EDS](https://content.helpme-codesys.com/en/CODESYS%20EtherNetIP/_enic_edt_module_general.html)
- [Control Techniques: separate EDS/GSDML/ESI-filer](https://apps.controltechniques.com/Downloads/SharePoint/Download.aspx?ProductId=257&SiteId=19)
