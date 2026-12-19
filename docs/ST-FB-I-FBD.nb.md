# ST-funksjonsblokker i FBD · GUI v0.211.0

English: [ST-FB-I-FBD.md](ST-FB-I-FBD.md).

Første versjon støtter lokale FUNCTION_BLOCK-objekter på samme enhet som
FBD-programmet. Grensesnittet kommer fra kompilatorens analyse av ST-koden.
Interne VAR-felt blir ikke porter. Det er ingen separat manuelt vedlikeholdt
portfil.

## Bruk

1. Opprett et Function block-objekt med ST som språk på ønsket enhet.
2. Skriv en gyldig FUNCTION_BLOCK med VAR_INPUT og én VAR_OUTPUT. Som eksempel
   kan du åpne `examples/st/Accumulator.st` i dette objektet; objektet bør hete Accumulator.
3. Åpne et FBD-program på samme enhet. Velg Project blocks → Refresh project blocks
   i paletten. Dette kjører offline analyse av ST-avhengighetene, uten PLS-kontakt.
4. Dra blokken fra paletten til et network, eller velg den og klikk for å plassere.
   Du kan også åpne `examples/fbd/project-fb-instances.toml` med Open diagram
   etter at Accumulator-objektet er opprettet. Det viser to uavhengige instanser.
5. Koble inngangene og utgangen. Navnene og typene kommer fra ST-deklarasjonene.
   Hver plassering får egen FB-instans og egen tilstand i generert ST.
6. Dobbeltklikk i blokkens kropp for å åpne ST-objektet.

Portene kan være BOOL eller INT. Første versjon støtter 0–16 innganger og
nøyaktig én utgang. VAR_IN_OUT, flere utganger, strukturer, arrays, DINT/REAL
og eksterne bibliotekpakker støttes ikke i denne paletten ennå. Uegnede
FB-grensesnitt vises som forklaring i stedet for plasserbare blokker.

## Endret grensesnitt og lagring

Diagrammet lagrer referanse til ST-objektet og en kopi av det analyserte
grensesnittet. Implementasjonen ligger bare i ST-objektet, som tas med én gang
i samlet byggkilde. Refresh kreves etter endring av ST-avhengigheter og etter
prosjektåpning. En pågående analyse starter ingen bygging eller opplasting.

Ved endring av portnavn, rekkefølge eller typer avvises bygg med gammel
instansdefinisjon. Ingen koblinger flyttes automatisk. I denne første versjonen
må du oppdatere paletten og erstatte berørte diagraminstanser manuelt.
Forhåndsvisning i editoren kjører ikke brukerens ST-kode; bruk runtime Watch
for faktiske verdier.

Instansens visningsnavn inngår i det genererte instansnavnet, sammen med
network-/blokk-ID. To plasseringer deler ikke interne variabler. Timering,
retentiv tilstand og runtime-restart er ikke dekket av den lokale testen.

## Verifikasjon

Tester dekker porttyper, lesbart diagramformat, named arguments i ST og
GUI-dra-og-slipp. Integrasjonstesten
`user_fb::tests::real_analyzed_fb_can_build_two_independent_fbd_instances`
bruker installert lokal språktjeneste og compiler, og avviser grensesnittendring.
Den skriver USER_FB_PACKAGE. Separat lokal kjøretest kan bruke utpakket pakke
med `scripts/run-native-check.mjs` og `scripts/user-fb-native-harness.cpp`.
Ingen av testene kobler til en PLS.

Bibliotekpakking med versjon, avhengigheter, installasjon og oppdatering er
neste arkitektursteg etter at portmodellen er utvidet. Denne funksjonen er
lokale prosjektblokker, ikke en ferdig bibliotekforvalter.

Den separate kjøretesten er gjennomført: første instans økte med 1 per scan og
andre med 2, gjennom fem manuelle scans. Dette verifiserer uavhengig tilstand i
generert kode, ikke oppførsel på OpenPLC-runtime.
