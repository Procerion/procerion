---
title: METHOD og arv
category: pou
keys: METHOD, END_METHOD, THIS, SUPER, EXTENDS, OVERRIDE, ABSTRACT, FINAL
---
En metode er en navngitt kodebit i en funksjonsblokk eller klasse, kalt med `Instans.Metode(...)`. Den kan lese og endre variablene i instansen sin. En blokk som `EXTENDS` en annen, har dens variabler og metoder, og kan erstatte en metode med sin egen (`OVERRIDE`).

## Syntaks

```
FUNCTION_BLOCK FB_Grunn
METHOD PUBLIC Navn : Type
VAR_INPUT
    Inngang : Type;
END_VAR
    Setninger;
    Navn := Resultat;
END_METHOD
END_FUNCTION_BLOCK

FUNCTION_BLOCK FB_Spesiell EXTENDS FB_Grunn
METHOD PUBLIC OVERRIDE Navn : Type
    ...
END_METHOD
END_FUNCTION_BLOCK
```

## Eksempel

{{example METHOD}}

`FB_SlowValve` åpner aldri mer enn 80 %: dens `Open` begrenser ønsket og sender det videre til metoden i `FB_Valve` med `SUPER.Open(...)`.

## Ord

- `THIS.Variabel` er instansens egen variabel; `THIS` kan utelates når navnet er entydig.
- `SUPER.Metode()` kaller metoden i blokken denne utvider; `SUPER()` kjører den blokkens kropp.
- `ABSTRACT` på en blokk: den kan ikke ha egne instanser, bare blokker som utvider den. `ABSTRACT` på en metode: ingen kode, hver blokk som utvider den, må gi den.
- `FINAL` på en blokk: ingen annen blokk kan utvide den. På en metode: den kan ikke erstattes.
- `PUBLIC`, `PRIVATE`, `PROTECTED` og `INTERNAL` sier hvem som kan kalle en metode.

## Merknader

- En metode uten returtype kalles som setning: `Valve.Close();`.
- Variabler i metodens egen `VAR` starter på nytt ved hvert kall.
- I Studio er en metode et eget objekt under blokken i prosjekttreet (høyreklikk blokken: Add method…).
- En metode skal ikke hete som en operator eller standardfunksjon (`ADD`, `MIN` …), og en variabel i programmet bør ikke ha samme navn som en metode i en blokk det bruker.
- `SUPER` krever Procerion-runtimen.
