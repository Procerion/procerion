---
title: Data sources
category: studio
keys: UTC_SECONDS, FB_TIME_SERIES
---
Data sources let the PLC fetch values from web services: electricity prices, weather forecasts, setpoints from a building system. The PLC fetches each address with HTTP GET, reads the answer as JSON and writes the values you pick into program variables. It needs the Procerion Runtime (v0.65.0 or newer).

## Setting up

- Add object → Data Sources … on a PLC. The data sources appear in the project tree under the PLC.
- Give each source a name, the address (http:// or https://) and how often it is fetched (10 s to 24 h).
- Under Values, pick each value with a JSON pointer: `/price` is the field price, `/data/0/value` the field value of the first element of the array data. An empty pointer takes the whole answer.
- Choose the variable it goes into with «…» after a build, or write its name. A name without a dot is a variable of the program; `GVL.Price` is a global variable.
- With Elements above 0, an array in the answer fills an array variable: element i goes to index First + i, Field picks a value inside each element, and Length into gets the number of elements the answer had. Missing elements become 0.

## Dates and variables in the address

With runtime v0.93.0 or newer the PLC fills in placeholders in the address at each fetch, in the path and the query only:

- `{date:YYYY-MM-DD}`: today's date. `YYYY`, `YY`, `MM`, `DD`, `hh`, `mm` and `ss` are replaced, other characters stay. `{date+1:…}` is tomorrow, `{date-1:…}` yesterday.
- `{Area}`: the value of a variable of the program (a name without a dot is the program's own), read just before the fetch.
- `{secret:Key}`: a secret on the PLC, for a service that wants its key in the query.
- Time zone: the PLC's own clock, or a zone chosen for the source (the PLC often runs in UTC).
- Days: a source can fetch the same address for several days in a row. Each `{date…}` moves one day for each, and the arrays of the answers are joined into one (Join at picks the array; empty is the whole answer). A later day the server does not have yet (HTTP 404) is left out, so Length into tells how many elements came.

Electricity prices for today and tomorrow from hvakosterstrommen.no, one element per hour:

```
https://www.hvakosterstrommen.no/api/v1/prices/{date:YYYY/MM-DD}_{PriceArea}.json
```

with Days 2, Time zone Norway, and a `PriceArea : STRING := 'NO3';` in the program. Tomorrow's prices come at about 13:00; an interval of 3600 s finds them within the hour. «Add price series …» with an empty array and the fields `/time_start`, `/time_end` and `/NOK_per_kWh` fills an `FB_PRICE_SERIES` (see Price series).

## In the program

For each source, Studio declares three variables in the program (the first one a task calls, or the one you choose):

- `Data_<Name>_Status : INT`: 0 OK, 1 waiting for the first fetch, −1 no connection, −2 the server answered with an error, −3 the answer was too big, −4 not JSON, −5 a value was missing or did not fit, −6 a secret is missing on the PLC, −7 a variable could not be written.
- `Data_<Name>_Age : DINT`: seconds since the last good fetch, −1 before it. Use it to fall back to a safe value when the data grows old.
- `Data_<Name>_Fetch : BOOL`: set it to TRUE to fetch now; the runtime sets it back to FALSE.

A failed fetch keeps the old values. The runtime fetches on a thread of its own, never in a scan, so a slow server never delays the program.

```
IF Data_Prices_Status <> 0 OR Data_Prices_Age > 7200 THEN
    Price := 1.0; (* no fresh price: assume an expensive hour *)
END_IF
```

## MQTT brokers

With runtime v0.66.0 or newer the PLC can also take values from an MQTT broker (MQTT 3.1.1), for example from sensors, another system or a home automation server.

- Under MQTT brokers, add a broker with its address: `mqtt://broker:1883`, or `mqtts://broker:8883` with TLS. A user name and the name of a secret for the password are optional; the password is saved as a secret on the PLC, never in the project.
- Add the topics to subscribe. `+` stands for one level of the topic and `#` (last) for the rest: `plant/+/temperature`, `plant/#`. QoS 1 makes the broker send each message until the PLC has taken it.
- Each topic has its values, picked with JSON pointers as above. A message that is not JSON is taken as text: with an empty pointer it fills a STRING, or a number or TRUE/FALSE written as text.
- The PLC stays connected, subscribes again after each new connection and tries again after 1 s, then after up to 30 s when the broker is gone.

For each broker Studio declares `Mqtt_<Name>_Status : INT` (0 connected and subscribed, −1 no connection, −8 the broker refused the connection or a topic, the other codes as for web sources) and `Mqtt_<Name>_Age : DINT` (seconds since the last message, −1 before it). Age into on a topic gives a DINT of your own the seconds since that topic's last message. The values of the last good message stay when the connection is lost.

### Publishing

With runtime v0.67.0 or newer a broker can also publish program variables. Under Publish, give each a topic without wildcards and the variable. The PLC publishes the value as text (a number, `true`/`false`, or the STRING itself) when it changes, at most once per «At most every», and again after «Again every» when that is not 0. After each new connection every value is published once. Retain makes the broker keep the last value for those who subscribe later. A status topic gets `online` (retained) while the PLC is connected, and the broker puts `offline` there when the connection is lost. A broker may only publish and have no topics to subscribe. When the PLC has a Symbol Configuration, MQTT may publish only variables it lists (reading is enough): the build stops until they are there («Add what MQTT publishes»), and runtime v0.77.0 or newer refuses a package that publishes others.

## Home Assistant

**Add object → Extension on the PLC … → Home Assistant** sets up Home Assistant in its own window
(the tree row «Home Assistant» under the PLC opens it again). Set the broker's address to the MQTT
broker Home Assistant uses (often the Mosquitto add-on). What you change in the window comes into the
project at once; the entities appear by themselves under the MQTT integration, as one device, after
the next upload. **Remove Home Assistant from this PLC …** in the window takes it out of the project.

**Find on the network** (and a new setup by itself) asks the local network by multicast DNS, as a
printer is found: a broker that announces itself, and Home Assistant, whose host is offered when a
broker answers on port 1883 there (the Mosquitto add-on does not announce itself). **Use** takes
the IP address, since the PLC does not always find `.local` names; give that computer a fixed
address in the router. The search does not cross routers.

Right-click a variable in the ST editor, the symbols panel or Watch and choose **Show in Home
Assistant**: the window opens with the variable as a new entity (named from its comment), or shows
the entity that already has it.

- **+ From the program …** suggests an entity for each of the program's own and global variables
  after a build; **Add all** takes them all. The comment names it and gives the unit:
  `Temp : REAL; (* Living room [°C] *)` becomes the sensor «Living room» in °C with the class
  temperature.
- **Kind**: a sensor or binary sensor only shows; a switch, number, select and button can be set
  from Home Assistant. A button writes TRUE; the program sets it back to FALSE.
- **+ Thermostat** is a room: its temperature, the setpoint Home Assistant sets (within min–max),
  and optionally heating (shown as heating/idle) and on/off.
- What Home Assistant sets is checked against the type and the limits before the program gets it,
  and each command is a line in the PLC's log.
- The status topic is the device's availability: when the PLC is gone, the entities show
  *unavailable*.
- With a symbol configuration, what Home Assistant shows must be readable and what it sets
  writable.
- Home Assistant is an extension that runs on the PLC beside the runtime (runtime v0.79.0 or
  newer). Studio installs it on the PLC with the upload, the first time and when its package is
  newer.

## Apple Home

**Add object → Extension on the PLC … → Apple Home** makes the PLC a HomeKit bridge, set up in its
own window (the tree row under the PLC opens it again). After the next upload the Home app on an
iPhone, iPad or Mac on the same network finds the bridge by itself: **+ → Add accessory → More
options …**, choose the bridge and type the **setup code** the window shows. The Home app says the
accessory is not certified (the bridge is not part of Apple's MFi programme); add it anyway.

- **Kind**: a switch, outlet, light (with brightness) or fan is set from the Home app; a
  temperature, humidity, light, contact, motion or leak sensor only shows. **+ Thermostat** is a
  room: its temperature, the setpoint the Home app sets (within the range), and optionally heating
  and on/off. A window covering has its position and the wanted position.
- **+ From the program …** and **Show in Apple Home** on a variable work as for Home Assistant: a
  BOOL becomes a switch, a number a sensor whose kind the comment's unit gives (`[°C]`, `[%]`,
  `[lx]`).
- What the Home app sets is checked against the type and the range before the program gets it.
  The **id** names the accessory in the Home app; keep it, or the accessory comes again as a new one.
- **New code** gives a new setup code for pairing again; a paired Home app keeps working.
  **Forget all pairings …** makes the PLC forget every Home app at the next upload.
- The bridge listens on port 51826 (TCP) and announces itself by multicast DNS (UDP 5353); a
  firewall on the PLC must let both through. It does not cross routers.
- With a symbol configuration, what the Home app shows must be readable and what it sets writable.
- Apple Home is an extension that runs on the PLC beside the runtime (runtime v0.79.0 or newer).

## EV chargers (OCPP)

**Add object → Extension on the PLC … → OCPP central system** makes the PLC an OCPP 1.6 central
system for EV chargers, set up in its own window. Each charger has an **id** (the charge point id
it names itself with) and variables in the program: what the program sets (the **current limit**
in A, **Start** and **Stop** as rising edges) and what the charger gives (connected, status, car
plugged in, charging, power, meter, session, current, voltage, transaction, id tag, error code,
whether the limit was taken). **Standard names** names them `Ev1_LimitA`, `Ev1_Status` …, and
**Copy the declarations** gives them as ST to paste into the program.

- In the charger's OCPP settings (for a Vestel EVC04 in its web configuration) the central
  system's address is `ws://<the PLC's IP address>:8887/ocpp`, and the charge point id the one in
  the setup; some chargers want the id at the end of the address.
- The limit goes to the charger as a charging profile in amperes when it changes and after each
  connection; below 6 A it is 0, a pause. **Status** is 0 Available, 1 Preparing, 2 Charging,
  3 suspended by the charger, 4 suspended by the car, 5 Finishing, 7 Unavailable, 8 Faulted, and −1
  when the charger is not connected.
- **Who may charge**: every card and app, or only the id tags in the list; a start from the program
  always may.
- A password (OCPP security profile 1) is a secret on the PLC: give its name in the setup and save
  it under **Secrets on the PLC**; the same password goes into the charger. Without one, anyone on
  the network who knows a charger's id can act as it.
- The central system listens on port 8887 (TCP) without TLS; keep the chargers on a network of
  their own. With a symbol configuration, the limit, Start and Stop must be readable and the rest
  writable.
- OCPP is an extension that runs on the PLC beside the runtime (runtime v0.79.0 or newer). Power
  sharing between several chargers and the house is done in the program, for example with
  `FB_EV_POWER_ALLOCATION` from the library Energy EV.

## Series: forecasts, measurements and prices

With runtime v0.68.0 or newer a time in the answer, such as `2026-12-09T13:00:00+01:00` or `2026-12-09T12:00:00Z`, becomes seconds since 1970-01-01 in UTC when the variable is an integer type (LINT, or DINT); a Unix time is already in that form. `UTC_SECONDS()` gives the PLC's clock in the same form, as LINT. A time without an offset is taken as UTC. With runtime v0.94.0 or newer, null in a REAL or LREAL, or a field missing in an array element that goes into a REAL or LREAL, is NaN: no value. For other types it stops the fetch, as before.

«Add series …» under the values of a web source or an MQTT topic fills a block from an array in the answer:

- **Time series**: `FB_TIME_SERIES` from the library Data Series, up to 192 points with a time and a value, for weather, pollen, sea level and other forecasts or measurements. Times and values come from one array of objects (the same array twice with a field each, as MET Norway's `/properties/timeseries` with `/time` and `/data/instant/details/air_temperature`) or from two parallel arrays (Open-Meteo's `/hourly/time` and `/hourly/temperature_2m`, fields empty). The block gives `Value` now and `ValueAhead` at Now + Ahead (held, or in a straight line with Interpolate), and `Minimum`, `Maximum`, `Mean` and `Sum` over Window from now. Points without a value are left out (`HasValue`, `Samples`).
- **Price periods**: `FB_PRICE_SERIES` from the library Energy Prices, up to 192 periods with start, end and price, and `FB_PRICE_OPTIMIZER` for charging in the cheapest periods before a deadline.

Both blocks check each new series and keep the last approved one when a new one is wrong; `Valid` is TRUE only while the series holds Now, so an old forecast never passes for a new one.

```
Now := UTC_SECONDS();
Temperature(Now := Now, Interpolate := TRUE, Window := T#12h);
Frost := Temperature.Samples > 0 AND Temperature.Minimum < 0.0;
Prices(Now := Now);
Charging(Series := Prices, Now := Now, EnergyNeeded := 20.0, Power := 11.0, ChargeBelow := 0.0);
```

### Ready examples

«From an example …» beside «+ Source» makes the whole source, adds the library, and declares and calls the blocks in the program chosen at the top (with names of their own when the names are taken):

| Example | Blocks | Service |
| --- | --- | --- |
| Weather forecast (MET Norway) | WeatherTemperature, WeatherWind, WeatherPressure, WeatherRain | api.met.no, nine days, for Latitude and Longitude |
| Weather forecast (Open-Meteo) | the same | api.open-meteo.com, three days |
| Pollen forecast (Open-Meteo, Europe) | PollenBirch, PollenGrass, PollenAlder, PollenMugwort | air-quality-api.open-meteo.com |
| Sea level and tide (Open-Meteo) | SeaLevel | marine-api.open-meteo.com; model values, not for navigation |
| Electricity prices (hvakosterstrommen.no) | Prices | two days, for PriceArea |

Check the terms of each service. MET Norway wants to know who asks: the runtime sends the User-Agent procerion-runtime with its version, and the example fetches every 30 minutes. Open-Meteo is free for non-commercial use. The official Norwegian tide tables (Kartverket) come as XML, which data sources do not read.

The template **EV charging with electricity prices** puts prices together with a charging plan and an OCPP charger (see `templates/15-ev-charging/README.md`).

## Secrets

- An API key never stands in the project file. Give the header (for example `Authorization`) the kind Secret on the PLC, the name of the secret and a prefix such as `Bearer `.
- Connect to the PLC and save the secret under Secrets on the PLC. The runtime keeps it in a file only it can read; Studio can set and remove a secret but never read it back, and its value is never logged.

## Testing

- Fetch now from Studio fetches the address from your PC and shows the values the PLC would write, before anything is uploaded. A secret typed for the test is used once and not kept.
- When connected, On the PLC shows each source's status, the last good fetch, the HTTP status and the number of fetches.

The PLC needs a route to the internet and a DNS server for addresses with names. Redirects are not followed: use the address the server sends you to.
