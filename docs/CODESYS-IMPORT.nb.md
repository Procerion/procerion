# Import av CODESYS-prosjekter

English: [CODESYS-IMPORT.md](CODESYS-IMPORT.md).

Studio 0.988.0: **Fil → Import CODESYS project…** åpner et CODESYS V3.5-prosjekt (`.project`)
og viser innholdet før noe legges inn i Procerion-prosjektet.

## Slik virker det

Filformatet til `.project` er ikke offentlig. Etter en fast 16-byte identifikator er resten
kryptert eller komprimert, også for helt vanlige prosjekter. Studio leser derfor ikke filen
selv. Brukerens egen CODESYS-installasjon gjør jobben:

1. Studio finner CODESYS under Program Files (`CODESYS*\CODESYS\Common\CODESYS.exe` og
   profilene i `Profiles`) og prøver den nyeste profilen først. Gir den ingen eksport, prøves
   neste.
2. Prosjektet kopieres til en midlertidig mappe. CODESYS kjøres uten vindu (`--noUI`) med
   `crates/studio/src/codesys_export.py`. Skriptet åpner kopien, skriver `export.json` og
   lukker uten å lagre. Mappen slettes etterpå.
3. Studio gjør eksporten om til objekter og en rapport (`codesys_import.rs`). Tidsgrensen er
   300 s; et typisk prosjekt tar rundt 11 s.

Skriptet leser bare prosjektets egne objekter. Bibliotekene står med navn og versjon og blir
aldri åpnet eller eksportert, så WAGO-biblioteker og andre leverandørbiblioteker blir ikke kopiert.

## Hva som importeres

| CODESYS | Procerion |
|---|---|
| PROGRAM, FUNCTION_BLOCK, FUNCTION i ST | objekt med samme navn |
| METHOD i ST under en funksjonsblokk | lagt inn i blokken før kroppen |
| GVL (`VAR_GLOBAL`) | GVL-objekt; pragmaer som `{attribute 'qualified_only'}` fjernes |
| DUT (`TYPE`) | DUT-objekt |

Rapporten (vises i forhåndsvisningen, «Copy report» gir Markdown) viser dette:
- Det som ikke føres over: grafiske kropper (FBD, LD, CFC, SFC), actions, properties og
  interfaces. Grafiske POU-er kan eksporteres som PLCopen XML fra CODESYS og importeres med
  «Import PLCopen XML…».
- Bruk av CODESYS-biblioteker, med forslag til Procerion-blokk der vi har en. For eksempel
  `WagoSysFieldbusModule.FbModule_750_643` → `FB_MPBUS`, `FbModule_753_647` → `FB_DALI_EASY`
  og `FbModule_75x_652` → `FB_SERIAL_*`.
- Oppgaver: navn, type, intervall, prioritet og hvilke POU-er de kjører. Oppgavene importeres ikke.
- Bibliotekreferanser og enhetstreet.
- Modbus TCP-slaver med IP, port, Unit ID og kanaler (funksjonskode, startregister og antall
  ord for lesing og skriving). Kanalene vises bare og settes ikke opp som I/O ennå.

## Krav og begrensninger

- Windows med CODESYS V3.5 installert. Prosjekter fra eldre versjoner åpnes også. Bibliotekene
  trenger ikke være installert.
- CODESYS V2.3 (`.pro`) støttes ikke ennå; CODESYS 2.3 kan eksportere til tekst (`.exp`).
- Passordbeskyttede prosjekter vil feile i CODESYS uten vindu.
- Test mot ekte CODESYS: `PROCERION_CODESYS_PROJECT=<fil.project> cargo test --manifest-path
  crates/studio/Cargo.toml a_real_project_opens -- --nocapture` skriver rapporten.
