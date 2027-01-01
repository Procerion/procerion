---
title: VAR-seksjoner
category: declarations
keys: VAR, VAR_INPUT, VAR_OUTPUT, VAR_IN_OUT, VAR_GLOBAL, VAR_EXTERNAL, VAR_TEMP, END_VAR, CONSTANT, RETAIN, PERSISTENT, AT, VAR_CONFIG, VAR_ACCESS
---
Variabler deklareres i seksjoner mellom `VAR…` og `END_VAR`. Seksjonen bestemmer hvem som kan lese og skrive variabelen.

## Syntaks

```
VAR
    Navn : Type;
    Navn : Type := Startverdi;
    Inngang AT %IX0.0 : BOOL;
END_VAR
```

## Seksjoner

- `VAR`: lokale variabler. I programmer og funksjonsblokker beholder de verdien mellom skanningene.
- `VAR_INPUT`: innganger, settes av den som kaller.
- `VAR_OUTPUT`: utganger, leses av den som kaller.
- `VAR_IN_OUT`: overføres som referanse; blokken leser og endrer variabelen til den som kaller.
- `VAR_TEMP`: midlertidige, starter fra startverdien ved hvert kall.
- `VAR_GLOBAL` / `VAR_EXTERNAL`: delt av hele prosjektet.
- `VAR CONSTANT`: verdier som ikke kan endres. `VAR RETAIN` og `VAR PERSISTENT`: Procerion-runtimen beholder begge gjennom omstart, nedlasting og oppdatering, etter sti og type. Legg til objekt → Persistente variabler … gir en liste `VAR_GLOBAL PERSISTENT RETAIN`. Nullstill RETAIN … i Runtime-kortet under Runtime-tilkobling gir et stoppet program startverdiene igjen, også RETAIN og PERSISTENT, og sletter de lagrede verdiene (runtime v0.59.0). En slik liste viser over editoren «Beholdt av runtimen»: alle RETAIN- og PERSISTENT-variabler det siste bygget beholder, også i funksjonsblokkinstanser (instansstiene trenger ikke stå i listen, som i CODESYS).

## Eksempel

{{example VAR}}

## Merknader

- `AT %IX`, `%QX`, `%IW`, `%QW` kobler en variabel til en inngang eller utgang i I/O-mappingen.
- `AT %I*`, `%Q*` eller `%M*` lar adressen stå åpen: `VAR_CONFIG` gir den per instans, etter ressursen og programinstansen (ressursen kan utelates). `VAR_CONFIG` kan også gi én instans en egen startverdi. Krever Procerion-runtimen; startverdien settes første gang programmet kjører, og `VAR_ACCESS` (`Navn : MainInstance.Level : REAL READ_ONLY;` eller `READ_WRITE`) kommer med i PLS-ens symbolkonfigurasjon ved bygg, så HMI-gatewayen på PLS-en kan lese stien, eller også skrive den med `READ_WRITE` (bare når PLS-en har en symbolkonfigurasjon).

  ```
  Valve AT %Q* : BOOL;                       (* i funksjonsblokken Pump *)
  VAR_CONFIG
      Res0.Main.P1.Valve AT %QX0.3 : BOOL;
      Res0.Main.P1.Limit : INT := 40;
  END_VAR
  ```
- Typene er beskrevet under [[DATATYPES]], [[ARRAY]] og [[TYPE]].
