# Enhetsvisning i Studio

English: [DEVICE-VIEW.md](DEVICE-VIEW.md).

Mål: PLS-er og koblere vises slik de henger sammen, med en enhetsvisning i stil med TIA Portal
(«Device view» med enhetsoversikt). Mapping av I/O skjer ved å skrive et variabelnavn og velge
type; «Sett inn i Main» lager deklarasjonene. Main er stedet mappingene bor: tabellen leser
tilbake hvilke variabler Main allerede har på hver adresse.

## Steg 1 – Studio 0.991.0 (gjort)

- **Prosjekttreet** (alle enheter, fra 0.992.0): «Enhetsvisning» med stasjonene under – PLS-en
  selv og hver 750-362-kobler – så KNX (bare Procerion-runtimen) og Tilkobling. Det gamle
  modultreet (Devices / Remote I/O) ligger under «Avansert (OpenPLC-I/O)». For OpenPLC-enheter
  står «I/O-konfigurasjon (OpenPLC)» synlig, fordi OpenPLC mapper fjern-I/O gjennom egne
  Modbus-slaver med andre adresser; enhetsvisningen varsler om det og lar ikke Main endres der.
  0.991.0 viste enhetsvisningen bare for Procerion-enheter, så prosjekter med OpenPLC-enhet
  (som Blink) fant den ikke.
- **Stasjoner:** PLS-ens egne K-bus-moduler (`local_io`, prosjektskjema 15: kontroller, moduler,
  oppgitte størrelser) og koblerne (`remote_io`). Begge bruker samme adresseberegning
  (`io_addresses::layout`): ordmoduler først i plassrekkefølge, så de digitale bitene pakket.
- **Racken:** kontroller/kobler først, så modulene. Studio tegner modulene selv med fargekode
  (DI gul, DO rød, AI grønn, AO blå, komplekse lilla). Er WAGO I/O-Check installert, brukes
  bildene derfra (kontrollerens eget bilde, generiske modulbilder); de leses fra installasjonen
  og blir aldri kopiert eller delt. Klikk velger modul. Verktøylinjen: legg til modul (liste
  over kjente artikler eller fritt artikkelnummer), flytt, fjern; for koblere «Les fra kobleren»
  (modulliste 0x2030 og størrelser) med avvik per plass og «Bruk kobleren sin modulliste».
  Navn, IP:port og Unit redigeres i hodet; runtime-oppsettet kan kopieres.
- **Enhetsoversikt** med typevalg per rad:
  - digital kanal: `BOOL`
  - de digitale områdene byte for byte: `BYTE`, eller `WORD` fra en partallsbyte
    (`Inputs AT %IW16 : WORD`)
  - analog kanal: `INT`, `UINT`, `WORD` eller **REAL (skalert)** med rå- og ingeniørområde:
    `Level_Raw AT %IW0 : INT;`, `Level : REAL;` og skaleringslinjen først i programmet (innganger)
    eller sist (utganger)
  - komplekse moduler: `ARRAY OF BYTE`, eller **Blokk** for 750-643 (`FB_MPBUS`), 753-647
    (`FB_DALI_EASY`) og 750-652 (`FB_SERIAL_24`): begge byteområdene, instansen og kallet
    `Damper(Inputs := Damper_In, Outputs := Damper_Out, Enable := TRUE);` først i programmet.
    Meldingen sier hvilke bibliotek blokkene trenger.
  - rader Main allerede har en variabel på, viser navnet og typen («i Main»)
- Generert kode er kompilert med STruC++ (skalering, WORD-område og MP-Bus-blokk).
- Ikke klikket gjennom i GUI-et ennå; tegning av alle stasjoner er kjørt i test.

## Steg 2a – Studio 0.993.0 (gjort)

- **Nettverksvisning:** «Enhetsvisning» i treet (eller «Nettverk» øverst i fanen) viser PLS-en
  øverst, Ethernet-linjen og koblerne under den, med navn, IP-adresse, Unit og en miniatyr av
  racken (én strek per modul i typefargen). Koblere uten IP-adresse er merket. Klikk på en boks
  åpner stasjonen; «+ Kobler 750-362» legger til en ny. Stasjonene i treet åpner hver sin stasjon.
- **Struktur per modul:** velg en digital eller analog modul i racken, gi strukturen et navn og
  trykk «Sett inn som struktur». Studio lager datatypen (`ST_750_466`, én post per kanal) som
  DUT-objekt under enheten hvis den mangler, og legger inn hjelpevariabler på adressene
  (`Tank_AI1 AT %IW0 : INT;`), strukturen (`Tank : ST_750_466;`) og kopieringen: innganger først
  i programmet (`Tank.AI1 := Tank_AI1;`), utganger sist (`Pump_DO1 := Pump.DO1;`). STruC++ godtar
  ikke en direkte adresse som mål for en tilordning, og digitale moduler er ikke byte-justert,
  derfor hjelpevariablene. Komplekse moduler mappes som byteområde eller blokk. Kompilert med
  STruC++.

## Steg 2b – Studio 0.994.0, runtime v0.5.1, adapter v0.4.2, plugin-API v1.10 (gjort)

- **K-bus-tabellen fra PFC-en:** runtimen sender modultabellen den leste ved oppstart i statusen
  (`Snapshot.io`). «Les fra enheten» på PLS-stasjonen ber om status og bygger modullisten med
  samme regler som for kobleren (prosjektmoduler som passer, beholdes; digitale moduler får en kode
  ut fra bitene). Moduler Studio ikke har størrelse for (750-650 på 4 eller 6 byte) får størrelsen
  runtimen melder. «Bruk enhetens modulliste» legger listen inn i prosjektet.
- **Adressesjekk:** Studio sammenligner startadressen og størrelsen til hver modul med
  forskyvningene i runtimens tabell og viser avvik per plass. Testet med labnodens 29 moduler: alle
  stemmer, både i enhetstesten og mot den ekte 750-8212 gjennom adapteren.

## Steg 2c – Studio 0.995.0, runtime v0.6.0, adapter v0.4.3 (gjort)

- **Adresseområde per kobler** (prosjektskjema 16): nye koblere hos Procerion-enheter får eget
  område, fra byte 1000, 2000 osv. Adressene i oversikten flyttes dit (`%IX32.0` blir
  `%IX1032.0`, `%IW3` blir `%IW503`). Område 0 betyr at kobleren er runtimens egen I/O-kilde
  (`"io": {"kind": "modbus"}` i runtime.json) og deler adresser med PLS-ens egne moduler; knappen
  «Gi eget område» flytter den. Det var grunnen til at 750-8212 → 750-362 ikke virket: runtimen
  hadde én I/O-kilde, og begge stasjonene brukte adresser fra byte 0.
- **Ved deploy** legger Studio `io.json` i programpakken med koblerne som har eget område, og
  stopper bygget med en forklaring når en mangler IP-adresse eller områdene overlapper (PLS-ens
  egne moduler må få plass før første kobler).
- **«Sett inn i»**: Main, en av enhetens GVL-er eller en ny GVL (standard `IO_PLS`, `IO_R1`).
  Deklarasjonene går dit; skalering, blokkall og strukturkopiering er kode og legges i Main.
  Tabellen leser tilbake fra Main og alle enhetens GVL-er og viser hvor variabelen bor. STruC++
  tar lokaliserte `VAR_GLOBAL` med i variabeltabellen, så de vises i Watch.
- **Standardnavn** har prefiks per kobler (`R1_S1_DI1`), så navnene ikke kolliderer med PLS-ens
  egne (`S1_DI1`).
- **Watch** holder så mange variabler som runtimen leser om gangen (`max_symbols`, 512 for
  Procerion-runtimen, 64 for OpenPLC).

- **Bekreftet i Studio 21.11.2026** (Blink, enheten `procerion_pfc200`): kobleren fikk område
  1000, variablene ble satt inn i GVL-en `IO_R1`, og etter bygg og deploy til 750-8212 fulgte DO1
  på plass 3 på 750-362 DI1 på plass 1, med K-bus i bruk samtidig.

## Steg 2d – Studio 0.996.0 (gjort)

- **Flytting av deklarasjoner:** når en koblers adresseområde endres (tallfeltene eller «Gi eget
  område»), husker Studio det gamle området og viser «Området er endret fra %IB0/%QB0: N
  deklarasjoner bruker de gamle adressene» med «Flytt deklarasjonene» og «Behold». Flyttingen
  gjelder Main og alle enhetens GVL-er og beholder navnene. Fra et område over 0 flyttes alt
  innenfor koblerens gamle byte. Fra område 0 (delt med PLS-ens egne moduler) flyttes bare
  deklarasjoner med Studios kommentar for kobleren (`(* slot 1 750-400 DI1 *)`); andre på
  koblerens adresser uten slik kommentar listes som ikke flyttet. Er en ny adresse i bruk, flyttes
  ingenting og kollisjonene vises. Blokkens `_Out`-linje har nå også kommentar.
- **Trendvisningen** i Watch (Studio 0.997.0) har samme grense som Watch: 512 variabler for
  Procerion-runtimen, 64 for OpenPLC. Variabler fra en kobler etter de 64 første kan plottes.

## Steg 2e – Studio 0.998.0, runtime v0.7.0, adapter v0.4.4, plugin-API v1.11 (gjort)

- **Koblerens modulliste gjennom runtimen:** runtimen leser modullisten (0x2030–0x2033) og
  størrelsene (0x1022–0x1025) hver gang den kobler til en 750-362, og statusen melder den: som
  `io` når kobleren er runtimens egen I/O (område 0), ellers i `remote_io` ved siden av K-bus.
- **«Les gjennom runtimen»** på koblerstasjonen (Procerion-enheter) henter den og viser den som
  «Les fra kobleren»: samme sammenligning med prosjektet og «Bruk kobleren sin modulliste».
  Virker også når PC-en ikke når kobleren (kobleren på PLS-ens eget nett). Studio finner
  kobleren på IP-adressen.
- **Labtest 21.11.2026:** 750-8212 med K-bus og 750-362 i eget område. Statusen meldte koblerens
  ti moduler (2DI, 2DI, 4 × 2DI/2DO, 4DO, 750-466, 750-466, 753-1646) og 256/192 ordbit og 12/12
  digitale bit, det samme som Studios tabell gir.

## Steg 3 – egen enhetskatalog, Studio 0.999.2, katalog v1.0.0 (gjort, først på Forgejo)

- **Repoet `procerion-devices`** (eget repo ved siden av dette): `modules/<artikkel>.toml` med
  navn, type, prosessbilde (kanaler eller byte inn/ut, diagnose), merknad, kilde, Procerion-blokk
  og beskrivelse på nb/en/de/fr; `drawings/<artikkel>.svg` med egne tegninger; `catalog.toml`
  med format, versjon og SHA-256 for hver fil; `tools/build.mjs` tegner manglende tegninger og
  skriver manifestet. Formatet står i `FORMAT.md` der. MIT for data og verktøy, CC BY 4.0 for
  tegningene. Ingen WAGO-bilder, -logoer, -beskrivelsesfiler eller -bibliotekkode.
- **Innhold v1.0.0:** de 107 artiklene i den innebygde tabellen, med samme prosessbilder og
  blokker (testen `the_catalog_matches_the_built_in_table` sjekker det mot en utsjekket katalog i
  `PROCERION_DEVICE_CATALOG`). De komplekse modulene har navn og kilde fra de offentlige
  manualene; de enkle har nøytrale navn ut fra prosessbildet («2 DI», «4 DO, diagnose»), uten
  spenning eller måleområde som ikke er sjekket.
- **Studio** (`device_catalog.rs`), «Modulkatalog» i enhetsvisningen (importerte produsentfiler heter
  «Enhetsbeskrivelser», tidligere «Enhetskatalog», fra 0.999.6): adresse og versjon (standard
  `http://git.example.invalid:3000/Procerion/procerion-devices.git`, `v1.0.0`), «Hent katalog» kloner
  taggen med git (`--depth 1`, `core.autocrlf=false`, ingen terminalspørsmål), kontrollerer alle
  filene og flytter den til `.studio/device-catalog/<versjon>` bare når den er gyldig. Ved oppstart
  brukes den hentede versjonen uten nettverk, og den kontrolleres på nytt.
- **Bruk:** `io_addresses::module_kind` og `device_view::block` spør katalogen først; moduler som
  ikke står der, bruker den innebygde tabellen. Racken tegner katalogens tegning før
  I/O-Check-bildet. Valgt modul viser navn, beskrivelse og kilde. «Legg til modul» lister også
  katalogens artikler med navn.
- **Sikkerhet:** bare stiene `modules/75x-nnnn.toml` og `drawings/75x-nnnn.svg`, høyst 2000 filer
  og 64 KiB per fil; modulfilene avviser ukjente felt; blokknavn og bibliotek sjekkes, og ekstra
  inndata i blokkallet må være `, Navn := TRUE/FALSE/tall`; tegningene er bare `svg`, `rect`,
  `circle` og `line` med tall og `#rrggbb`, alt annet gir Studios egen tegning.
- Pushet til Forgejo (`Procerion/procerion-devices`, tag `v1.0.0`).

## Steg 3b – katalogformat 2: produsenter, busser og porter, Studio 0.999.3, katalog v2.0.0 (gjort)

- **Struktur:** `vendors/<produsent>/vendor.toml`, `vendors/<produsent>/devices/<artikkel>.toml`,
  `vendors/<produsent>/drawings/<artikkel>.svg` og `buses/<buss>.toml`. Produsenter: WAGO,
  Phoenix Contact og Weidmüller (de to siste med bakplanene Axioline F, Inline og u-remote, men
  ingen enheter ennå – de legges inn fra produsentenes offentlige dokumenter). Busser:
  `wago-kbus` (bakplan, `layout = "wago-750"`), `modbus-tcp`, `ethercat` og `ethernet`.
- **Koblingsregel:** hver enhet har porter (`[[port]] bus, role`), og bussen sier hvilke roller
  som kobles (`[[link]] upstream, downstream`: head → module, client → server, master →
  slave). En enhet kan henge under en annen når de har en port på samme buss med roller bussen
  kobler. 750-400 (`wago-kbus`/`module`) passer på alle WAGO-hoder med K-bus; 750-362
  (`modbus-tcp`/`server`) henger under 750-8212 (`modbus-tcp`/`client`); en EtherCAT-kobler
  (`ethercat`/`slave`) bare under en EtherCAT-master. `Catalog::link`, `modules_for`.
- **Kategorier:** `controller`, `coupler`, `io-module`, `gateway`, `device`. Bare I/O-moduler
  har `[process]`; kontrollere og koblere kan ha `max_modules` (750-362: 64, fra manualen).
  Bussens `layout` sier hvordan prosessbildet bygges; Studio kjenner `wago-750`. For andre
  bakplan lister og kobler Studio enhetene, men regner ikke adresser før layouten er lagt inn.
- **Studio:** «Legg til modul» viser modulene som passer på stasjonshodets bakplan (med navn);
  valgt modul eller hode viser beskrivelse, kilde og busser (beskrivelsen av bussene som
  hjelpetekst), og en modul som ikke passer på hodets buss får en advarsel. Hodene får
  katalogens tegning. Standardversjon `v2.0.0`; Studio leser bare format 2 (eldre Studio leser
  fortsatt `v1.0.0`).
- Testet i Studio: katalogen hentes og bussene vises riktig.

## Steg 3c – tegninger i ekte størrelse, Studio 0.999.4, katalog v2.1.0 (gjort)

- **SVG-leser** (`device_drawing.rs`): `g`, `defs`, `use`, `path` (M L H V C S Q T Z, ikke buer),
  `polygon`, `polyline`, `ellipse`, `text`, `linearGradient`, `transform` og `style`, i tillegg
  til `rect`, `circle` og `line`. Alt flates ut til trekanter (øreklipping, så konkave omriss
  fylles riktig), linjer og tekst; gradienter deles langs stoppene, så fargene blir eksakte.
  Ukjente elementer (`script`, `image`, `foreignObject`) og `DOCTYPE` avvises; ingenting hentes.
- **Ekte størrelse:** rot-`width` i mm gjør tegningen målriktig. Modulen får husets bredde i
  racket og står inntil naboen; en viewBox som starter til venstre for 0 (hakene) tegnes over
  modulen før. Kortene er 200 punkter høye; rammen vises bare ved peking eller valg.
- **Katalog v2.1.0:** standardtegningene for I/O-moduler er 12 × 100 mm; 750-652 har brukerens
  tegning (hus 12 mm, haker 2,8 mm, gradienter), med klemmene lagt inn der den genererte filen
  hadde `System.Object[]`.
- **Gjenstår:** GitHub når Forgejo-oppsettet er godkjent. Hoder i ekte størrelse (bredder fra
  manualene). Phoenix Contact- og Weidmüller-enheter når manualene ligger i `3rd-party/`;
  layout for Axioline F, Inline og u-remote; koblerne i nettverksvisningen sjekket med `link`;
  750-650 med konfigurerbar størrelse; standardområder for skalering.
