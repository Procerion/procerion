//! Reads COMTRADE records (IEEE C37.111 / IEC 60255-24, revisions 1991, 1999 and 2013) as
//! protection relays and fault recorders save them: a `.cfg` with its `.dat` beside it, or one
//! `.cff` with both. Data as ASCII, BINARY, BINARY32 and FLOAT32. Studio 0.999.358.
use crate::i18n::{format, tr};
use std::path::{Path, PathBuf};

/// The largest file read.
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_CHANNELS: usize = 10_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comtrade {
    pub station: String,
    pub device: String,
    pub revision: u32,
    /// The network's nominal frequency, 0 when it is not given.
    pub frequency: f64,
    /// Samples per second, and the last sample at that rate.
    pub rates: Vec<(f64, usize)>,
    /// Nanoseconds since 1970 of the first sample and the trigger, as the clock was written.
    pub start_ns: Option<i64>,
    pub trigger_ns: Option<i64>,
    /// Minutes the written clock is ahead of UTC (revision 2013).
    pub zone: Option<i32>,
    /// The clock's quality code (revision 2013): 0 locked, 1–11 a power of ten, 15 failed.
    pub quality: Option<u8>,
    pub data: &'static str,
    /// Seconds from the first sample.
    pub times: Vec<f64>,
    pub analog: Vec<Analog>,
    pub digital: Vec<Digital>,
    /// Analogue values marked as missing.
    pub missing: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Analog {
    pub name: String,
    pub phase: String,
    pub unit: String,
    /// What the values are multiplied with to be primary values; 1 when they are, or when the
    /// record does not say.
    pub to_primary: f64,
    pub values: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Digital {
    pub name: String,
    /// The state in normal service.
    pub normal: bool,
    pub values: Vec<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Data {
    Ascii,
    Binary,
    Binary32,
    Float32,
}

impl Data {
    fn parse(text: &str) -> Option<Self> {
        Some(match text.trim().to_ascii_uppercase().as_str() {
            "ASCII" => Self::Ascii,
            "BINARY" => Self::Binary,
            "BINARY32" => Self::Binary32,
            "FLOAT32" => Self::Float32,
            _ => return None,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Self::Ascii => "ASCII",
            Self::Binary => "BINARY",
            Self::Binary32 => "BINARY32",
            Self::Float32 => "FLOAT32",
        }
    }
}

/// UTF-8, or Latin-1 as many recorders write.
fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    }
}

fn limited(path: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_BYTES {
        return Err(tr("The file is larger than 256 MiB.").into());
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

/// The file with the same name and another extension, in whatever case it is written.
fn sibling(path: &Path, extension: &str) -> Option<PathBuf> {
    let stem = path.file_stem()?;
    std::fs::read_dir(path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_stem() == Some(stem) && p.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension)))
}

/// The record at `path`: a `.cff`, or either file of a `.cfg` and `.dat` pair.
pub fn read(path: &Path) -> Result<Comtrade, String> {
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    if extension == "cff" {
        return combined(&limited(path)?);
    }
    let find = |wanted: &str| {
        if extension == wanted {
            return Ok(path.to_owned());
        }
        sibling(path, wanted).ok_or_else(|| format("The record's .{} file is missing beside {}.", &[wanted, &path.display().to_string()]))
    };
    parse(&decode(&limited(&find("cfg")?)?), &limited(&find("dat")?)?)
}

/// A `.cff`: the files one after another, each under a line `--- file type: … ---`.
pub fn combined(bytes: &[u8]) -> Result<Comtrade, String> {
    let (mut cfg, mut dat) = (None, None);
    let mut at = 0;
    let mut open: Option<(bool, usize)> = None;
    let mut close = |open: &mut Option<(bool, usize)>, end: usize| {
        if let Some((is_cfg, from)) = open.take() {
            let part = Some(&bytes[from..end.max(from)]);
            if is_cfg {
                cfg = part;
            } else {
                dat = part;
            }
        }
    };
    while at < bytes.len() {
        let end = bytes[at..].iter().position(|b| *b == b'\n').map_or(bytes.len(), |n| at + n + 1);
        if bytes[at..].starts_with(b"---") {
            let line = decode(&bytes[at..end]).to_ascii_lowercase();
            if let Some(kind) = line.split("file type:").nth(1).map(str::trim) {
                close(&mut open, at);
                if kind.starts_with("cfg") {
                    open = Some((true, end));
                } else if kind.starts_with("dat") {
                    // Binary data may hold anything, so its length is given: `DAT BINARY: 702`.
                    let length = kind.split(':').nth(1).map(|n| n.chars().filter(char::is_ascii_digit).collect::<String>()).and_then(|n| n.parse::<usize>().ok());
                    open = Some((false, end));
                    if let Some(length) = length.filter(|n| *n > 0) {
                        let stop = end.saturating_add(length).min(bytes.len());
                        close(&mut open, stop);
                        at = stop;
                        continue;
                    }
                }
            }
        }
        at = end;
    }
    close(&mut open, bytes.len());
    match (cfg, dat) {
        (Some(cfg), Some(dat)) => parse(&decode(cfg), dat),
        _ => Err(tr("The .cff file has no configuration or no data.").into()),
    }
}

/// `dd/mm/yyyy,hh:mm:ss.ssssss` (month first in revision 1991) as nanoseconds since 1970, and
/// whether the fraction is in nanoseconds.
fn stamp(line: &str, month_first: bool) -> Option<(i64, bool)> {
    let (date, time) = line.split_once(',')?;
    let mut date = date.trim().split('/').map(|n| n.trim().parse::<i64>());
    let (a, b, year) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let (mut day, mut month) = if month_first { (b, a) } else { (a, b) };
    if month > 12 && day <= 12 {
        std::mem::swap(&mut day, &mut month);
    }
    let year = match year {
        0..=69 => year + 2000,
        70..=99 => year + 1900,
        _ => year,
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || !(1970..=2200).contains(&year) {
        return None;
    }
    let mut time = time.trim().split(':');
    let (hour, minute, second) = (time.next()?.trim().parse::<i64>().ok()?, time.next()?.trim().parse::<i64>().ok()?, time.next()?.trim());
    let (second, fraction) = second.split_once('.').unwrap_or((second, ""));
    let digits: String = fraction.chars().take_while(char::is_ascii_digit).take(9).collect();
    let ns = format!("{digits:0<9}").parse::<i64>().ok()?;
    let second = second.trim().parse::<i64>().ok()?;
    if hour > 24 || minute > 59 || second > 60 || hour < 0 || minute < 0 || second < 0 {
        return None;
    }
    // Days since 1970 in the Gregorian calendar.
    let (y, m) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    Some((((days * 24 + hour) * 60 + minute) * 60_000_000_000 + second * 1_000_000_000 + ns, digits.len() > 6))
}

/// `-4`, `+5h30` as minutes; `x` and nothing: not given.
fn zone(text: &str) -> Option<i32> {
    let text = text.trim().to_ascii_lowercase();
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(&text)),
    };
    let (hours, minutes) = rest.split_once('h').unwrap_or((rest, "0"));
    let minutes = if minutes.is_empty() { 0 } else { minutes.parse::<i32>().ok()? };
    let total = hours.parse::<i32>().ok()? * 60 + minutes;
    (total <= 16 * 60).then_some(sign * total)
}

pub fn parse(cfg: &str, dat: &[u8]) -> Result<Comtrade, String> {
    let mut lines = cfg.lines().map(|l| l.trim_matches(['\r', '\u{1a}', ' ']));
    let mut number = 0;
    let mut next = || {
        number += 1;
        (number, lines.next())
    };
    let wrong = |line: usize| format("Line {} of the configuration is not as COMTRADE describes it.", &[&line.to_string()]);
    let mut must = || {
        let (n, line) = next();
        line.map(|l| (n, l.split(',').map(str::trim).collect::<Vec<_>>())).ok_or_else(|| wrong(n))
    };
    let float = |t: Option<&&str>| t.and_then(|t| t.parse::<f64>().ok()).filter(|v| v.is_finite());

    let (_, head) = must()?;
    let mut out = Comtrade {
        station: head[0].into(),
        device: head.get(1).copied().unwrap_or_default().into(),
        revision: head.get(2).and_then(|t| t.parse().ok()).unwrap_or(1991),
        ..Default::default()
    };
    let (n, counts) = must()?;
    let count = |letter: char| {
        counts.iter().skip(1).find_map(|t| t.strip_suffix([letter, letter.to_ascii_lowercase()])).and_then(|t| t.trim().parse::<usize>().ok()).filter(|c| *c <= MAX_CHANNELS)
    };
    let (analogs, digitals) = (count('A').ok_or_else(|| wrong(n))?, count('D').ok_or_else(|| wrong(n))?);
    let mut scales = Vec::new();
    for _ in 0..analogs {
        let (n, f) = must()?;
        let (Some(a), Some(b)) = (float(f.get(5)), float(f.get(6))) else { return Err(wrong(n)) };
        scales.push((a, b));
        let to_primary = match (float(f.get(10)), float(f.get(11)), f.get(12)) {
            (Some(p), Some(s), Some(side)) if side.eq_ignore_ascii_case("s") && p > 0. && s > 0. => p / s,
            _ => 1.,
        };
        out.analog.push(Analog { name: f[1].into(), phase: f[2].into(), unit: f[4].into(), to_primary, values: Vec::new() });
    }
    for _ in 0..digitals {
        let (n, f) = must()?;
        let name = f.get(1).ok_or_else(|| wrong(n))?;
        out.digital.push(Digital { name: (*name).into(), normal: f.last() == Some(&"1"), values: Vec::new() });
    }
    out.frequency = float(must()?.1.first()).unwrap_or(0.);
    let (n, rates) = must()?;
    let nrates = rates[0].parse::<usize>().ok().filter(|c| *c <= 1000).ok_or_else(|| wrong(n))?;
    for _ in 0..nrates.max(1) {
        let (n, f) = must()?;
        let (Some(rate), Some(end)) = (float(f.first()), f.get(1).and_then(|t| t.parse::<usize>().ok())) else { return Err(wrong(n)) };
        out.rates.push((rate, end));
    }
    let month_first = out.revision < 1999;
    let first = stamp(&must()?.1.join(","), month_first);
    let trigger = stamp(&must()?.1.join(","), month_first);
    let nanoseconds = first.is_some_and(|f| f.1);
    (out.start_ns, out.trigger_ns) = (first.map(|f| f.0), trigger.map(|t| t.0));
    let (n, kind) = must()?;
    let data = Data::parse(kind[0]).ok_or_else(|| wrong(n))?;
    out.data = data.name();
    let multiple = must().ok().and_then(|(_, f)| float(f.first())).filter(|m| *m > 0.).unwrap_or(1.);
    if let Ok((_, f)) = must() {
        out.zone = zone(f[0]);
    }
    if let Ok((_, f)) = must() {
        out.quality = u8::from_str_radix(f[0], 16).ok().filter(|q| *q < 16);
    }

    // The samples: raw analogue values, the digital states, and the time stamps.
    let mut stamps: Vec<Option<f64>> = Vec::new();
    let wrong_data = |row: usize| format("Sample {} in the data file is not as the configuration says.", &[&row.to_string()]);
    if data == Data::Ascii {
        for line in decode(dat).lines().map(|l| l.trim_matches(['\r', '\u{1a}', ' '])).filter(|l| !l.is_empty()) {
            let row = stamps.len() + 1;
            let mut f = line.split(',').map(str::trim);
            f.next();
            stamps.push(f.next().and_then(|t| t.parse().ok()));
            for (channel, (a, b)) in out.analog.iter_mut().zip(&scales) {
                let text = f.next().ok_or_else(|| wrong_data(row))?;
                let missing = text.is_empty() || (text == "99999" && out.revision < 2013);
                let raw = if missing { f64::NAN } else { text.parse::<f64>().map_err(|_| wrong_data(row))? };
                channel.values.push(a * raw + b);
            }
            for channel in &mut out.digital {
                channel.values.push(f.next().ok_or_else(|| wrong_data(row))? == "1");
            }
        }
    } else {
        let width = if data == Data::Binary { 2 } else { 4 };
        let words = digitals.div_ceil(16);
        let size = 8 + analogs * width + words * 2;
        for row in dat.chunks_exact(size) {
            let word = |at: usize| u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
            stamps.push(Some(word(4)).filter(|t| *t != u32::MAX).map(f64::from));
            for (n, (channel, (a, b))) in out.analog.iter_mut().zip(&scales).enumerate() {
                let at = 8 + n * width;
                let raw = match data {
                    Data::Binary => Some(i16::from_le_bytes([row[at], row[at + 1]])).filter(|v| *v != i16::MIN).map(f64::from),
                    Data::Binary32 => Some(word(at) as i32).filter(|v| *v != i32::MIN).map(f64::from),
                    _ => Some(f64::from(f32::from_bits(word(at)))).filter(|v| v.is_finite()),
                };
                channel.values.push(raw.map_or(f64::NAN, |raw| a * raw + b));
            }
            for (n, channel) in out.digital.iter_mut().enumerate() {
                let at = 8 + analogs * width + n / 16 * 2;
                channel.values.push(u16::from_le_bytes([row[at], row[at + 1]]) >> (n % 16) & 1 == 1);
            }
        }
    }
    if stamps.is_empty() {
        return Err(tr("The record has no samples.").into());
    }
    out.missing = out.analog.iter().map(|c| c.values.iter().filter(|v| v.is_nan()).count()).sum();

    // The sampling rates give exact times; without them the time stamps do.
    let unit = multiple * if nanoseconds { 1e-9 } else { 1e-6 };
    if nrates > 0 && out.rates.iter().all(|r| r.0 > 0.) {
        let mut rates = out.rates.iter().peekable();
        let mut at = 0.;
        for n in 0..stamps.len() {
            out.times.push(at);
            // The step to the next sample is of the rate that sample belongs to.
            while rates.peek().is_some_and(|r| n + 1 >= r.1) && rates.len() > 1 {
                rates.next();
            }
            at += rates.peek().map_or(0., |r| 1. / r.0);
        }
    } else {
        let first = stamps[0].ok_or_else(|| tr("The record has neither sampling rates nor time stamps."))?;
        for (row, stamp) in stamps.iter().enumerate() {
            let t = stamp.map(|s| (s - first) * unit).filter(|t| *t >= out.times.last().copied().unwrap_or(0.)).ok_or_else(|| wrong_data(row + 1))?;
            out.times.push(t);
        }
        out.rates.clear();
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A configuration with two analogue channels (the second secondary) and two digital ones.
    pub(crate) fn cfg(kind: &str, revision: &str) -> String {
        let tail = if revision == "2013" { "1\r\n+1,+1\r\n0,0\r\n" } else { "1\r\n" };
        format!(
            "Station Æ,Relay 1,{revision}\r\n4,2A,2D\r\n1,VA,A,,kV,0.001,0,0,-32767,32767,1,1,P\r\n2,IA,A,,A,0.01,0.5,0,-32767,32767,400,5,S\r\n1,Pickup,,,0\r\n2,52a,,,1\r\n50\r\n1\r\n1000,4\r\n28/01/2025,14:23:16.482731\r\n28/01/2025,14:23:16.484731\r\n{kind}\r\n{tail}"
        )
    }

    fn check(c: &Comtrade) {
        assert_eq!((c.station.as_str(), c.device.as_str(), c.frequency), ("Station Æ", "Relay 1", 50.));
        assert_eq!(c.times.iter().map(|t| (t * 1e6).round() as i64).collect::<Vec<_>>(), [0, 1000, 2000, 3000]);
        assert_eq!(c.trigger_ns.unwrap() - c.start_ns.unwrap(), 2_000_000);
        assert_eq!(c.analog[0].values[..2], [1., 2.]);
        assert!(c.analog[0].values[2].is_nan() && c.missing == 1);
        assert!((c.analog[1].values[0] + 0.5).abs() < 1e-9, "a·x + b: {}", c.analog[1].values[0]);
        assert_eq!((c.analog[0].to_primary, c.analog[1].to_primary), (1., 80.));
        assert_eq!(c.digital[0].values, [false, false, true, true]);
        assert!(c.digital[1].normal && !c.digital[1].values[3]);
    }

    const ROWS: [(i32, i32, u16); 4] = [(1000, -100, 0b10), (2000, 0, 0b10), (i32::MIN, 100, 0b11), (-1000, 200, 0b01)];

    pub(crate) fn binary(wide: bool, float: bool) -> Vec<u8> {
        let mut out = Vec::new();
        for (n, (a, b, d)) in ROWS.into_iter().enumerate() {
            out.extend((n as u32 + 1).to_le_bytes());
            out.extend((n as u32 * 1000).to_le_bytes());
            for v in [a, b] {
                match (wide, float) {
                    (_, true) => out.extend(if v == i32::MIN { f32::NAN } else { v as f32 }.to_le_bytes()),
                    (true, _) => out.extend(v.to_le_bytes()),
                    _ => out.extend((if v == i32::MIN { i16::MIN } else { v as i16 }).to_le_bytes()),
                }
            }
            out.extend(d.to_le_bytes());
        }
        out
    }

    #[test]
    fn every_kind_of_data_gives_the_same_samples() {
        let ascii = "1,0,1000,-100,0,1\r\n2,1000,2000,0,0,1\r\n3,2000,99999,100,1,1\r\n4,3000,-1000,200,1,0\r\n\u{1a}";
        check(&parse(&cfg("ASCII", "1999"), ascii.as_bytes()).unwrap());
        check(&parse(&cfg("BINARY", "1999"), &binary(false, false)).unwrap());
        check(&parse(&cfg("BINARY32", "2013"), &binary(true, false)).unwrap());
        let float = parse(&cfg("FLOAT32", "2013"), &binary(true, true)).unwrap();
        check(&float);
        assert_eq!((float.zone, float.quality, float.data), (Some(60), Some(0), "FLOAT32"));
    }

    #[test]
    fn one_file_holds_both_parts() {
        let data = binary(false, false);
        let mut file = format!("--- file type: CFG ---\r\n{}--- file type: INF ---\r\n--- file type: HDR ---\r\nfree text\r\n--- file type: DAT BINARY: {} ---\r\n", cfg("BINARY", "2013"), data.len()).into_bytes();
        file.extend(&data);
        check(&combined(&file).unwrap());
        assert!(combined(b"nothing").is_err());
    }

    #[test]
    fn clocks_are_read_in_the_order_of_their_revision() {
        assert_eq!(stamp("01/01/1970,00:00:01.5", false), Some((1_500_000_000, false)));
        assert_eq!(stamp("28/01/2025,14:23:16.482731", false).unwrap().0, 1_738_074_196_482_731_000);
        assert_eq!(stamp("01/28/25,14:23:16.482731", true).unwrap().0, 1_738_074_196_482_731_000);
        assert_eq!(stamp("29/02/2024,00:00:00.000000001", false).unwrap(), (1_709_164_800_000_000_001, true));
        assert_eq!(stamp("32/01/2025,00:00:00", false), None);
        assert_eq!((zone("-5h30"), zone("+10"), zone("0"), zone("x"), zone("")), (Some(-330), Some(600), Some(0), None, None));
    }

    #[test]
    fn two_rates_and_time_stamps_give_the_times() {
        let rates = cfg("ASCII", "1999").replace("1\r\n1000,4", "2\r\n1000,2\r\n500,4");
        let rows = "1,0,1,1,0,0\n2,1000,1,1,0,0\n3,3000,1,1,0,0\n4,5000,1,1,0,0\n";
        let ms = |c: &Comtrade| c.times.iter().map(|t| (t * 1e6).round() as i64).collect::<Vec<_>>();
        assert_eq!(ms(&parse(&rates, rows.as_bytes()).unwrap()), [0, 1000, 3000, 5000]);
        let stamps = cfg("ASCII", "1999").replace("1\r\n1000,4", "0\r\n0,4");
        assert_eq!(ms(&parse(&stamps, rows.as_bytes()).unwrap()), [0, 1000, 3000, 5000]);
    }

    #[test]
    fn a_broken_record_says_where() {
        assert!(parse("", b"").is_err());
        assert!(parse(&cfg("MORSE", "1999"), b"").unwrap_err().contains("12"));
        assert!(parse(&cfg("ASCII", "1999"), b"1,0,1000\n").unwrap_err().contains('1'));
        assert!(parse(&cfg("BINARY", "1999"), b"short").is_err());
        assert!(parse("S,R,1999\n9,99999999A,0D\n", b"").is_err());
    }

    /// Every record in the folder PROCERION_COMTRADE, for files of real recorders.
    #[test]
    #[ignore = "needs PROCERION_COMTRADE"]
    fn real_records_are_read() {
        let folder = std::env::var("PROCERION_COMTRADE").expect("PROCERION_COMTRADE");
        let mut paths: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cfg") || e.eq_ignore_ascii_case("cff"))).collect();
        paths.sort();
        for path in paths {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            match read(&path) {
                Ok(c) => println!("{name}: {} {} {} {} Hz, {} analogue, {} states, {} samples to {:.6} s, {} missing, {:?} {:?} {:?}, first {:?}", c.station, c.revision, c.data, c.frequency, c.analog.len(), c.digital.len(), c.times.len(), c.times.last().unwrap(), c.missing, c.start_ns, c.zone, c.quality, c.analog.iter().map(|a| (a.name.as_str(), a.unit.as_str(), a.values[0])).take(3).collect::<Vec<_>>()),
                Err(error) => println!("{name}: ERROR {error}"),
            }
        }
    }
}
