//! Ready data sources for common services: a weather forecast from MET Norway or Open-Meteo,
//! a pollen forecast, the sea level and electricity prices. An example makes the whole source,
//! adds the library whose block takes the series, and declares and calls the blocks in the
//! program the data sources write into.

use crate::data_sources::{price_series_values, time_series_values, Source};
use crate::device_view::Generated;
use crate::Studio;

/// The library of `FB_TIME_SERIES`.
pub const DATA_SERIES: (&str, &str) = ("org.procerion.library.data.series", "0.1.0");
/// The library of `FB_PRICE_SERIES`.
pub const ENERGY_PRICES: (&str, &str) = ("org.procerion.library.energy.prices", "0.1.0");

/// The pointers of one series in the answer.
#[derive(Clone, Copy, Debug)]
pub enum Fields {
    /// Times and values: an array (JSON pointer) and a field in each element (empty: the
    /// element itself), the same array for both or two parallel ones.
    Time {
        times: (&'static str, &'static str),
        values: (&'static str, &'static str),
        interpolate: bool,
    },
    /// Periods with a price: one array, the start, end and price fields.
    Price {
        array: &'static str,
        start: &'static str,
        end: &'static str,
        price: &'static str,
    },
}

/// One block the example fills.
#[derive(Clone, Copy, Debug)]
pub struct Series {
    /// After the prefix: `Temperature` gives `WeatherTemperature`.
    pub name: &'static str,
    pub fields: Fields,
    /// What the values are, with the unit (a comment in the declaration).
    pub what: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct Example {
    pub key: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// The source's name and the start of the block names.
    pub prefix: &'static str,
    pub url: &'static str,
    pub interval_s: u32,
    pub days: u8,
    pub join: &'static str,
    pub time_zone: &'static str,
    /// Variables in the address: (name, declaration without the name).
    pub inputs: &'static [(&'static str, &'static str)],
    pub series: &'static [Series],
    pub library: (&'static str, &'static str),
}

const COORDINATES: &[(&str, &str)] = &[
    (
        "Latitude",
        ": REAL := 59.91; (* degrees north, at most 4 decimals in the address *)",
    ),
    ("Longitude", ": REAL := 10.75; (* degrees east *)"),
];

const fn met(details: &'static str, interpolate: bool) -> Fields {
    Fields::Time {
        times: ("/properties/timeseries", "/time"),
        values: ("/properties/timeseries", details),
        interpolate,
    }
}

const fn hourly(field: &'static str, interpolate: bool) -> Fields {
    Fields::Time {
        times: ("/hourly/time", ""),
        values: (field, ""),
        interpolate,
    }
}

pub const EXAMPLES: &[Example] = &[
    Example {
        key: "met",
        name: "Weather forecast (MET Norway)",
        description: "Temperature, wind, air pressure and precipitation for the next nine days from api.met.no, for Latitude and Longitude in the program: hourly at first, then every six hours. Precipitation per hour is given for the first days only; the other points have no value.",
        prefix: "Weather",
        url: "https://api.met.no/weatherapi/locationforecast/2.0/compact?lat={Latitude}&lon={Longitude}",
        interval_s: 1800,
        days: 1,
        join: "",
        time_zone: "",
        inputs: COORDINATES,
        series: &[
            Series { name: "Temperature", fields: met("/data/instant/details/air_temperature", true), what: "air temperature [°C]" },
            Series { name: "Wind", fields: met("/data/instant/details/wind_speed", true), what: "wind speed [m/s]" },
            Series { name: "Pressure", fields: met("/data/instant/details/air_pressure_at_sea_level", true), what: "air pressure at sea level [hPa]" },
            Series { name: "Rain", fields: met("/data/next_1_hours/details/precipitation_amount", false), what: "precipitation in the hour [mm]" },
        ],
        library: DATA_SERIES,
    },
    Example {
        key: "open-meteo",
        name: "Weather forecast (Open-Meteo)",
        description: "Temperature, wind, air pressure and precipitation for three days, hour by hour, from api.open-meteo.com, for Latitude and Longitude in the program. Free for non-commercial use; see open-meteo.com for the terms.",
        prefix: "Weather",
        url: "https://api.open-meteo.com/v1/forecast?latitude={Latitude}&longitude={Longitude}&hourly=temperature_2m,wind_speed_10m,surface_pressure,precipitation&wind_speed_unit=ms&timeformat=unixtime&forecast_days=3",
        interval_s: 1800,
        days: 1,
        join: "",
        time_zone: "",
        inputs: COORDINATES,
        series: &[
            Series { name: "Temperature", fields: hourly("/hourly/temperature_2m", true), what: "air temperature at 2 m [°C]" },
            Series { name: "Wind", fields: hourly("/hourly/wind_speed_10m", true), what: "wind speed at 10 m [m/s]" },
            Series { name: "Pressure", fields: hourly("/hourly/surface_pressure", true), what: "air pressure at the surface [hPa]" },
            Series { name: "Rain", fields: hourly("/hourly/precipitation", false), what: "precipitation in the hour before [mm]" },
        ],
        library: DATA_SERIES,
    },
    Example {
        key: "pollen",
        name: "Pollen forecast (Open-Meteo, Europe)",
        description: "Birch, grass, alder and mugwort pollen for three days, hour by hour, from the Open-Meteo air quality service (CAMS, Europe only), for Latitude and Longitude in the program. Out of season the service gives no value.",
        prefix: "Pollen",
        url: "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={Latitude}&longitude={Longitude}&hourly=birch_pollen,grass_pollen,alder_pollen,mugwort_pollen&timeformat=unixtime&forecast_days=3",
        interval_s: 3600,
        days: 1,
        join: "",
        time_zone: "",
        inputs: COORDINATES,
        series: &[
            Series { name: "Birch", fields: hourly("/hourly/birch_pollen", false), what: "birch pollen [grains/m³]" },
            Series { name: "Grass", fields: hourly("/hourly/grass_pollen", false), what: "grass pollen [grains/m³]" },
            Series { name: "Alder", fields: hourly("/hourly/alder_pollen", false), what: "alder pollen [grains/m³]" },
            Series { name: "Mugwort", fields: hourly("/hourly/mugwort_pollen", false), what: "mugwort pollen [grains/m³]" },
        ],
        library: DATA_SERIES,
    },
    Example {
        key: "sea-level",
        name: "Sea level and tide (Open-Meteo)",
        description: "The sea level above mean sea level for three days, hour by hour, from the Open-Meteo marine service, for Latitude and Longitude in the program: tide and weather together, from a model with a coarse grid. Not for navigation; the official tide tables come from the national mapping authority.",
        prefix: "Sea",
        url: "https://marine-api.open-meteo.com/v1/marine?latitude={Latitude}&longitude={Longitude}&hourly=sea_level_height_msl&timeformat=unixtime&forecast_days=3",
        interval_s: 3600,
        days: 1,
        join: "",
        time_zone: "",
        inputs: COORDINATES,
        series: &[Series {
            name: "Level",
            fields: hourly("/hourly/sea_level_height_msl", true),
            what: "sea level above mean sea level [m]",
        }],
        library: DATA_SERIES,
    },
    Example {
        key: "prices",
        name: "Electricity prices (hvakosterstrommen.no)",
        description: "Today's and tomorrow's spot prices for Norway, hour by hour, for PriceArea in the program (NO1 … NO5), in NOK per kWh without grid tariff and taxes. Tomorrow's prices come at about 13:00.",
        prefix: "Prices",
        url: "https://www.hvakosterstrommen.no/api/v1/prices/{date:YYYY/MM-DD}_{PriceArea}.json",
        interval_s: 3600,
        days: 2,
        join: "",
        time_zone: "CET-1CEST,M3.5.0,M10.5.0/3",
        inputs: &[("PriceArea", ": STRING[8] := 'NO3'; (* NO1 … NO5 *)")],
        series: &[Series {
            name: "",
            fields: Fields::Price {
                array: "",
                start: "/time_start",
                end: "/time_end",
                price: "/NOK_per_kWh",
            },
            what: "spot price [NOK/kWh]",
        }],
        library: ENERGY_PRICES,
    },
];

impl Example {
    /// The block names with `prefix`.
    pub fn blocks(&self, prefix: &str) -> Vec<String> {
        self.series
            .iter()
            .map(|s| format!("{prefix}{}", s.name))
            .collect()
    }

    /// A prefix none of whose blocks, nor its clock, is declared already: `Weather`, then
    /// `Weather2` ….
    pub fn free_prefix(&self, declared: &std::collections::HashSet<String>) -> String {
        let taken = |prefix: &str| {
            self.blocks(prefix)
                .iter()
                .chain(std::iter::once(&format!("{prefix}Now")))
                .any(|name| declared.contains(&name.to_ascii_uppercase()))
        };
        let mut n = 1;
        loop {
            let prefix = if n == 1 {
                self.prefix.to_owned()
            } else {
                format!("{}{n}", self.prefix)
            };
            if !taken(&prefix) {
                return prefix;
            }
            n += 1;
        }
    }

    /// The source, named after the prefix, with the values into the blocks of the program
    /// instance `instance` (a path with a dot is not the program's own).
    pub fn source(&self, instance: &str, prefix: &str, name: &str) -> Source {
        let mut source = Source::new(name);
        source.url = self.url.into();
        source.interval_s = self.interval_s;
        source.days = self.days;
        source.join = self.join.into();
        source.time_zone = self.time_zone.into();
        source.values = self
            .series
            .iter()
            .zip(self.blocks(prefix))
            .flat_map(|(series, block)| {
                let block = if instance.is_empty() {
                    block
                } else {
                    format!("{instance}.{block}")
                };
                match series.fields {
                    Fields::Time { times, values, .. } => {
                        time_series_values(&block, times.0, times.1, values.0, values.1)
                    }
                    Fields::Price {
                        array,
                        start,
                        end,
                        price,
                    } => price_series_values(&block, array, start, end, price),
                }
            })
            .collect();
        source
    }

    /// The declarations and the calls for the program.
    pub fn code(&self, prefix: &str) -> Generated {
        let clock = format!("{prefix}Now");
        let mut declarations: Vec<(String, String)> = self
            .inputs
            .iter()
            .map(|(name, rest)| ((*name).to_owned(), format!("{name} {rest}")))
            .collect();
        declarations.push((
            clock.clone(),
            format!(
                "{clock} : LINT; (* UTC_SECONDS() for the blocks of {} *)",
                self.prefix
            ),
        ));
        let mut first = vec![format!("{clock} := UTC_SECONDS();")];
        for (series, block) in self.series.iter().zip(self.blocks(prefix)) {
            let kind = match series.fields {
                Fields::Time { interpolate, .. } => {
                    first.push(if interpolate {
                        format!("{block}(Now := {clock}, Interpolate := TRUE);")
                    } else {
                        format!("{block}(Now := {clock});")
                    });
                    "FB_TIME_SERIES"
                }
                Fields::Price { .. } => {
                    first.push(format!("{block}(Now := {clock});"));
                    "FB_PRICE_SERIES"
                }
            };
            declarations.push((
                block.clone(),
                format!("{block} : {kind}; (* {} *)", series.what),
            ));
        }
        Generated {
            declarations,
            first,
            last: Vec::new(),
            libraries: Default::default(),
        }
    }
}

/// Where an example's declarations go: Main of the device, or a program object in ST.
enum Target {
    Main,
    Object(usize),
}

impl Studio {
    /// «From an example …» on the web sources: the source, the library and the code.
    pub(crate) fn apply_data_example(&mut self, device: usize, key: &str) -> String {
        let tr = crate::i18n::tr;
        let format = crate::i18n::format;
        let Some(example) = EXAMPLES.iter().find(|e| e.key == key) else {
            return String::new();
        };
        let Some(settings) = self.instances[device].runtime.data_sources.clone() else {
            return String::new();
        };
        let device_id = self.instances[device].id;
        let calls = self.instances[device].runtime.task.entries();
        let program = settings.program_among(&calls).unwrap_or("").to_owned();
        let target = if program.is_empty() || program.starts_with('@') {
            Target::Main
        } else {
            match self.objects.iter().position(|o| {
                o.owner == Some(device_id) && o.name.eq_ignore_ascii_case(&program)
            }) {
                Some(i) if self.objects[i].language == crate::objects::Language::St => {
                    Target::Object(i)
                }
                _ => {
                    return format(
                        "{}: the example declares its blocks in an ST program; choose one under Program.",
                        &[&program],
                    )
                }
            }
        };
        let text = match target {
            Target::Main => self.source.clone(),
            Target::Object(i) => self.objects[i].source.clone(),
        };
        let declared = crate::knx_setup::declared_names(&text);
        let prefix = example.free_prefix(&declared);
        let mut name = prefix.clone();
        let mut n = 2;
        while settings
            .sources
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(&name))
        {
            name = format!("{prefix}{n}");
            n += 1;
        }

        // The library first: without it the program does not build.
        let before = self.active_device;
        self.active_device = Some(device_id);
        let mut notes = Vec::new();
        let base = crate::start_screen::catalogue_base();
        let (id, version) = example.library;
        if self.library_version_in_target(id).is_none() {
            match crate::library_view::catalogue_package(&base, id, version)
                .and_then(|package| self.add_library_with_requirements(&package, &base))
            {
                Ok(_) => {}
                Err(error) => {
                    self.active_device = before;
                    return format("The library could not be added: {}", &[tr(&error)]);
                }
            }
        }
        self.active_device = before;

        let code = example.code(&prefix);
        match crate::device_view::apply(&text, &code) {
            Ok(Some(after)) => match target {
                Target::Main => self.source = after,
                Target::Object(i) => self.objects[i].source = after,
            },
            Ok(None) => {}
            Err(error) => notes.push(tr(&error).to_owned()),
        }
        let instance = settings
            .instance(&calls)
            .unwrap_or_else(|| self.instances[device].runtime.task.instance.clone());
        let source = example.source(&instance, &prefix, &name);
        if let Some(settings) = self.instances[device].runtime.data_sources.as_mut() {
            settings.sources.push(source);
            self.data_view.select_last_source(settings.sources.len());
        }
        self.project_dirty = true;
        self.dirty_checked = None;
        let mut message = format(
            "{} added: the source {}, the blocks {} in {}.",
            &[
                tr(example.name),
                &name,
                &example.blocks(&prefix).join(", "),
                if program.is_empty() || program.starts_with('@') {
                    "Main"
                } else {
                    &program
                },
            ],
        );
        for note in notes {
            message.push(' ');
            message.push_str(&note);
        }
        message
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_sources::evaluate;

    fn answer(file: &str) -> serde_json::Value {
        serde_json::from_str(file).unwrap()
    }

    /// The pointers of each example find their values in an answer shaped as the service's.
    #[test]
    fn each_example_reads_an_answer_of_its_service() {
        let met = answer(
            r#"{"properties":{"timeseries":[
                {"time":"2026-12-22T11:00:00Z","data":{"instant":{"details":{"air_temperature":-2.1,"wind_speed":1.2,"air_pressure_at_sea_level":1004.6}},"next_1_hours":{"details":{"precipitation_amount":0.4}}}},
                {"time":"2027-01-01T06:00:00Z","data":{"instant":{"details":{"air_temperature":-2.8,"wind_speed":2.1,"air_pressure_at_sea_level":997.3}}}}]}}"#,
        );
        let example = EXAMPLES.iter().find(|e| e.key == "met").unwrap();
        let found = evaluate(
            &example.source("MainInstance", "Weather", "Weather"),
            "Main",
            &met,
        );
        let value = |path: &str| {
            found
                .iter()
                .find(|f| f.path == path)
                .unwrap_or_else(|| panic!("{path}: {found:?}"))
                .value
                .clone()
        };
        assert_eq!(
            value("MainInstance.WeatherTemperature.Times[1]").unwrap(),
            "1797937200"
        );
        assert_eq!(
            value("MainInstance.WeatherTemperature.Values[2]").unwrap(),
            "-2.8"
        );
        assert_eq!(value("MainInstance.WeatherTemperature.Count").unwrap(), "2");
        assert_eq!(value("MainInstance.WeatherRain.Values[1]").unwrap(), "0.4");
        // The six-hour point has no next_1_hours: no value, NaN in the program.
        assert!(value("MainInstance.WeatherRain.Values[2]")
            .unwrap()
            .contains("NaN"));

        let hourly = answer(
            r#"{"hourly":{"time":[1797897600,1797901200],"temperature_2m":[1.5,2.5],"wind_speed_10m":[3,4],"surface_pressure":[1000,1001],"precipitation":[0,0.2],
                "birch_pollen":[null,null],"grass_pollen":[0,1],"alder_pollen":[0,0],"mugwort_pollen":[0,0],"sea_level_height_msl":[0.31,0.42]}}"#,
        );
        for key in ["open-meteo", "pollen", "sea-level"] {
            let example = EXAMPLES.iter().find(|e| e.key == key).unwrap();
            let found = evaluate(
                &example.source("MainInstance", example.prefix, example.prefix),
                "Main",
                &hourly,
            );
            assert!(found.iter().all(|f| f.value.is_ok()), "{key}: {found:?}");
            let times = format!(
                "MainInstance.{}.Times[2]",
                example.blocks(example.prefix)[0]
            );
            assert!(
                found
                    .iter()
                    .any(|f| f.path == times && f.value.as_deref() == Ok("1797901200")),
                "{key}: {found:?}"
            );
        }

        let prices = answer(
            r#"[{"NOK_per_kWh":0.71,"time_start":"2026-12-22T00:00:00+01:00","time_end":"2026-12-22T01:00:00+01:00"}]"#,
        );
        let example = EXAMPLES.iter().find(|e| e.key == "prices").unwrap();
        let found = evaluate(
            &example.source("MainInstance", "Prices", "Prices"),
            "Main",
            &prices,
        );
        assert!(found.iter().all(|f| f.value.is_ok()), "{found:?}");
        assert!(found
            .iter()
            .any(|f| f.path == "MainInstance.Prices.StartTime[1]"
                && f.value.as_deref() == Ok("1797894000")));
    }

    #[test]
    fn every_example_is_a_valid_source() {
        for example in EXAMPLES {
            let mut settings = crate::data_sources::Settings::default();
            settings
                .sources
                .push(example.source("MainInstance", example.prefix, example.prefix));
            assert!(
                settings.problems().is_empty(),
                "{}: {:?}",
                example.key,
                settings.problems()
            );
            let code = example.code(example.prefix);
            assert_eq!(code.first.len(), example.series.len() + 1);
        }
    }

    #[test]
    fn a_second_example_of_the_same_kind_gets_names_of_its_own() {
        let example = EXAMPLES.iter().find(|e| e.key == "met").unwrap();
        let declared = ["WEATHERTEMPERATURE".to_owned()].into_iter().collect();
        assert_eq!(example.free_prefix(&declared), "Weather2");
        assert_eq!(example.free_prefix(&Default::default()), "Weather");
    }

    /// From the menu: the library, the declarations and calls in Main, and the source.
    #[test]
    fn an_example_adds_the_library_the_code_and_the_source() {
        let mut studio = crate::template_ev_charging::studio();
        let device = 0;
        let before = studio.instances[device]
            .runtime
            .data_sources
            .as_ref()
            .unwrap()
            .sources
            .len();
        let message = studio.apply_data_example(device, "met");
        assert!(message.contains("WeatherTemperature"), "{message}");
        let names: Vec<_> = studio.objects.iter().map(|o| o.name.as_str()).collect();
        assert!(names.contains(&"FB_TIME_SERIES"), "{names:?}");
        assert!(
            studio
                .source
                .contains("WeatherTemperature : FB_TIME_SERIES;"),
            "{}",
            studio.source
        );
        assert!(studio
            .source
            .contains("WeatherTemperature(Now := WeatherNow, Interpolate := TRUE);"));
        assert!(studio.source.contains("Latitude : REAL := 59.91;"));
        let settings = studio.instances[device]
            .runtime
            .data_sources
            .as_ref()
            .unwrap();
        assert_eq!(settings.sources.len(), before + 1);
        assert_eq!(settings.sources.last().unwrap().name, "Weather");
        assert!(settings.problems().is_empty(), "{:?}", settings.problems());
        // Again: names of its own, the library not twice.
        let message = studio.apply_data_example(device, "met");
        assert!(message.contains("Weather2Temperature"), "{message}");
        assert_eq!(
            studio
                .objects
                .iter()
                .filter(|o| o.name == "FB_TIME_SERIES")
                .count(),
            1
        );
        // The project builds with both.
        let built = studio.configured_build_source().unwrap();
        assert!(built.contains("Weather2Rain : FB_TIME_SERIES;"));
    }

    /// The program with two examples builds and runs on the Procerion runtime: the blocks are
    /// called, and without an answer they are not valid.
    #[test]
    #[ignore = "needs PROCERION_COMPILER and PROCERION_ZIG"]
    fn a_program_with_examples_runs_on_the_procerion_runtime() {
        let mut studio = crate::template_ev_charging::studio();
        studio.apply_data_example(0, "met");
        studio.apply_data_example(0, "pollen");
        let built = studio.configured_build_source().unwrap();
        let values = crate::sfc::tests::run_native(
            &built,
            3,
            "MAININSTANCE.WEATHERNOW,MAININSTANCE.WEATHERTEMPERATURE.VALID,MAININSTANCE.POLLENBIRCH.POINTS",
        );
        assert!(
            values["MAININSTANCE.WEATHERNOW"].as_i64().unwrap() > 1_790_000_000,
            "{values}"
        );
        assert_eq!(values["MAININSTANCE.WEATHERTEMPERATURE.VALID"], false);
        assert_eq!(values["MAININSTANCE.POLLENBIRCH.POINTS"], 0);
    }

    /// Each example against its real service (needs the internet): every value is found, and
    /// the series have points.
    #[test]
    #[ignore = "fetches from the internet"]
    fn each_example_fetches_from_its_service() {
        let values: std::collections::BTreeMap<String, String> = [
            ("Latitude", "59.91"),
            ("Longitude", "10.75"),
            ("PriceArea", "NO3"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        for example in EXAMPLES {
            let source = example.source("MainInstance", example.prefix, example.prefix);
            let tested = crate::data_sources::test_fetch(
                &source,
                "MainInstance",
                &values,
                &Default::default(),
            )
            .unwrap_or_else(|e| panic!("{}: {e}", example.key));
            assert_eq!(tested.http_status, 200, "{}", example.key);
            let bad: Vec<_> = tested.values.iter().filter(|f| f.value.is_err()).collect();
            assert!(bad.is_empty(), "{}: {bad:?}", example.key);
            let count = tested
                .values
                .iter()
                .find(|f| f.path.ends_with(".Count"))
                .and_then(|f| f.value.as_ref().ok())
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0);
            assert!(count >= 24, "{}: {count} points", example.key);
            eprintln!("{}: {count} points, {} bytes", example.key, tested.bytes);
        }
    }
}
