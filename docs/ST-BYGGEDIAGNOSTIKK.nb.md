# Byggediagnostikk · GUI v0.114.0

English: [ST-BYGGEDIAGNOSTIKK.md](ST-BYGGEDIAGNOSTIKK.md).

## Før kompilering

En konservativ lokal kontroll fanger deklarasjoner som mangler datatype etter
kolon, initialverdi etter := eller semikolon før END_VAR. Den gjelder VAR,
VAR_GLOBAL, VAR_INPUT, VAR_OUTPUT, VAR_IN_OUT, VAR_TEMP og VAR_EXTERNAL.
Komplekse STRUCT-deklarasjoner overlates til compileren for å unngå falske funn.

Eksempel:

    VAR_GLOBAL
        Enable : BOOL := FALSE;
        Motor :
    END_VAR

Bygget stoppes før compilerstart med GVL:3:5, «Missing datatype after ':'».
Linje og kolonne avhenger av det faktiske innrykket. ST-editorens «ST checks»
viser også funnet, med klikkbar navigasjon og F8/Shift+F8.

## Under kompilering

Sammenslått ST inneholder kildeopprinnelse for hvert inkludert objekt. Feil fra
STruC++ oversettes fra samlefilens linjenummer til objekt og opprinnelig linje.
Output viser feilmelding, kildeutdrag og eventuelle compilerforslag, uten en
JavaScript-stacktrace for ordinære ST-feil. En feillenke åpner riktig ST-fane og
flytter markøren til posisjonen. Hvis den aktuelle kildelinjen er endret siden
bygget, brukes ikke lenken til navigasjon; bygg på nytt for oppdaterte funn.

Byggeloggen viser faser for ST-kompilering, debug-kart og pakking. Ved faktisk
compilerkjøring vises også byggemappen og den sammenslåtte Main.st, slik at
feilsituasjonen kan undersøkes i ettertid. Interne toolchain- og systemfeil
beholder rå detaljer. FBD-feil som oppdages før ST-generering følger fortsatt
FBD-editorens egne meldinger; generert ST er ikke kartlagt tilbake til blokker.

Dette er ingen full parser eller LSP. Typing, uttrykk og øvrig syntaks valideres
av compileren. Ingen runtime er startet, stoppet eller oppdatert som del av
kontrollen eller testene.
