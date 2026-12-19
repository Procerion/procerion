---
title: TYPE (strukturer og oppramstyper)
category: declarations
keys: TYPE, END_TYPE, STRUCT, END_STRUCT
---
`TYPE` definerer egne datatyper: oppramstyper med navngitte verdier og strukturer som samler flere variabler i én.

## Syntaks

```
TYPE
    E_Navn : (Verdi1, Verdi2, Verdi3);
    ST_Navn : STRUCT
        Medlem : Type;
    END_STRUCT;
END_TYPE
```

## Eksempel

{{example TYPE}}

## Merknader

- Medlemmer i en struktur leses og skrives med punktum: `Pump.Speed := 50.0;`.
- Oppramstyper gjør [[CASE]]-setninger lette å lese.
- Typedefinisjonene står foran programmene som bruker dem, eller i et eget objekt.
- En struktur kan gi hvert medlem sin plass, for et telegram eller en kommunikasjonsbuffer: `Head AT %B0 : INT;`. En variabel av typen på en byteadresse har da hvert medlem på den adressen pluss sin egen (Procerion-runtimen; i VAR i et PROGRAM eller i VAR_GLOBAL). %W, %D og %L teller 2, 4 og 8 byte, og et medlem må starte på et helt antall av sin egen størrelse.

  ```
  TYPE Telegram : STRUCT
      Head AT %B0 : INT;
      Ready AT %X2.1 : BOOL;
      Value AT %D1 : DINT;
  END_STRUCT; END_TYPE

  Rx AT %IB8 : Telegram;      (* Head %IW4, Ready %IX10.1, Value %ID3 *)
  ```
