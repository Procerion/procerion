# Execute i FBD

English: [FBD-EXECUTE.md](FBD-EXECUTE.md).

GUI v0.216.0 har en første Execute-delmengde.

1. Legg Execute fra General-paletten i et network.
2. Koble et BOOL-signal til EN.
3. Velg blokken og åpne egenskapene. Skriv ST-kode i kodefeltet.
4. Deklarer variablene i FBD-programmets vanlige deklarasjonsfelt.
5. Koble ENO videre dersom neste blokk skal følge samme aktivering.

Eksempel på deklarasjoner:

```iecst
VAR
    Count : INT := 0;
END_VAR
```

Eksempel på Execute-kode:

```iecst
IF Count < 100 THEN
    Count := Count + 1;
END_IF;
```

Koden kjøres hver scan med EN = TRUE. ENO følger EN; det er ikke en indikator på feilfri kjøring. Ved EN = FALSE kjøres ingen av setningene, og variabelverdiene beholdes. Uttrykk/kall kan fortsatt ha egne feil eller sideeffekter. Koden bruker deklarerte variabler, ikke automatisk opprettede porter eller deklarasjoner.

Første utgave støtter tilordninger, kall og IF. POU-/type-/variabeldeklarasjoner, pragmer, RETURN og løkker støttes ikke inne i Execute. Innholdet er begrenset til 16 KiB. Compiler kontrollerer syntaks og typer ved bygg. Kodefeltet har fra v0.218.0 ST-syntaksfarger og lokal linje-/kolonnevisning. Det har ikke egen språktjeneste eller autocomplete ennå.

Genererte kildeområder lar byggefeil peke tilbake til Execute-blokken. Fra v0.217.0 navigerer feil inne i kodeavsnittet til kodefeltet og markerer symbolet ved den lokale feilposisjonen. Kildeinnholdet kontrolleres før navigering, og endret kode før visning avviser gammel markering. Lokal BOOL-forhåndsvisning er deaktivert når diagrammet inneholder Execute.

Verifisering: compiler-integrasjonstest og separat lokal C++-test av generert kode med EN FALSE/TRUE/FALSE over fem manuelle scan. Ingen runtime-opplasting eller fysisk I/O ble brukt.

Fra v0.219.0 bruker kodefeltet samme konservative Enter-innrykk og Tab/Shift+Tab-hjelpere som ST-editoren. Tab rykker inn markerte linjer, og Shift+Tab rykker dem ut. Innrykksendringer kan angres med vanlig Undo. Ingen END_IF eller andre blokkavslutninger opprettes automatisk.

Fra v0.220.0 åpner Open expanded code view en større modal med rulling for lengre kodeavsnitt. Endringer brukes direkte i diagrammet; Close forkaster ingen endringer. Bruk Undo for å reversere. Den store og lille visningen deler kode og angrehistorikk.
