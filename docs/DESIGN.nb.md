# Designretning · GUI v0.115.0

English: [DESIGN.md](DESIGN.md).

Inspirasjonen er skisser av arbeidsflaten. De er visuelle referanser,
ikke spesifikasjoner for funksjoner som allerede finnes.

## Arbeidsflate

- Mørk blågrå bakgrunn med tydelig forskjell mellom editor, panel og verktøyrad.
- Oransje er hovedfarge for aktiv fane, markering og primær byggehandling.
- Cyan brukes for deklarerte typer; grønt for kjøresignal og trend.
- Ikoner for bygg/start/stopp er tegnet i Rust, uten avhengighet av ikonfont.
- Eksisterende CODESYS-lignende tre, editorfaner og egui-paneler er beholdt.

## Symbols og Properties

Høyrepanelet åpnes som standard med Symbols. Lokale variabler i markørens POU
vises med deklarert type. Søk gjelder navn og type. Klikk på navn for å velge
deklarasjonen i editoren. Dette er en lokal tekstbasert deklarasjonsoversikt,
ikke en prosjektomfattende symbolserver. Globale variabler og kompleks
typeoppløsning er ikke lagt til i denne designrunden.

Properties beholder språkprofilen og eksisterende editorhjelp. Panelets bredde
kan fortsatt endres og panelet kan skjules via eksisterende visningsvalg.

## Watch, Trace og Variables / Signals

Watch har tabell, filtrering, verdiendringsmarkering og eksisterende CSV-funksjoner.
Trace viser eksisterende trend for én valgt variabel, med maksimalt 300 avlesninger.
Høyreklikk på variabelen i Watch og velg Show trend for å velge spor.
Variables / Signals inneholder eksisterende søk, Watch-utvalg og lagring/åpning
av Watch-lister. Kontroller og kildeidentitet er de samme som tidligere.

Visningen oppretter ingen eksempelverdier og starter ikke en simulering eller
runtime. Tomme paneler forklarer hvorfor data mangler. Datamottaket og
oppfriskningsintervallet er ikke endret. Trendens tid er IDE-ens mottakstid,
ikke tidsstemplet syklustrace fra PLS.

De tre områdene bruker foreløpig like bredder. Flerkanalstrace, egne breddehåndtak,
ekstra smalvindusoppsett og full signalmodell er videre arbeid. Bildets
simuleringsanlegg, visualisering og andre ikke-implementerte kontroller er ikke
kopiert inn som tilsynelatende fungerende funksjoner.

## Dokumentfaner · v0.116.0

Tittel og lukkeknapp ligger i én sammenhengende fanecelle. Den oransje linjen
på aktiv fane dekker hele cellen, inkludert lukkeknappen. En diskret vertikal
skillelinje markerer grensen mellom fanene. Lukkesymbolet er vektortegnet og har
egen hovermarkering. Klikk på lukkeknappen lukker fortsatt bare visningen;
objektets kildekode beholdes i prosjektet slik som tidligere.

## Symbols etter analyse · v0.119.0

Symbols bruker som standard den semantiske modellen fra siste Check ST, med
navn, type og scope på tvers av ST-konteksten. Lokalmodellen kan fortsatt velges.
Delvise og utdaterte resultater merkes tydelig. Dette utvider den lokale
inspektøren beskrevet i første designrunde.
