//! CSV files from data loggers and hand-held instruments (Studio 0.999.372) as records for the
//! scope. Every maker writes them in its own way, so the file tells itself what it is: the
//! delimiter, the lines above the table, the names and units, the decimal sign, and the time as
//! one or two columns with the date in any usual order, or as seconds.
use crate::i18n::{format, tr};
use crate::records::{from_scope, Clock, Record};
use plc_runtime_client::certificate::days_from_civil;
use std::path::Path;

const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// The columns shown at first.
const SHOWN: usize = 16;

pub fn read(path: &Path) -> Result<Record, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_BYTES {
        return Err(tr("The file is larger than 256 MiB.").into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let file = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    parse(&decode(&bytes), &file)
}

/// UTF-8 or UTF-16 with its mark, else Windows' Western code page.
fn decode(bytes: &[u8]) -> String {
    let wide = |order: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .chunks(2)
            .filter_map(|b| b.try_into().ok().map(order))
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        _ => {
            let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            match std::str::from_utf8(bytes) {
                Ok(text) => text.to_owned(),
                Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
            }
        }
    }
}

fn split(line: &str, delimiter: char) -> Vec<String> {
    let (mut cells, mut cell, mut quoted) = (Vec::new(), String::new(), false);
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c == delimiter && !quoted => {
                cells.push(std::mem::take(&mut cell).trim().to_owned())
            }
            c => cell.push(c),
        }
    }
    cells.push(cell.trim().to_owned());
    cells
}

/// A number with a decimal point or comma; None for a text.
fn number(text: &str) -> Option<f64> {
    let plain: String = text
        .chars()
        .filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}' | '\''))
        .collect();
    let plain = match (plain.rfind(','), plain.rfind('.')) {
        (Some(comma), Some(point)) if comma > point => plain.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => plain.replace(',', ""),
        (Some(_), None) => plain.replace(',', "."),
        _ => plain,
    };
    let sound = plain.bytes().any(|b| b.is_ascii_digit())
        && plain
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'));
    plain.parse().ok().filter(|_| sound)
}

/// What stands in a cell that holds a moment: the three numbers of a date as written, seconds
/// into the day, and whether it was written with AM or PM.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Moment {
    date: Option<[i64; 3]>,
    /// The first number is a year of four digits.
    year_first: bool,
    slash: bool,
    seconds: Option<f64>,
    twelve: bool,
    utc: bool,
}

fn date(text: &str) -> Option<Moment> {
    let separator = text.chars().find(|c| matches!(c, '.' | '/' | '-'))?;
    let parts: Vec<&str> = text.trim_end_matches(separator).split(separator).collect();
    let sound = |p: &&str| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
    if parts.len() != 3 || !parts.iter().all(sound) || parts[1].len() > 2 {
        return None;
    }
    let year_first = parts[0].len() == 4;
    if !year_first && (parts[0].len() > 2 || !matches!(parts[2].len(), 2 | 4)) {
        return None;
    }
    let n = |i: usize| parts[i].parse().unwrap_or(0);
    Some(Moment {
        date: Some([n(0), n(1), n(2)]),
        year_first,
        slash: separator == '/',
        ..Default::default()
    })
}

fn clock(text: &str) -> Option<Moment> {
    let upper = text.trim().to_ascii_uppercase();
    let (rest, half) = if let Some(rest) = upper.strip_suffix("AM") {
        (rest, Some(0.))
    } else if let Some(rest) = upper.strip_suffix("PM") {
        (rest, Some(12.))
    } else {
        (upper.as_str(), None)
    };
    let (rest, utc) = rest.strip_suffix('Z').map_or((rest, false), |r| (r, true));
    // An offset from UTC stands the same in the whole file: the clock is taken as written.
    let rest = rest.split('+').next().unwrap_or(rest).trim();
    let parts: Vec<&str> = rest.split(':').collect();
    if !(2..=4).contains(&parts.len()) {
        return None;
    }
    let whole = |p: &str| {
        p.parse::<u32>()
            .ok()
            .filter(|_| p.len() <= 2)
            .map(f64::from)
    };
    let (mut hours, minutes) = (whole(parts[0])?, whole(parts[1])?);
    let mut seconds = parts
        .get(2)
        .map_or(Some(0.), |s| number(s).filter(|v| (0. ..61.).contains(v)))?;
    // 12:30:15:250
    if let Some(ms) = parts.get(3) {
        seconds += ms.parse::<u32>().ok()? as f64 / 10_f64.powi(ms.len() as i32);
    }
    if let Some(half) = half {
        hours = hours % 12. + half;
    }
    (hours < 25. && minutes < 60.).then_some(Moment {
        seconds: Some(hours * 3600. + minutes * 60. + seconds),
        twelve: half.is_some(),
        utc,
        ..Default::default()
    })
}

fn moment(text: &str) -> Option<Moment> {
    if let Some(found) = date(text).or_else(|| clock(text)) {
        return Some(found);
    }
    let (first, second) = text.split_once(['T', ' '])?;
    let day = date(first)?;
    let time = clock(second)?;
    Some(Moment {
        date: day.date,
        year_first: day.year_first,
        slash: day.slash,
        ..time
    })
}

/// Days since 1970, when the date exists.
fn day(date: [i64; 3], year_first: bool, month_first: bool) -> Option<i64> {
    let [a, b, c] = date;
    let (year, month, day) = match (year_first, month_first) {
        (true, _) => (a, b, c),
        (false, true) => (c, a, b),
        (false, false) => (c, b, a),
    };
    let year = if year < 100 { year + 2000 } else { year };
    ((1..=12).contains(&month) && (1..=31).contains(&day))
        .then(|| days_from_civil(year, month as u32, day as u32))
}

/// A header's name and unit: `Temp [°C]`, `Temp (°C)`.
fn name_and_unit(header: &str) -> (String, String) {
    for (open, close) in [('[', ']'), ('(', ')')] {
        if let Some((name, unit)) = header.strip_suffix(close).and_then(|h| h.rsplit_once(open)) {
            if unit.chars().count() <= 10 && !name.trim().is_empty() {
                return (name.trim().to_owned(), unit.trim().to_owned());
            }
        }
    }
    (header.trim().to_owned(), String::new())
}

fn is_unit(text: &str) -> bool {
    const UNITS: [&str; 44] = [
        "°C", "°F", "C", "K", "%", "%RH", "%RF", "%rF", "%rH", "RH", "Pa", "hPa", "kPa", "bar",
        "mbar", "V", "mV", "kV", "A", "mA", "W", "kW", "VA", "kVA", "var", "kvar", "Wh", "kWh",
        "Hz", "m/s", "m³/h", "m3/h", "l/s", "l/h", "l/min", "m³", "ppm", "lx", "lux", "dB", "dBA",
        "g/kg", "kg/h", "s",
    ];
    UNITS.contains(&text.trim_matches(['[', ']', '(', ')']).trim())
}

/// What a column of on and off says.
fn on_off(text: &str) -> Option<f64> {
    match text.to_ascii_lowercase().as_str() {
        "on" | "true" => Some(1.),
        "off" | "false" => Some(0.),
        _ => None,
    }
}

/// How the time stands in the table.
enum Time {
    /// The columns of the date and of the time of day; the same when one holds both.
    Clock(Option<usize>, Option<usize>),
    /// A column of numbers, and what one is in seconds.
    Elapsed(usize, f64),
}

/// A column of numbers that is a time by its name, and what one is in seconds.
fn elapsed(header: &str) -> Option<f64> {
    let (name, unit) = name_and_unit(header);
    let name = name.to_lowercase();
    let unit = unit.to_lowercase();
    let words = [
        "time", "tid", "zeit", "temps", "seconds", "sekunder", "sekunden", "elapsed", "secs",
        "sec", "s", "t",
    ];
    if !words
        .iter()
        .any(|w| name == *w || (w.len() > 3 && name.contains(w)))
    {
        return None;
    }
    Some(match unit.as_str() {
        "ms" => 1e-3,
        "µs" | "us" => 1e-6,
        "min" => 60.,
        "h" => 3600.,
        _ if name.contains("ms") => 1e-3,
        _ => 1.,
    })
}

pub fn parse(text: &str, file: &str) -> Result<Record, String> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let nothing = || tr("No table with a time and measurements was found in the file.").to_owned();
    // The delimiter that gives the most rows of the same width; a comma last, since it may be the
    // decimal sign.
    let mut best: Option<(usize, usize, char)> = None;
    for delimiter in [';', '\t', ','] {
        let mut widths = std::collections::HashMap::<usize, usize>::new();
        for line in lines.iter().rev().take(2000) {
            *widths.entry(split(line, delimiter).len()).or_default() += 1;
        }
        if let Some((width, rows)) = widths
            .into_iter()
            .filter(|(w, _)| *w > 1)
            .max_by_key(|(w, n)| (*n, *w))
        {
            if best.is_none_or(|(_, most, _)| rows > most) {
                best = Some((width, rows, delimiter));
            }
        }
    }
    let (width, _, delimiter) = best.ok_or_else(nothing)?;
    let table: Vec<Vec<String>> = lines.iter().map(|l| split(l, delimiter)).collect();
    // A row of the table: a moment or a number in it, and no more texts than those.
    let measured = |row: &Vec<String>| {
        let known = row
            .iter()
            .filter(|c| moment(c).is_some() || number(c).is_some())
            .count();
        let texts = row.iter().filter(|c| !c.is_empty()).count() - known;
        row.len() + 1 >= width
            && known > 0
            && known >= texts
            && (moment(&row[0]).is_some() || number(&row[0]).is_some() || known > texts)
    };
    let first = (0..table.len())
        .find(|i| measured(&table[*i]) && table.get(i + 1).is_none_or(measured))
        .ok_or_else(nothing)?;
    let rows: Vec<&Vec<String>> = table[first..]
        .iter()
        .filter(|r| r.len() + 1 >= width)
        .collect();
    let empty = String::new();
    let cell = |row: &'_ [String], column: usize| row.get(column).cloned().unwrap_or_default();

    // The names stand on the line above the first row, or above a line of units.
    let above = |back: usize| {
        first
            .checked_sub(back)
            .map(|i| &table[i])
            .filter(|r| r.len() + 1 >= width)
    };
    let units = above(1).filter(|r| {
        above(2).is_some()
            && r.iter().filter(|c| is_unit(c)).count() > 0
            && r.iter().filter(|c| !c.is_empty() && !is_unit(c)).count() <= 2
    });
    let names = if units.is_some() { above(2) } else { above(1) };
    let header = |column: usize| names.and_then(|r| r.get(column)).unwrap_or(&empty);

    // The time.
    let all = |column: usize, test: &dyn Fn(Moment) -> bool| {
        let good = rows
            .iter()
            .filter(|r| r.get(column).and_then(|c| moment(c)).is_some_and(test))
            .count();
        good > 0 && good * 10 >= rows.len() * 9
    };
    let has_date = (0..width).find(|c| all(*c, &|m| m.date.is_some()));
    let has_time = (0..width).find(|c| all(*c, &|m| m.seconds.is_some()));
    let time = match (has_date, has_time) {
        (None, None) => {
            let named = (0..width).find_map(|c| elapsed(header(c)).map(|s| Time::Elapsed(c, s)));
            named.ok_or_else(nothing)?
        }
        (date, time) => Time::Clock(date, time),
    };
    // 03/04/2026 is the third of April unless some row or an AM tells otherwise.
    let month_first = match time {
        Time::Clock(Some(column), _) => {
            let mut dates = rows.iter().filter_map(|r| moment(r.get(column)?));
            let clear = dates
                .clone()
                .filter_map(|m| m.date.filter(|_| !m.year_first))
                .find_map(|[a, b, _]| {
                    if a > 12 {
                        Some(false)
                    } else if b > 12 {
                        Some(true)
                    } else {
                        None
                    }
                });
            let twelve = has_time.is_some_and(|c| {
                rows.iter()
                    .take(50)
                    .any(|r| r.get(c).and_then(|t| moment(t)).is_some_and(|m| m.twelve))
            });
            clear.unwrap_or(twelve && dates.any(|m| m.slash))
        }
        _ => false,
    };
    let mut utc = false;
    let mut day_before = (0_i64, f64::MIN);
    let mut seconds_of = |row: &[String]| -> Option<f64> {
        match time {
            Time::Elapsed(column, scale) => number(row.get(column)?).map(|v| v * scale),
            Time::Clock(date, clock) => {
                let of = |column: Option<usize>| {
                    column.map_or(Some(Moment::default()), |c| moment(row.get(c)?))
                };
                let (date, clock) = (of(date)?, of(clock)?);
                utc |= clock.utc;
                let seconds = clock.seconds.unwrap_or(0.);
                let days = match date.date {
                    Some(d) => day(d, date.year_first, month_first)?,
                    None => {
                        // Only a time of day: past midnight is the next day.
                        if seconds + 43_200. < day_before.1 {
                            day_before.0 += 1;
                        }
                        day_before.1 = seconds;
                        day_before.0
                    }
                };
                Some(days as f64 * 86_400. + seconds)
            }
        }
    };
    let mut times: Vec<f64> = Vec::with_capacity(rows.len());
    let mut kept: Vec<&Vec<String>> = Vec::with_capacity(rows.len());
    let mut dropped = 0;
    for row in &rows {
        match seconds_of(row) {
            // Rows of the same second are spread below; a clock set back is not followed.
            Some(t) if times.last().is_none_or(|last| t >= *last) => {
                times.push(t);
                kept.push(row);
            }
            _ => dropped += 1,
        }
    }
    let start = *times.first().ok_or_else(nothing)?;
    // Rows of the same second share the time to the next one, or the usual time after a pause.
    let mut gaps: Vec<f64> = times
        .windows(2)
        .map(|t| t[1] - t[0])
        .filter(|gap| *gap > 0.)
        .collect();
    gaps.sort_by(f64::total_cmp);
    let usual = gaps
        .get(gaps.len().saturating_sub(1) / 2)
        .copied()
        .unwrap_or(1.);
    let mut spread = Vec::with_capacity(times.len());
    let mut at = 0;
    while at < times.len() {
        let same = times[at..].iter().take_while(|t| **t == times[at]).count();
        let step = times
            .get(at + same)
            .map_or(usual, |next| (next - times[at]).min(usual));
        spread.extend((0..same).map(|n| times[at] - start + step * n as f64 / same as f64));
        at += same;
    }

    // The measurements: columns that are mostly numbers, or on and off.
    let time_columns = match time {
        Time::Elapsed(column, _) => [Some(column), None],
        Time::Clock(date, clock) => [date, clock],
    };
    let mut channels = Vec::new();
    for column in (0..width).filter(|c| !time_columns.contains(&Some(*c))) {
        let filled = kept
            .iter()
            .filter(|r| r.get(column).is_some_and(|c| !c.is_empty()));
        let (mut texts, mut numbers, mut switches) = (0, 0, 0);
        for row in filled {
            match (number(&row[column]), on_off(&row[column])) {
                (Some(_), _) => numbers += 1,
                (_, Some(_)) => switches += 1,
                _ => texts += 1,
            }
        }
        let (mut name, mut unit) = name_and_unit(header(column));
        if unit.is_empty() {
            unit = units
                .and_then(|r| r.get(column))
                .filter(|u| is_unit(u))
                .map(|u| u.trim_matches(['[', ']', '(', ')']).trim().to_owned())
                .unwrap_or_default();
        }
        // The number of the row measures nothing.
        let counter = channels.is_empty()
            && [
                "no", "no.", "nr", "nr.", "#", "id", "index", "record", "sample", "n°",
            ]
            .contains(&name.to_lowercase().as_str());
        if numbers + switches == 0 || texts > numbers + switches || counter {
            continue;
        }
        if name.is_empty() {
            name = format("Column {}", &[&(column + 1).to_string()]);
        }
        let switch = switches > numbers;
        let values = kept.iter().map(|r| {
            let text = cell(r, column);
            if switch {
                on_off(&text).or_else(|| number(&text)).unwrap_or(f64::NAN)
            } else {
                number(&text).unwrap_or(f64::NAN)
            }
        });
        channels.push((
            name,
            if switch { "BOOL" } else { "REAL" }.to_owned(),
            unit,
            values.collect(),
        ));
    }
    if channels.is_empty() {
        return Err(nothing());
    }
    let mut record = from_scope(file, spread, channels, Vec::new());
    record.format = "CSV".into();
    record.missing += dropped;
    if matches!(time, Time::Clock(Some(_), _)) {
        record.trigger_ns = Some((start * 1e9).round() as i64);
        record.clock = Clock::Unknown;
        record.zone = utc.then_some(0);
    }
    for (n, wave) in record.waves.iter_mut().enumerate() {
        wave.visible = n < SHOWN;
    }
    for (n, state) in record.states.iter_mut().enumerate() {
        state.visible = n < SHOWN;
    }
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave<'a>(record: &'a Record, name: &str) -> &'a crate::records::Wave {
        record
            .waves
            .iter()
            .find(|w| w.name == name)
            .unwrap_or_else(|| {
                panic!(
                    "{name} in {:?}",
                    record.waves.iter().map(|w| &w.name).collect::<Vec<_>>()
                )
            })
    }

    #[test]
    fn a_european_logger_with_a_preamble() {
        let text = "Logger;TL-3\nSerial;12345\n\nDate;Time;Supply air [°C];Extract (°C);Fan\n28.12.2026;23:59:58;18,5;21,0;ON\n28.12.2026;23:59:59;18,6;---;ON\n29.12.2026;00:00:00;-0,5;21,2;OFF\n";
        let record = parse(text, "log.csv").unwrap();
        assert_eq!(record.times, [0., 1., 2.]);
        let supply = wave(&record, "Supply air");
        assert_eq!(
            (supply.unit.as_str(), supply.values.as_slice()),
            ("°C", [18.5, 18.6, -0.5].as_slice())
        );
        assert!(wave(&record, "Extract").values[1].is_nan());
        assert_eq!(record.states[0].values, [true, true, false]);
        // 2026-12-28 23:59:58
        assert_eq!(record.trigger_ns, Some(1_798_502_398_000_000_000));
    }

    #[test]
    fn an_american_logger_with_a_column_of_numbers_and_the_same_second_twice() {
        let text = "No.,Time,\"Pressure, duct (Pa)\",Humidity\r\n1,12/28/2026 11:59:59 AM,101.5,40\r\n2,12/28/2026 11:59:59 AM,102.5,41\r\n3,12/28/2026 12:00:00 PM,103,42\r\n4,12/28/2026 12:00:00 PM,103,43\r\n5,12/28/2026 1:00:00 PM,103,43\r\n";
        let record = parse(text, "log.csv").unwrap();
        assert_eq!(record.times, [0., 0.5, 1., 1.5, 3601.]);
        assert_eq!(record.waves.len(), 2);
        assert_eq!(wave(&record, "Pressure, duct").unit, "Pa");
        assert_eq!(wave(&record, "Humidity").values, [40., 41., 42., 43., 43.]);
    }

    #[test]
    fn a_line_of_units_iso_time_and_tabs() {
        let text = "Timestamp\tUL1\tP\n\tV\tkW\n2026-12-28T10:00:00.250Z\t230.1\t1.5\n2026-12-28T10:00:00.750Z\t230.2\t1.6\n";
        let record = parse(text, "x").unwrap();
        assert!((record.times[1] - 0.5).abs() < 1e-6);
        assert_eq!(record.zone, Some(0));
        assert_eq!(wave(&record, "UL1").phase, Some(1));
        // The scope's records keep a unit without its prefix.
        assert_eq!(
            (
                wave(&record, "P").unit.as_str(),
                wave(&record, "P").values[0]
            ),
            ("W", 1500.)
        );
    }

    #[test]
    fn seconds_and_a_time_of_day_past_midnight() {
        let record = parse("Time [ms],Value\n0,1\n20,2\n40,3\n", "x").unwrap();
        assert!((record.times[2] - 0.04).abs() < 1e-12 && record.trigger_ns.is_none());
        let record = parse("Tid;Verdi\n23:59:30;1\n00:00:30;2\n", "x").unwrap();
        assert_eq!(record.times, [0., 60.]);
        // What the scope exports itself.
        let record = parse(
            "seconds,\"MAIN.SPEED\",\"MAIN.RUN\"\r\n0.000000000,0,0\r\n0.010000000,0.5,1\r\n",
            "x",
        )
        .unwrap();
        assert_eq!(record.times, [0., 0.01]);
        assert_eq!(record.waves.len(), 2);
    }

    #[test]
    fn what_is_no_log_is_said_so() {
        for text in ["", "hello", "a;b\nc;d\n", "Name;Value\nX;1\nY;2\n"] {
            assert!(parse(text, "x").is_err(), "{text}");
        }
        assert_eq!(decode(b"\xFF\xFEa\0;\0"), "a;");
        assert_eq!(decode(b"\xB0C"), "°C");
        assert_eq!(number("1.234,5"), Some(1234.5));
        assert_eq!(number("1 234.5"), Some(1234.5));
        assert_eq!(number("12-3-2026"), None);
    }

    /// PROCERION_CSV = a logger's file.
    #[test]
    #[ignore = "needs a file"]
    fn a_real_file_is_read() {
        let record = read(Path::new(&std::env::var("PROCERION_CSV").unwrap())).unwrap();
        for wave in &record.waves {
            println!(
                "{} [{}] {:?}",
                wave.name,
                wave.unit,
                &wave.values[..wave.values.len().min(3)]
            );
        }
        println!(
            "{} rows, {:?} s, {} missing",
            record.times.len(),
            record.span(),
            record.missing
        );
    }
}
