---
title: Procerion Runtime
category: extensions
keys: PROCERION
---
Procerion Runtime er Procerions egen PLS-runtime med åpen kildekode. Studio bygger programmet, laster det opp over kontrollporten og leser og forcer verdier mens det kjører.

## Hva den gjør

- Kjører på en WAGO PFC200 (750-8212) med de lokale K-bus-modulene, og på en PC for testing.
- Bygger ST, FBD og Ladder med STruC++ til et innebygd program for målet.
- Bytter program mens den kjører når et nytt bygg lastes opp. Et nytt program starter uten force.
- Leser koblere som WAGO 750-362 over Modbus TCP, og KNX gjennom en KNXnet/IP-gateway som runtimen starter og overvåker.
- Støtter Watch med løpende verdier og force, se [[WATCH]].

## Tilkobling

- Kontrollporten bruker TLS på port 7400, for eksempel `tls://192.168.1.10:7400`. Velg runtimens CA-fil når den bruker sitt eget sertifikat.
- Logg inn med runtimebrukeren. Studio kan huske passordet i systemets nøkkelring; det lagres aldri i prosjektfilen.

## Merknader

- K-bus er ledig for runtimen bare når PLS-runtime i PFC200-ens webadministrasjon står på «None».
- Se også [[GETTING_STARTED]].
