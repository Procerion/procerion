# FBD: Toolbox og networks

English: [NETWORKS-TOOLBOX.md](NETWORKS-TOOLBOX.md).

FBD-visningen har en resizerbar **Toolbox / palett** til høyre, med søk og
kategorier. Målprofilens blokkstøtte gjelder også her. TON, tellere og andre
blokker som mangler implementasjon, vises deaktivert.

## Bygge og redigere

- Dra en blokk fra paletten inn i et network, eller klikk blokktypen og klikk
  deretter på et ledig sted i networket for å plassere den.
- Dra blokken i toppfeltet. Koblingene følger med. Flytting mellom networks
  er foreløpig ikke implementert.
- Velg blokken for å åpne **Egenskaper** til høyre. Endre navn, X/Y-posisjon og
  BOOL-verdi for innganger, eller velg **Slett blokk**. Sletting fjerner også
  tilhørende koblinger. Høyreklikk toppfelt/kropp gir også navn/sletting.
- Gå tilbake til **Palett** for flere blokker. Esc avbryter plassering/kobling.

## Networks

Velg **+ Network** i paletten. Hvert network har eget navn, kommentar, blokker
og koblinger. Klikk tittelen og bruk Egenskaper for navn/kommentar eller sletting.
Minst ett network beholdes. Sletting fjerner alt innholdet; FBD har foreløpig
ikke angre/gjør om.

Dra **≡** til venstre i overskriften opp eller ned. En oransje innsettingslinje
viser plasseringen før/etter målet. Slipp for å endre rekkefølgen. Blokk-ID-er,
posisjoner og koblinger beholdes. Bruk rullehjulet mens du drar i lange dokumenter.
Nummereringen følger rekkefølgen, mens network-ID-ene er stabile.

Koblinger og lokal BOOL-forhåndsvisning er avgrenset til hvert network. Dette er
ikke sekvensiell PLC-kjøring, og det finnes ingen variabelutveksling mellom networks.
Å flytte et network bekrefter derfor ingen IEC-eksekveringssemantikk.

## Lagring og kompatibilitet

**Lagre diagram** skriver FBD-skjema 2 i TOML: ordnede networks med stabil ID,
navn, kommentar og diagram. **Åpne diagram** støtter også skjema-1-filer, som
blir ett network. Den importerte filen overskrives ikke automatisk. Import
valideres før gjeldende dokument erstattes.

Grensene er 2 MiB per import, 128 networks, totalt 512 blokker og 1024 koblinger.
Diagramfilen lagrer ikke POU-navn/-type, deklarasjoner eller hele prosjektet.
Full prosjektlagring mangler. Tomme navn gir valideringsfeil og hindrer lagring.

## Verifisering

26 GUI-/modelltester passerer. De inkluderer egui-inputhendelser for network-drag
i begge retninger, palett til diagram, flytting/navneendring/sletting av blokk og
avvisning i skrivebeskyttet editor. Modelltester dekker migrering, gjenåpning av
rekkefølge og bevaring av koblinger. `--show-fbd` åpner to lokale eksempel-networks.
