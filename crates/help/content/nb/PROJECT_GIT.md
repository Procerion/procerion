---
title: Versjoner av prosjektet
category: studio
keys:
---
Studio tar vare på versjoner av prosjektfila med Git: en liste over lagrede versjoner, sammenligning av hva som er endret i ST, FBD og Ladder, og synkronisering med en server. Du trenger ikke kunne Git til det daglige arbeidet.

## Åpne

- Fil → Versjoner …, eller Versjoner … under Prosjektinformasjon.
- Kortet øverst sier om det er endringer siden forrige versjon, hvilken versjon som er den siste og om prosjektet følger en server.
- Ligger prosjektet ikke i en versjonshistorikk ennå, lager Start versjonshistorikk en i prosjektmappa på denne PC-en. Ingenting sendes noe sted.

## Lagre en versjon

- Lagre som versjon … spør hva som er endret. Lagre versjon tar vare på hvordan hele prosjektet ser ut nå. Har editoren ulagrede endringer, lagres prosjektet først.
- Første gang spør Studio om navn og e-post som lagres med hver versjon.
- Sammenlign med siste versjon viser endringene per ST-kilde, FBD- og Ladder-nettverk og oppsettsdel, før og etter.

## Listen over versjoner

- Nå er prosjektet slik det er, radene under er de lagrede versjonene, nyeste først.
- Pek på en versjon: Sammenlign med nå viser hva som er endret siden da, Åpne som kopi åpner versjonen som et nytt, ulagret prosjekt. Historikken endres ikke, og det åpne prosjektet blir som det er til du velger.

## Synkronisere med en server

- Koble til en server … åpner serverinnstillingene under Avansert.
- Synkroniser henter nye versjoner fra serveren og sender dine. Har bare serveren nye versjoner, oppdateres prosjektet og åpnes på nytt. Lagre endringene dine som en versjon først.
- Har både du og serveren nye versjoner, slår ikke Studio dem sammen av seg selv; Sammenlign med serveren viser forskjellen.

## Avansert

- Avansert (Git) har greiner, staging, servertilkoblingen, forfatteren og hele historikken, med Gits egne ord.
- Studio oppdaterer bare framover (fast-forward) og tvinger aldri en push.
- Prosjektpakker (Fil → Eksporter prosjektpakke …) er et alternativ uten Git.
- Se også [[GETTING_STARTED]].
