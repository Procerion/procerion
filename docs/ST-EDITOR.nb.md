# ST-editor og språkprofiler

English: [ST-EDITOR.md](ST-EDITOR.md).

## Beslutning

Bruk én felles ST-editor med en portabel språkbase. En valgfri dialektprofil kan legge
til eksplisitte utvidelser. Enhetsprofilen beskriver modellens compiler-/runtime-støtte,
begrensninger og biblioteker. Unngå en separat editor eller en separat ST-grammatikk
for hver kontroller dersom en felles språkprofil dekker behovet.

CODESYS-lik arbeidsflyt er et nyttig produktmål. Full CODESYS-kompatibilitet er et
langt større mål: syntaks, semantikk, biblioteker, compiler og runtime-ABI må testes
separat. CODESYS dokumenterer ExST som en egen utvidelse av IEC ST. Vi skal derfor
ikke gjøre utvidelsene til en usynlig del av alle prosjekter.

«Portabel ST-basis» er foreløpig en kuratert liste med editorhjelp, ikke en påstand om
full overensstemmelse med IEC 61131-3:2013 eller :2025. Velg konkret standardutgave og
compiler når compiler-spiken er utført. Nye standardutgaver endrer tilgjengelige
features; språkprofilen må derfor versjoneres.

## Implementert i denne iterasjonen

- Farging av nøkkelord, datatyper, kommentarer, strenger, boolske og numeriske literaler.
- Kommentarer med `//` og nestede `(* … *)`; strenger med `$`-escape.
- Tids-/typed/baserte literaler, blant annet `T#100ms` og `16#FF`.
- Case-insensitive forslag fra to tegn, eller eksplisitt via Ctrl+Space / Command+Space.
  På macOS kan operativsystemet reservere Command+Space; Ctrl+Space støttes også.
- Forslag til vanlige typer, nøkkelord, IF/FOR/CASE/WHILE-kodeblokker og noen funksjoner.
- Enkle lokale VAR-deklarasjoner i aktuell PROGRAM/FUNCTION/FUNCTION_BLOCK, med typehint.
- Piltaster velger, Tab/Enter setter inn, Esc lukker; innsetting støtter undo/redo.
- Ingen forslag inne i kommentarer, strenger eller tall, eller etter medlemsoperatoren `.`.
- Språkprofilen «ST + utvalgte ExST-operatorer» legger til AND_THEN og OR_ELSE med
  særskilt farge/hint. Den annonserer ingen annen CODESYS-støtte.

TON, TOF, TP og flankeblokker vises som bibliotekavhengige navn/signaturer, ikke som
garantert tilgjengelige enhetsfunksjoner. De foreslås som navn; FB-instanser opprettes
ikke automatisk. Kodeblokker bruker eksempelnavn som må erstattes etter innsetting.

## Arkitektur

`crates/st-language` har ingen GUI-, nettverks- eller OS-avhengigheter. Den gir UTF-8-
byteområder for farging og utskifting, og konverterer editorens tegnposisjoner eksplisitt.
`crates/studio/src/editor.rs` tegner teksten i egui, viser forslag nær markøren og
oppdaterer TextEdit-cursor og undo-historikk. Highlight-layout caches per tekst/profil/tema.
Det finnes ingen Windows-spesifikke API-er i editoren.

Dette er leksikalsk hjelp, ikke en full parser. Lokale forslag dekker enkle VAR-blokker
og grupperte navn. Globale/importerte symboler, STRUCT-felt, AT-deklarasjoner, metoder,
overloads, medlemstilgang, parameterhint ved kall og prosjektomfattende rename krever
en ordentlig symbol-/typeindeks via parser/LSP. Ingen feilfri programstatus vises nå.
Kun Windows er bygget og kjørt lokalt; Linux/macOS må fortsatt verifiseres i CI.

## Framtidig profilmodell

Språkprofil: standardutgave, dialekt, feature-flagg og valgt language-server.
Bibliotekprofil: standardbibliotek og versjonerte funksjons-/FB-signaturer.
Enhetsprofil: eksakt modell/firmware, støttede typer, minne, tasks, compiler og runtime-ABI.

Compiler og runtime må godkjenne feature-settet før bygg/deploy. Editorhjelpen kan vise
portabilitetsadvarsler ved utvidelser og deaktivere forslag som en verifisert målprofil
avviser. Eksport/kompilering skal aldri bare anta at «CODESYS-lignende» ST kjører på EAGLE
eller SAIA. Ny egen runtime kan ha en felles ST-semantikk med ulike hardware-HAL-er.

Foreløpig velges språkprofil i GUI og lagres ikke. Enum-verdiene er et første internt API.
Eksterne profilfiler/schema og plugin-leverte symbolkataloger innføres når formatet er
versjonert; dagens project.toml-parser er ikke utvidet med fiktive felter.

## Prøv selv

Start `cargo run --manifest-path crates/studio/Cargo.toml` fra prosjektmappen.
Klikk på en tom linje i koden og skriv `La` eller `Cou` for lokale variabler.
Skriv `IF` for nøkkelord/kodeblokk, eller trykk Ctrl+Space for hele katalogen.
Velg ExST-profilen og skriv `OR_` for `OR_ELSE`.
Dokumentet er fortsatt kun i minnet; det finnes ingen lagringsfunksjon ennå.

## Kilder

- [CODESYS: ST og ExST](https://content.helpme-codesys.com/en/CODESYS%20Development%20System/_cds_f_programming_language_st.html)
- [CODESYS: ST-editor](https://content.helpme-codesys.com/en/CODESYS%20Development%20System/_cds_edt_st_editor.html)
- [CODESYS: OR_ELSE](https://content.helpme-codesys.com/en/CODESYS%20Development%20System/_cds_operator_or_else.html)
- [IEC 61131-3:2025, utgave 4](https://webstore.iec.ch/en/publication/68533)
