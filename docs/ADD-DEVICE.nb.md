# Legg til enhet og prosjektikoner

English: [ADD-DEVICE.md](ADD-DEVICE.md).

Høyreklikk Blink, en eksisterende enhet eller tom plass i prosjekttreet og velg
«Legg til enhet …». Samme dialog finnes i Prosjekt-menyen og på verktøylinjen.
Dialogen har navn, fulltekstsøk, leverandørfilter, valgfri gruppering etter kategori,
modell-/versjonsliste og beskrivelse/støttestatus. Knappen aktiveres når en modell
er valgt og navnet er gyldig og unikt. Navn kontrolleres uten hensyn til store/små bokstaver.

Modellene kommer fra `[[devices]]` i runtime-pakkenes package.toml. GUI-en har ingen
hardkodet OpenPLC-modelliste. Første pakke tilbyr OpenPLC Runtime v4 (kontrolladapter,
ekte runtime ennå ikke verifisert) og OpenPLC API-testserver (verifisert API-test,
ingen ST-/PLC-kjøring). EAGLE/SAIA/WAGO vises ikke som støttede modeller uten pakker.
Importerte devdesc-metadata blir ikke automatisk kjørbare modeller i denne listen.

Legg til oppretter en navngitt prosjektinstans og velger dens tilkoblingsvisning.
Ingen adapterprosess eller nettverkstilkobling startes av dette. Hver instans har eget
sett tilkoblingsfelt og egen sesjon; verktøylinjen styrer den valgte instansen.
Enheten vises med PLC Logic, applikasjon og konfigurasjonsvisninger i treet.
Applikasjonens Main-kilde er fortsatt prosjektets felles dokument; vi har ikke innført
separate programressurser eller deploy-bindinger per enhet.

Høyreklikk på en enhet gir også tilkobling og fjerning. Fjerning kobler fra adapteren,
men stopper ikke en ekstern runtime. Fjerning er deaktivert mens en kommando er i arbeid.
Enhetene og profilvalgene lagres foreløpig bare i minnet. Vedvarende prosjektlagring
og migrering av instanskonfigurasjon er et eget neste steg. Passord skal ikke i prosjektfiler.

Ikonene er egne vektortegninger i egui, ikke kopierte CODESYS-ikoner eller symboler fra
en OS-avhengig ikonfont. Prosjekt, enhet, program, bibliotek, task, I/O, katalog,
tilkobling og legg til har egne symboler med dempede temafarger. De skaleres med GUI-en.

## Verifisering

GUI-tester dekker høyreklikk på tom plass, dialogrendering, navnekontroll og at flere
modeller oppretter separate instanser uten å endre ST-kilden. Katalogtesten kontrollerer
modelloppdagelse og filtre fra manifestdata. Tidligere editor-/fanetester beholdes.
Native Windows-forhåndsvisning kontrolleres med opptak av programmets egen viewport.

Utviklingsflagget `--show-add-device` åpner dialogen ved oppstart for visuell QA.
