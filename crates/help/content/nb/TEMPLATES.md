---
title: Maler
category: studio
keys:
---
En mal er et utgangspunkt på startsiden: et helt prosjekt å begynne fra, eller en veiledet start som legger til kontroller, Main og blokker. Maler er filer, ikke en del av Studio: du kan lage dine egne, sende dem til andre og installere deres.

## Start fra en mal

- Velg en mal på startsiden og Opprett prosjekt. Et komplett prosjekt (for eksempel Hjemmebryggeri) åpnes som et nytt, ulagret prosjekt: Lagre som gir det navn og plass.
- Startvinduet viser alle malene på én gang. De utvalgte skifter av seg selv øverst (pilene blar mellom dem); lista til venstre viser favorittene, dine egne maler eller én kategori, og søket finner en mal på navn, beskrivelse eller innhold. Stjerna på et kort gjør malen til favoritt. Lukker du vinduet uten et prosjekt, får du et tomt prosjekt.

## Ta deler av en mal inn i prosjektet ditt

**Fil → Importer fra mal …** tar deler av en mal inn i det åpne prosjektet, på PLS-en som er valgt i prosjekttreet. Velg malen til venstre og kryss av det du vil ha: hovedprogrammet, programmer og blokker, biblioteker, datakilder, oppsett av utvidelser (som OCPP), alarmer, oppskrifter, traces og HMI-visualiseringer.

- Malens hovedprogram blir et eget program (med malens navn, som du kan endre), kalt av malens task. En task prosjektet mangler, legges til.
- Et navn som finnes i prosjektet fra før, får et nytt som du kan endre. En del som finnes i prosjektet slik den er, utelates.
- Får en instans nytt navn, følger stiene i de importerte HMI-sidene, traces, oppskriftene og datakildene med (for eksempel `MainInstance.Mode` → `EVChargingInstance.Mode`).
- Biblioteker hentes fra bibliotekkatalogen sammen med bibliotekene de trenger. Et bibliotek prosjektet har i en annen versjon, endres ikke: bytt det i bibliotekkatalogen først.
- Alarmene til en PLS kjører i ett program, og det samme gjør datakildene. Har prosjektet alarmer i et annet program enn malen, kan ikke malens alarmer krysses av.

## Lag en mal av prosjektet ditt

- Fil → Lagre som mal … spør etter navn, beskrivelse, kategori, høydepunkter (én linje hver) og et PNG-bilde til kortet.
- Malen lagres i malmappa di (Dokumenter/Procerion/Templates, eller mappa i `PROCERION_TEMPLATES`). Malmappa mi på startsiden åpner den.
- Tilkoblinger (adresse, bruker og sertifikat) følger aldri med, og passord ligger aldri i et prosjekt. Prosjektinformasjonen om kunden og anlegget (kunde, anlegg, kontakt, notater, dokumenter) følger bare med når du krysser av for det.

## Send en mal til noen

- Velg malen på startsiden og Eksporter mal …: den blir én fil, `Navn.procerion-template`.
- Mottakeren velger Installer mal … på startsiden. Studio viser hva fila inneholder før den installeres, og ingenting i den kjøres. En mal mottakeren allerede har, erstattes bare når hen bekrefter det.
- Hver fil i pakken sjekkes mot SHA-256, og filer utenfor malmappa avvises.
- Programmene i en mal kjører på PLS-en først når du bygger og laster dem opp: se gjennom en mal fra andre før du bruker den på et ekte anlegg.

## Merknader

- En mal kan ha tekstene sine på flere språk; startvinduet viser dem på språket Studio kjører på, og på engelsk der en tekst mangler.
- Vis i mappa og Slett mal … gjelder dine egne maler. Prosjekter laget fra en mal endres ikke når malen slettes.
- Formatet er beskrevet i `templates/README.md` i Procerion-repoet.
