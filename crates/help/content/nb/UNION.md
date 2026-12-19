---
title: UNION (felles lagring)
category: declarations
keys: UNION, END_UNION
---
En `UNION` er en type der alle medlemmene deler samme minne. Det samme bitmønsteret kan leses som ulike typer, for eksempel to Modbus-registre som en `REAL`.

## Syntaks

```
TYPE U_Navn : UNION
    Medlem1 : Type1;
    Medlem2 : Type2;
END_UNION; END_TYPE
```

## Eksempel

{{example UNION}}

## Merknader

- Alle medlemmene starter på byte 0, og typen er like stor som det største medlemmet. Byte-rekkefølgen er little-endian, som på PLS-en: `Words[0]` er de laveste 16 bitene av `Value`.
- Et medlem er en elementær type (BOOL, heltall, bitmønster, REAL/LREAL) eller en `ARRAY` av en slik med faste grenser. Strenger, strukturer og funksjonsblokker kan ikke være medlemmer.
- Ett medlem kan ha en startverdi, for eksempel `Bits : DWORD := 16#3F800000;`.
- Les og skriv ett element om gangen: `Register.Words[1]`, ikke hele tabellen. Bitadresser som `Register.Bits.%X3` og en union som utgang (`=>`) gir en feil med linjenummer.
- En union kan stå i en struktur, en tabell, en funksjonsblokk og i VAR_GLOBAL.
- UNION krever Procerion-runtimen. OpenPLC bygger med STruC++ 0.7.0, og Studio stopper bygget med en forklaring. I Watch vises unionen som bytene den består av.
- Se også [[TYPE]] og [[BYTE_ORDER]].
