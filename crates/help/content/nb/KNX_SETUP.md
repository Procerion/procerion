---
title: KNX
category: studio
keys:
---
En enhet med Procerion Runtime kan lese og skrive KNX-gruppeadresser over KNXnet/IP. En KNX-gateway på PLS-en oversetter mellom KNX og variabler i Main.

## Sette opp

- Velg KNX under enheten i prosjekttreet og trykk Slå på KNX for denne enheten.
- Under Forbindelse velger du Tunnel (KNX IP-interface) med IP-adressen til interfacet, eller Routing (multicast) med nettverksgrensesnittet.
- Legg til punkt lager en rad: signalnavn, gruppeadresse (for eksempel 1/1/1), datatype (for eksempel 9.001) og retning. Inn er KNX til PLS, Ut er PLS til KNX.
- Les ved start spør etter verdien når forbindelsen kommer opp. For utganger svarer Svar på lesing med siste verdi, og Gjenta skriver verdien på nytt med fast intervall.

## Importere fra ETS

- Eksporter gruppeadressene i ETS som CSV eller XML og velg Importer fra ETS ….
- Navnene blir signalnavn (æ, ø og å blir ae, oe og aa) og DPST-9-1 blir 9.001. Alt kommer inn som innganger; sett retning på utgangene etterpå.

## Bruke i programmet

- Sett inn i Main legger de manglende Knx_-variablene inn i Main, med Angre i ST-editoren.
- Byggingen stopper med en melding hvis oppsettet har feil eller Main mangler variabler. Ellers følger KNX-oppsettet med programmet, og runtimen starter gatewayen ved opplasting.
- KNX-gateway på PLS-en viser om gatewayen kjører når Studio er tilkoblet.
- Eksporter oppsett … skriver de genererte filene til en mappe, for kontroll eller manuell drift.

## Merknader

- WAGOs KNX-moduler (753-646/753-1646) brukes ikke direkte ennå; bruk et KNX IP-interface eller en IP-router.
- Se også [[DEVICE_VIEW]] og [[GETTING_STARTED]].
