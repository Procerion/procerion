---
title: Eksempelkontroller
category: extensions
keys: EXAMPLE_CONTROLLER
---
Eksempelkontrolleren kommer fra pakken *Eksempel på integrasjon*. Den viser hvordan en enhet fra en annen produsent leses i Procerion: pakkens enhetsadapter lister enhetens punkter og leser dem, og Studio viser dem i Watch, trender og HMI-et som variablene i et program.

## Prøv den

- Legg til enheten med **Legg til enhet** og skriv en hvilken som helst adresse, for eksempel `demo`. Enheten er simulert; ingenting sendes på nettverket.
- Åpne Watch: punktene står der i stedet for et bygg. *Room1.Humidity* vises med varsel, fordi enheten sier at føleren mangler.
- **Verktøy → Åpne i …** starter pakkens verktøy, som skriver ut punktene i sitt eget vindu.

## Merknader

- Enheten har sitt eget program, så det er ingenting å bygge eller laste opp.
- Kildekoden til adapteren og verktøyet ligger i `examples/adapters/example-device` i Procerion-repoet, under MIT-lisensen. Se [[GETTING_STARTED]] for Studio selv.
