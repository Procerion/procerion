# Layout: CODESYS-struktur med Blender-preg

English: [LAYOUT.md](LAYOUT.md).

Referanse: brukerens to CODESYS-skjermbilder, 28. oktober 2026.

Menylinje og kompakt kommandolinje ligger øverst. Venstre panel inneholder Enheter/POU-er,
med applikasjon, program, biblioteker og konfigurasjonsvisninger i et tre. Dokumentfanene
opptar midtflaten. Meldinger, Utdata og Watch deler panelet nederst. Enhetsbeskrivelser (tidligere Enhetskatalog) er
en vanlig fane med eksisterende filvelger og metadataimport.

Mørke nøytrale gråflater, små avrundinger, tett kontrollavstand og oransje aktivmarkering
gir Blender-preg. Ingen CODESYS-/Blender-ikoner eller andre proprietære bildeaktiva er kopiert.
Det brukes egne egui-kontroller og et samlet tema i `theme.rs`.

Egenskaper og editorhjelp er valgfrie via Vis-menyen, og er skjult ved oppstart for å gi
editoren plass. Trepanelet og meldingspanelet kan endre størrelse. Faner kan åpnes fra
treet/menyene, velges og lukkes; Main-dokumentet bevares i minnet også når fanen lukkes.
Dette innebærer ikke lagring til disk eller recovery ved programavslutning.

ST-editoren har et linjenummerfelt som ruller med teksten. Hele ST-kilden redigeres i
samme dokument. Delt deklarasjons-/implementasjonseditor, FBD/CFC, fri docking og lagrede
arbeidsflater er videre arbeid. Screenshot-referansens grafiske implementasjon er ikke
etterlignet med falske funksjonsblokker.

Task- og I/O-fanene viser nåværende manglende konfigurasjon og er ikke ferdige editorer.
Bygg-, online- og debug-kommandoer er deaktivert med forklaring. Meldingspanelet viser
informasjon om faktisk tilstand, ikke fiktive compilerresultater eller feiltellinger.

## Verifisering

Fem GUI-tester består: eksisterende syntaks-/completion-/undo-tester, fanebytte uten
teksttap og rendering av alle dokumentvisninger uten installert runtime.
Native forhåndsvisning bygges på Windows; Linux/macOS er fortsatt ikke manuelt kontrollert.

For visuell QA kan programmet startes med `--preview-capture <absolutt-png-sti>`.
Det lagrer én ramme fra programmets egen viewport etter de første layoutpassene.
Ingen annen del av skjermen fanges. Uten dette argumentet utføres ingen bildefangst.

Visuell QA er utført på et PNG-opptak fra det bygde Windows-vinduet: menylinje, prosjekttre, faner, linjenummerfelt og meldingspanel er kontrollert. Fem GUI-tester og clippy med -D warnings består.
