# Signalbuss v1 · låst format

English: [SIGNALBUSS.md](SIGNALBUSS.md).

Status: låst 17.11.2026. Implementert i `crates/bus` (`procerion-bus`). JSON Schema og eksempler
ligger i [`bus/v1/`](bus/v1/). Kontrakttesten `crates/bus/tests/contract.rs` sjekker hvert eksempel
mot skjemaet og mot Rust-koden, og låser byte-plasseringene i dette dokumentet.

Bakgrunn og arkitektur står i [PLS-PROSESSER.md](PLS-PROSESSER.md). Dette dokumentet er
referansen for den som skal lese eller skrive bussen, i Rust eller et annet språk.

## Hva som er låst

| Del | Format | Versjon |
|---|---|---|
| Oppsett (grupper, eiere, signaler) | JSON, `$defs/layout` i skjemaet | `format: 1` |
| Regioner i delt minne | Binært, beskrevet under | `REGION_FORMAT = 1`, magic `PRCBUS\0\x01` |
| Meldinger | JSON, `$defs/message` i skjemaet | v1 |

Endringer som gamle lesere ikke forstår, krever nytt formatnummer. Transporten for meldinger
(avgrensede køer over lokal socket) er ennå ikke laget. Bare formatet er låst.

## Oppsettet

Studio genererer oppsettet fra Signaler-siden og sender det med i deploy. Alle prosessene leser
samme fil.

```json
{
  "format": 1,
  "groups": [
    {
      "name": "Prices",
      "owner": "script.prices",
      "period_ms": 900000,
      "stale_ms": 2700000,
      "signals": [
        { "name": "SpotPriceNow", "type": "REAL" },
        { "name": "Area", "type": "STRING", "length": 8 },
        { "name": "Series", "type": "TABLE", "rows": 48, "columns": [
          { "name": "FromS", "type": "LINT" },
          { "name": "ToS", "type": "LINT" },
          { "name": "Price", "type": "REAL" }
        ] }
      ]
    }
  ]
}
```

| Felt | Regel |
|---|---|
| `name` (gruppe, signal, kolonne) | IEC-identifikator, maks 64 tegn. Unike uten hensyn til store og små bokstaver. |
| `owner` | `runtime`, `motion`, `script` eller `edge`, eventuelt med `.instans` i små bokstaver (`script.prices`). Visu-gatewayen og supervisoren eier aldri en gruppe. |
| `period_ms` | Hvor ofte eieren publiserer, også når ingenting er endret. 1 ms – 24 t. |
| `stale_ms` | Alder før leserne melder `stale`. Fra `period_ms` til 24 t. Studio foreslår 3 × `period_ms`, aldri under 3 runtime-sykluser (`default_stale_ms`). |
| `type` | En av de 16 IEC-typene i plugin-API-et, `STRING` med `length` (1–1024 byte UTF-8), eller `TABLE` med `rows` (1–4096) og `columns` (1–64, IEC-typer eller `STRING`). |
| Grenser | Maks 256 grupper, 1024 signaler per gruppe og 1 MiB data per gruppe. |

## Koding av verdier

Alle tall er little-endian. Bussen avviser big-endian-mål når den bygges.

| Type | Byte | Justering | Koding |
|---|---|---|---|
| `BOOL` | 1 | 1 | 0 eller 1 |
| `SINT`, `USINT`, `BYTE` | 1 | 1 | Toerkomplement / usignert |
| `INT`, `UINT`, `WORD` | 2 | 2 | |
| `DINT`, `UDINT`, `DWORD` | 4 | 4 | |
| `REAL` | 4 | 4 | IEEE 754 binary32 |
| `LINT`, `ULINT`, `LWORD` | 8 | 8 | |
| `LREAL` | 8 | 8 | IEEE 754 binary64 |
| `TIME` | 8 | 8 | Nanosekunder som `i64`, som i plugin-API-et |
| `STRING(n)` | 2 + n | 2 | `u16` lengde i byte, deretter UTF-8, resten nuller |

**Plassering i gruppen.** Signalene ligger i oppsettets rekkefølge. Hvert signal starter på neste
adresse som er delelig med justeringen. Gruppens datastørrelse rundes opp til et multiplum av 8.

**Tabeller** starter på en adresse delelig med 8. De første 4 bytene er antall rader i bruk
(`u32`), så kommer 4 byte null, så `rows` rader. Kolonnene i en rad plasseres etter samme regel som
signalene, og radstørrelsen rundes opp til et multiplum av 8. Rader som ikke er i bruk, er nuller.

Eksempelet over gir: `SpotPriceNow` på 0, `Area` på 4 (2 + 8 byte), `Series` på 16 med rader på
24 byte (`FromS` 0, `ToS` 8, `Price` 16). Datastørrelsen er 16 + 8 + 48 × 24 = 1176 byte.

## Gruppens identitet

Hver gruppe har en identitet: SHA-256 av en kanonisk tekst med én linje per element, avsluttet med
linjeskift:

```
procerion-bus/1
group Prices
owner script.prices
signal SpotPriceNow REAL
signal Area STRING(8)
table Series 48
column FromS LINT
column ToS LINT
column Price REAL
```

Navn skrives slik de står i oppsettet. `period_ms` og `stale_ms` er ikke med, så en endret grense
krever ikke ny region. En skriver eller leser med en annen identitet enn regionen nekter å koble
seg til.

## Regionen i minnet

Hver gruppe har sin egen fil, `<katalog>/<Gruppe>.bus`. På Linux er katalogen
`/dev/shm/procerion-bus/<instans>` (tmpfs, altså minne). Filen er mappet inn i alle prosessene som
bruker gruppen. Leserne mapper den skrivebeskyttet.

```
0     128           128 + S        128 + 2S       128 + 3S
┌─────┬─────────────┬──────────────┬──────────────┐
│ hode│   slot 0    │    slot 1    │    slot 2    │   S = 64 + datastørrelse rundet opp til 64
└─────┴─────────────┴──────────────┴──────────────┘
```

**Hodet** (128 byte):

| Offset | Størrelse | Felt |
|---|---|---|
| 0 | 8 | Magic `PRCBUS\0\x01`. Skrives sist når regionen lages. |
| 8 | 4 | Regionformat, 1 |
| 12 | 4 | Hodestørrelse, 128 |
| 16 | 4 | Antall slots, 3 |
| 20 | 4 | Slotstørrelse S |
| 24 | 4 | Datastørrelse |
| 28 | 4 | `retired`: 1 når regionen er erstattet av et nytt oppsett. Lesere må åpne gruppen på nytt. |
| 32 | 32 | Gruppens identitet (SHA-256) |
| 64 | 4 | `latest`: indeksen til sist fullførte slot (0–2) |
| 68 | 60 | Reservert, null |

**Hver slot** (S byte):

| Offset | Størrelse | Felt |
|---|---|---|
| 0 | 4 | Sekvensnummer. Oddetall mens skriveren holder på. |
| 4 | 4 | Kvalitet fra skriveren: 1 `good`, 2 `bad` |
| 8 | 8 | Generasjon: antall publiseringer siden regionen ble laget. 0 = aldri skrevet. |
| 16 | 8 | Publiseringstid i nanosekunder, `CLOCK_MONOTONIC` |
| 24 | 40 | Reservert, null |
| 64 | | Data |

Alle felt i regionen leses og skrives som 32-bits atomiske ord. Det er trygt på ARMv7 (PFC200) og
på skrivebeskyttede mappinger.

## Skriving og lesing

**Skriveren** (bare én per gruppe, se under):

1. Velg slot `(latest + 1) mod 3`. Skriveren skriver aldri i sloten `latest` peker på.
2. Les sekvensnummeret. Er det oddetall (en tidligere skriver døde her), rund opp til neste
   partall `s`. Skriv `s + 1`. Deretter et release-gjerde.
3. Skriv kvalitet, generasjon, tid og data.
4. Skriv `s + 2` med release.
5. Skriv `latest` med release.

**Leseren**, med høyst 4 forsøk:

1. Les `latest` med acquire, og så sekvensnummeret `s1` i den sloten med acquire. Er det
   oddetall, prøv igjen.
2. Kopier kvalitet, generasjon, tid og data. Deretter et acquire-gjerde.
3. Les sekvensnummeret `s2`. Er `s1 = s2`, er kopien hel. Ellers prøv igjen.

Lykkes ingen av forsøkene, beholder leseren forrige kopi og markerer den som ikke fersk
(`fresh: false`). Leseren venter aldri på skriveren, og skriveren venter aldri på noen.

**Kvaliteten** leseren melder:

| Kvalitet | Når |
|---|---|
| `init` | Generasjon 0. Verdiene er nuller. |
| `stale` | Alder (nå − publiseringstid) over `stale_ms`. Verdiene er de siste publiserte. |
| `bad` | Skriveren publiserte med `bad`. |
| `good` | Ellers. |

Eieren publiserer minst én gang per `period_ms`, også når verdiene er uendret. Det er hjerteslaget:
en skriver som har stoppet, blir `stale` når grensen er nådd.

**Én skriver.** Skriveren holder en eksklusiv fillås på `<Gruppe>.lock` så lenge den lever.
Operativsystemet slipper låsen når prosessen avslutter, også ved krasj. En ny skriver fortsetter fra
sist fullførte versjon, med samme verdier og generasjonsteller.

**Nytt oppsett.** Når regionen allerede finnes med samme identitet, beholdes den. Har den en
annen identitet, og ingen skriver holder låsen, settes `retired` i den gamle filen, og en ny fil
legges på plass med rename. Lesere av den gamle regionen får `Retired` og åpner gruppen på nytt.

## Meldinger

Én forespørsel får nøyaktig ett svar. Maks 64 KiB JSON per melding.

```json
{ "type": "request", "id": 41, "from": "gateway", "to": "runtime", "kind": "alarm.acknowledge", "body": { "hmi": "sone-2" } }
{ "type": "reply", "id": 3, "from": "runtime", "to": "gateway", "correlation": 41, "status": "accepted" }
```

| Felt | Regel |
|---|---|
| `id`, `correlation` | Heltall 0 – 2⁵³ − 1. `id` er unik per avsender. `correlation` er forespørselens `id`. |
| `from`, `to` | En eier (`runtime`, `motion`, `script.x`, `edge.x`), `gateway` eller `supervisor`. Ikke samme prosess. |
| `kind` | Små bokstaver i opptil fire ledd med punktum, maks 64 tegn. Defineres av mottakeren. |
| `body` | JSON-objekt |
| `status`, `reason` | `accepted` eller `rejected`, med valgfri forklaring på maks 1024 byte |

## Bruk fra Rust

```rust
use procerion_bus::{create_all, Layout, Published, Reader, Value, Writer};

let layout = Layout::parse(&std::fs::read_to_string("bus.json")?)?;
create_all(&dir, &layout)?;                         // supervisoren, ved deploy

let mut writer = Writer::open(&dir, &layout, "Prices", "script.prices")?;
writer.publish(Published::Good, |p| p.set("SpotPriceNow", Value::Real(1.25)))?;

let mut reader = Reader::open(&dir, &layout, "Prices")?;
let sample = reader.read()?;                        // quality, age_ms, generation, fresh
let price = sample.values(reader.layout()).get("SpotPriceNow")?;
```

## Testet

- Enhetstester for oppsett, koding, regioner og meldinger.
- Kontrakttest mot skjemaet og eksemplene, og låste byte-plasseringer.
- Flere prosesser: en leser i én prosess og en skriver i en annen gjør 20 000 publiseringer
  med 32 felt. Ingen halve versjoner, og generasjonen går aldri bakover. En skriver som dør midt i en
  publisering, etterlater siste hele versjon, og en ny skriver tar over. En andre skriver blir avvist
  mens den første lever.
- Kjørt på Windows (utvikling). Linux-delene (`CLOCK_MONOTONIC`, `/dev/shm`, at åpne lesere får
  `Retired`) er kompilert og sjekket med clippy for Linux, men ikke kjørt ennå. Det gjøres på
  PFC200 eller en Linux-maskin.
