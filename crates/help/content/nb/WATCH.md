---
title: Watch og force
category: studio
keys:
---
Watch viser verdiene til programmets variabler mens det kjører på kontrolleren. Force overstyrer en verdi for testing, for eksempel for å simulere en inngang.

## Lese verdier

- Bygg og last opp programmet først, så Studio kjenner variablene.
- Les verdier løpende (bare lesing) oppdaterer verdiene hele tiden; Les én gang tar ett øyeblikksbilde.
- Watch viser variablene du har valgt, og starter tom. Søk i feltet øverst på navn eller type, og velg med Enter eller klikk. Velg variabler … åpner et vindu for å legge til mange på én gang.
- I et program (ST, FBD, Ladder, SFC) eller en variabelliste: høyreklikk en variabel og velg Legg til i Watch eller Legg til i scope.
- Liste → Legg til variablene i det åpne programmet tar hele programmet. × i raden tar variabelen ut igjen. Listen lagres med prosjektet.
- Kurven i raden viser de siste avlesningene. Dra variabelen over i skopet for å ta den opp i hver syklus; lappen som følger pekeren, sier om den kan slippes der.
- Endrede verdier fremheves. Hold musen over en verdi for å se den forrige.
- Online-verdiene i et åpent program leses først, uten å endre Watch-listen. Har programmet flere variabler enn runtimen leser om gangen, får listen plassen som er igjen.

## Force

- Kryss av for Tillat force for denne tilkoblingen. Bryteren er av igjen etter en ny tilkobling eller opplasting.
- Høyreklikk en verdi, velg Force verdi …, skriv inn ny verdi og bekreft.
- En forcet variabel beholder verdien til den frigis, også når Studio kobles fra. Frigi frigir én variabel, Frigi alle frigir alle.
- Kobler du til, fra eller laster opp mens verdier er forcet, kommer det først en advarsel; gjør du det igjen, utføres det. Et nytt program i Procerion Runtime starter uten force.
- Hver force og frigivelse logges med tid, bruker og verdi.
- STRING-variabler (Procerion Runtime v0.9 og nyere) vises som tekst og kan skrives og forces: skriv teksten som den er, eller som IEC-literal i enkle anførselstegn ('It$'s', $N for ny linje). Høyst 126 byte.

## Oppskrifter

Legg til objekt → Recipe Manager … under en PLS gir en oppskriftsdefinisjon: rader er variabler, kolonner er oppskrifter (sett med verdier).

- Legg til variabler … velger fra siste bygg; en verdi sjekkes mot variabelens type mens du skriver.
- Skriv i en oppskrifts kolonne setter PLS-ens variabler til verdiene én gang, etter en bekreftelse. Det er vanlig skriving, ikke force: programmet kan endre dem igjen. En tom verdi blir stående. Høyst 64 verdier tas mellom to scan, så de neste 64.
- Les henter PLS-ens verdier inn i oppskriften; Les fra PLS-en som ny oppskrift lager en ny kolonne.
- Eksporter CSV… og Importer CSV… går til og fra et regneark (semikolon, første rad Variable;Type;Comment;oppskrifter).
- Hver verdi som skrives, logges med tid, bruker og verdi, som ved force.

### Oppskrifter på PLS-en

Med **På PLS-en** følger oppskriftene programmet til PLS-en (Procerion-runtime v0.60.0 eller nyere), og programmet laster og lagrer dem selv, også uten Studio. Ved bygging deklarerer Studio fire INT-variabler i valgt program (det første tasken kaller, om ikke et annet er valgt), for en definisjon som heter Beer:

- `Recipe_Beer_Load`: sett den til nummeret på en oppskrift (1, 2, … i kolonnenes rekkefølge), så skriver runtimen oppskriftens verdier mellom to scan.
- `Recipe_Beer_Save`: sett den til nummeret på en oppskrift, så lagrer runtimen programmets verdier av variablene i den oppskriften, i en fil på PLS-en som omstart og opplasting beholder.
- `Recipe_Beer_Loaded`: oppskriften som ble lastet sist.
- `Recipe_Beer_Status`: 1 lastet, 2 lagret, −1 ingen slik oppskrift, −2 ikke skrevet, −3 ikke lagret.

Runtimen setter Load og Save tilbake til 0 når den er ferdig, så sett dem én gang (på en flanke), ikke i hvert scan. En verdi programmet har lagret, lastes til prosjektet gir den samme verdien en ny verdi: den siste endringen vinner. **Hent fra PLS-en** tar verdiene PLS-en laster nå, inn i oppskriftene i Studio.

I et HMI velger du definisjonen under **Oppskrifter** i en parameterliste (Visu Designer → Parametre). Studio legger rader først i listen og holder dem i takt: **Last oppskrift** og **Lagre i oppskrift**, der operatøren velger oppskrift etter navn, og oppskriften som er lastet og statusen. Lagring overskriver oppskriften på PLS-en straks. Med HMI-gatewayen på PLS-en må skriving være slått på.

## Merknader

- Force overstyrer programmet og inngangene. Bruk det bare på et anlegg der det er trygt.
- Ikke alle runtimer støtter force; Studio viser hva den tilkoblede kan.
- Se også [[GETTING_STARTED]].
