// SPDX-License-Identifier: MIT OR Apache-2.0
//! Placeholders in the address of a data source (plugin API v1.51,
//! `capabilities.url_templates`), filled in by the PLC at each fetch:
//!
//! * `{date:FORMAT}`, `{date+N:FORMAT}`, `{date-N:FORMAT}`: the date (and time) in the source's
//!   time zone, N days on. In FORMAT `YYYY`, `YY`, `MM`, `DD`, `hh`, `mm` and `ss` are replaced,
//!   anything else stays: `{date+1:YYYY/MM-DD}` gives `2026/12-23` on 22 December.
//! * `{Path}`: the value of a program variable as text (a STRING as it is, a number as JSON
//!   writes it, `true`/`false`), percent-encoded.
//! * `{secret:Name}`: a secret kept on the PLC (an API key in the query), percent-encoded. The
//!   address with a secret in it is never written to a log or a status.
//!
//! Placeholders may stand in the path and the query only, never in the scheme, the host or the
//! port, so the server a source talks to is the one the project names.
//!
//! The time zone of the dates: empty for the PLC's own, `UTC`, or a POSIX TZ rule such as
//! `CET-1CEST,M3.5.0,M10.5.0/3` (the same everywhere, whatever the PLC is set to).

use crate::certificate::{civil_from_days, days_from_civil};

/// The most days one date placeholder may move.
pub const MAX_DAY_OFFSET: i32 = 366;

/// One piece of an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Date { offset: i32, format: String },
    Variable(String),
    Secret(String),
}

/// An address with its placeholders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Template {
    pub pieces: Vec<Piece>,
}

/// Why an address could not be filled in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missing {
    Variable(String),
    Secret(String),
}

/// What the address is filled in with.
pub struct Fill<'a> {
    /// The local time as seconds since 1970 (UTC plus the zone's offset).
    pub local_seconds: i64,
    /// Days added to every date (the day of a source that fetches several).
    pub day: i32,
    pub variable: &'a dyn Fn(&str) -> Option<String>,
    pub secret: &'a dyn Fn(&str) -> Option<String>,
}

fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 256
        && path.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '[' | ']'))
}

fn valid_format(format: &str) -> bool {
    !format.is_empty()
        && format.len() <= 64
        && format
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._~/:+,".contains(c))
}

/// The address split into its pieces; an error names what is wrong.
pub fn parse(url: &str) -> Result<Template, String> {
    let mut pieces = Vec::new();
    let mut text = String::new();
    let mut rest = url;
    while let Some(open) = rest.find(['{', '}']) {
        text.push_str(&rest[..open]);
        if rest[open..].starts_with('}') {
            return Err("a '}' without its '{'".into());
        }
        let after = &rest[open + 1..];
        let close = after.find('}').ok_or("a '{' without its '}'")?;
        let inner = after[..close].trim();
        if inner.contains('{') {
            return Err("a '{' inside a placeholder".into());
        }
        if !text.is_empty() {
            pieces.push(Piece::Text(std::mem::take(&mut text)));
        }
        pieces.push(placeholder(inner)?);
        rest = &after[close + 1..];
    }
    text.push_str(rest);
    if !text.is_empty() {
        pieces.push(Piece::Text(text));
    }
    Ok(Template { pieces })
}

fn placeholder(inner: &str) -> Result<Piece, String> {
    if let Some(name) = inner.strip_prefix("secret:") {
        let name = name.trim();
        if !crate::datasources::valid_name(name) {
            return Err(format!(
                "{{{inner}}}: a secret's name of letters, digits, '_', '-', '.'"
            ));
        }
        return Ok(Piece::Secret(name.to_owned()));
    }
    if let Some(rest) = inner.strip_prefix("date") {
        if rest.starts_with([':', '+', '-']) {
            let (offset, format) = rest
                .split_once(':')
                .ok_or_else(|| format!("{{{inner}}}: write {{date:YYYY-MM-DD}}"))?;
            let offset = match offset {
                "" => 0,
                text => text
                    .parse::<i32>()
                    .ok()
                    .filter(|n| n.abs() <= MAX_DAY_OFFSET)
                    .ok_or_else(|| {
                        format!("{{{inner}}}: days on as +N or -N, at most {MAX_DAY_OFFSET}")
                    })?,
            };
            if !valid_format(format) {
                return Err(format!(
                    "{{{inner}}}: a format of YYYY, YY, MM, DD, hh, mm, ss and - . _ / : + ,"
                ));
            }
            return Ok(Piece::Date {
                offset,
                format: format.to_owned(),
            });
        }
    }
    if !valid_path(inner) {
        return Err(format!(
            "{{{inner}}}: a variable, {{date:…}} or {{secret:…}}"
        ));
    }
    Ok(Piece::Variable(inner.to_owned()))
}

impl Template {
    /// Whether the address has no placeholders.
    pub fn is_plain(&self) -> bool {
        self.pieces.iter().all(|p| matches!(p, Piece::Text(_)))
    }

    pub fn has_dates(&self) -> bool {
        self.pieces.iter().any(|p| matches!(p, Piece::Date { .. }))
    }

    pub fn variables(&self) -> Vec<&str> {
        let mut found: Vec<&str> = Vec::new();
        for piece in &self.pieces {
            if let Piece::Variable(path) = piece {
                if !found.iter().any(|f| f.eq_ignore_ascii_case(path)) {
                    found.push(path);
                }
            }
        }
        found
    }

    pub fn secrets(&self) -> Vec<&str> {
        let mut found: Vec<&str> = Vec::new();
        for piece in &self.pieces {
            if let Piece::Secret(name) = piece {
                if !found.contains(&name.as_str()) {
                    found.push(name);
                }
            }
        }
        found
    }

    /// The address written again, each variable's path given by `path`.
    pub fn with_paths(&self, path: impl Fn(&str) -> String) -> String {
        self.pieces
            .iter()
            .map(|piece| match piece {
                Piece::Text(text) => text.clone(),
                Piece::Date { offset: 0, format } => format!("{{date:{format}}}"),
                Piece::Date { offset, format } => format!("{{date{offset:+}:{format}}}"),
                Piece::Variable(name) => format!("{{{}}}", path(name)),
                Piece::Secret(name) => format!("{{secret:{name}}}"),
            })
            .collect()
    }

    /// The address with every placeholder filled in.
    pub fn render(&self, fill: &Fill) -> Result<String, Missing> {
        let mut out = String::new();
        for piece in &self.pieces {
            match piece {
                Piece::Text(text) => out.push_str(text),
                Piece::Date { offset, format } => out.push_str(&date_text(
                    fill.local_seconds + i64::from(offset + fill.day) * 86_400,
                    format,
                )),
                Piece::Variable(path) => {
                    let value =
                        (fill.variable)(path).ok_or_else(|| Missing::Variable(path.clone()))?;
                    out.push_str(&encode(&value));
                }
                Piece::Secret(name) => {
                    let value = (fill.secret)(name).ok_or_else(|| Missing::Secret(name.clone()))?;
                    out.push_str(&encode(&value));
                }
            }
        }
        Ok(out)
    }

    /// The address with something standing for each placeholder, to check it as an address.
    pub fn sample(&self) -> String {
        self.render(&Fill {
            local_seconds: 0,
            day: 0,
            variable: &|_| Some("x".into()),
            secret: &|_| Some("x".into()),
        })
        .unwrap_or_default()
    }
}

/// Where the placeholders may begin: after `scheme://host[:port]`.
pub fn authority_end(url: &str) -> usize {
    let start = url.find("://").map_or(0, |i| i + 3);
    url[start..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |i| start + i)
}

/// Percent-encodes everything but the unreserved characters of RFC 3986.
pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `format` with the date and time of `local_seconds`.
pub fn date_text(local_seconds: i64, format: &str) -> String {
    let days = local_seconds.div_euclid(86_400);
    let second_of_day = local_seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let (hour, minute, second) = (
        second_of_day / 3600,
        second_of_day / 60 % 60,
        second_of_day % 60,
    );
    let mut out = String::new();
    let mut rest = format;
    while !rest.is_empty() {
        let (token, text) = if let Some(after) = rest.strip_prefix("YYYY") {
            (after, format!("{year:04}"))
        } else if let Some(after) = rest.strip_prefix("YY") {
            (after, format!("{:02}", year.rem_euclid(100)))
        } else if let Some(after) = rest.strip_prefix("MM") {
            (after, format!("{month:02}"))
        } else if let Some(after) = rest.strip_prefix("DD") {
            (after, format!("{day:02}"))
        } else if let Some(after) = rest.strip_prefix("hh") {
            (after, format!("{hour:02}"))
        } else if let Some(after) = rest.strip_prefix("mm") {
            (after, format!("{minute:02}"))
        } else if let Some(after) = rest.strip_prefix("ss") {
            (after, format!("{second:02}"))
        } else {
            let c = rest.chars().next().unwrap_or_default();
            (&rest[c.len_utf8()..], c.to_string())
        };
        out.push_str(&text);
        rest = token;
    }
    out
}

/// The time zone of a source's dates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Zone {
    /// The PLC's own (as its system is set).
    Plc,
    Utc,
    Rule(Rule),
}

/// A POSIX TZ rule: standard time, and summer time between two changes in each year.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// Seconds east of UTC in standard time.
    pub standard: i64,
    /// Summer time: seconds east of UTC, when it starts and when it ends.
    pub summer: Option<(i64, Change, Change)>,
}

/// The day and the local time of a change: month, week (1–5, 5 = the last) and weekday
/// (0 = Sunday), seconds after midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub month: u32,
    pub week: u32,
    pub weekday: u32,
    pub time: i64,
}

/// Common time zones as POSIX TZ rules: (rule, places).
pub const ZONES: [(&str, &str); 8] = [
    ("UTC", "UTC"),
    (
        "GMT0BST,M3.5.0/1,M10.5.0",
        "United Kingdom, Ireland, Portugal",
    ),
    (
        "CET-1CEST,M3.5.0,M10.5.0/3",
        "Norway, Sweden, Denmark, Germany, Central Europe",
    ),
    (
        "EET-2EEST,M3.5.0/3,M10.5.0/4",
        "Finland, the Baltics, Eastern Europe",
    ),
    ("EST5EDT,M3.2.0,M11.1.0", "US Eastern"),
    ("CST6CDT,M3.2.0,M11.1.0", "US Central"),
    ("PST8PDT,M3.2.0,M11.1.0", "US Pacific"),
    ("AEST-10AEDT,M10.1.0,M4.1.0/3", "Australia East"),
];

/// A source's time zone: empty for the PLC's own, `UTC`, or a POSIX TZ rule.
pub fn parse_zone(text: &str) -> Result<Zone, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Zone::Plc);
    }
    if text.eq_ignore_ascii_case("UTC") || text == "UTC0" || text == "GMT0" {
        return Ok(Zone::Utc);
    }
    parse_rule(text).map(Zone::Rule).ok_or_else(|| {
        format!("the time zone {text:?} is not a POSIX TZ rule like CET-1CEST,M3.5.0,M10.5.0/3")
    })
}

/// Reads a zone name (`CET` or `<+03>`) from the front.
fn zone_name(text: &str) -> Option<&str> {
    if let Some(inner) = text.strip_prefix('<') {
        let end = inner.find('>')?;
        return (end >= 3).then(|| &inner[end + 1..]);
    }
    let end = text
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(text.len());
    (end >= 3).then(|| &text[end..])
}

/// Reads `[+-]hh[:mm[:ss]]` from the front: seconds and the rest.
fn clock(text: &str, signed: bool) -> Option<(i64, &str)> {
    let (sign, text) = match text.as_bytes().first() {
        Some(b'-') if signed => (-1, &text[1..]),
        Some(b'+') if signed => (1, &text[1..]),
        _ => (1, text),
    };
    let mut seconds = 0;
    let mut rest = text;
    for (part, (scale, limit)) in [(3600, 167), (60, 59), (1, 59)].into_iter().enumerate() {
        if part > 0 {
            match rest.strip_prefix(':') {
                Some(after) => rest = after,
                None => break,
            }
        }
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if end == 0 || end > 3 {
            return None;
        }
        let n: i64 = rest[..end].parse().ok()?;
        if n > limit {
            return None;
        }
        seconds += n * scale;
        rest = &rest[end..];
    }
    Some((sign * seconds, rest))
}

fn change(text: &str) -> Option<Change> {
    let text = text.strip_prefix('M')?;
    let (date, time) = match text.split_once('/') {
        Some((date, time)) => {
            let (time, rest) = clock(time, true)?;
            if !rest.is_empty() {
                return None;
            }
            (date, time)
        }
        None => (text, 7200),
    };
    let mut parts = date.split('.');
    let month: u32 = parts.next()?.parse().ok()?;
    let week: u32 = parts.next()?.parse().ok()?;
    let weekday: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some()
        || !(1..=12).contains(&month)
        || !(1..=5).contains(&week)
        || weekday > 6
    {
        return None;
    }
    Some(Change {
        month,
        week,
        weekday,
        time,
    })
}

fn parse_rule(text: &str) -> Option<Rule> {
    let rest = zone_name(text)?;
    let (west, rest) = clock(rest, true)?;
    let standard = -west;
    if rest.is_empty() {
        return Some(Rule {
            standard,
            summer: None,
        });
    }
    let rest = zone_name(rest)?;
    let (summer, rest) = if rest.starts_with(',') {
        (standard + 3600, rest)
    } else {
        let (west, rest) = clock(rest, true)?;
        (-west, rest)
    };
    let rest = rest.strip_prefix(',')?;
    let (start, end) = rest.split_once(',')?;
    Some(Rule {
        standard,
        summer: Some((summer, change(start)?, change(end)?)),
    })
}

/// Seconds since 1970 (local midnight of the day) of the change in `year`.
fn change_day(year: i64, change: &Change) -> i64 {
    let first = days_from_civil(year, change.month, 1);
    // 1970-01-01 was a Thursday (4).
    let weekday_of_first = (first + 4).rem_euclid(7) as u32;
    let mut day = first + i64::from((change.weekday + 7 - weekday_of_first) % 7);
    day += 7 * i64::from(change.week - 1);
    let (next_year, next_month) = if change.month == 12 {
        (year + 1, 1)
    } else {
        (year, change.month + 1)
    };
    let next = days_from_civil(next_year, next_month, 1);
    while day >= next {
        day -= 7;
    }
    day * 86_400
}

impl Rule {
    /// Seconds east of UTC at the moment `utc` (seconds since 1970).
    pub fn offset_at(&self, utc: i64) -> i64 {
        let Some((summer, start, end)) = &self.summer else {
            return self.standard;
        };
        let (year, _, _) = civil_from_days((utc + self.standard).div_euclid(86_400));
        let begins = change_day(year, start) + start.time - self.standard;
        let ends = change_day(year, end) + end.time - summer;
        let in_summer = if begins < ends {
            utc >= begins && utc < ends
        } else {
            utc >= begins || utc < ends
        };
        if in_summer {
            *summer
        } else {
            self.standard
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill_at(local: i64, day: i32) -> String {
        let template =
            parse("https://example.org/api/v1/prices/{date:YYYY}/{date:MM-DD}_{Area}.json?k={secret:Key}&t={date+1:YYYY-MM-DDThh:mm:ss}")
                .unwrap();
        template
            .render(&Fill {
                local_seconds: local,
                day,
                variable: &|path| (path == "Area").then(|| "NO 3".into()),
                secret: &|name| (name == "Key").then(|| "a/b+c".into()),
            })
            .unwrap()
    }

    #[test]
    fn an_address_is_filled_with_the_date_a_variable_and_a_secret() {
        // 2026-12-22 23:30:05 local.
        let local = days_from_civil(2026, 12, 22) * 86_400 + 23 * 3600 + 30 * 60 + 5;
        assert_eq!(
            fill_at(local, 0),
            "https://example.org/api/v1/prices/2026/12-22_NO%203.json?k=a%2Fb%2Bc&t=2026-12-23T23:30:05"
        );
        // The second day of a source that fetches two: over the new year.
        let local = days_from_civil(2026, 12, 31) * 86_400;
        assert_eq!(
            fill_at(local, 1),
            "https://example.org/api/v1/prices/2027/01-01_NO%203.json?k=a%2Fb%2Bc&t=2027-01-02T00:00:00"
        );
    }

    #[test]
    fn placeholders_are_read_written_back_and_checked() {
        let template = parse("https://x/{date-1:YY.MM}/{Main.Area[2]}?{secret:K}").unwrap();
        assert_eq!(template.variables(), vec!["Main.Area[2]"]);
        assert_eq!(template.secrets(), vec!["K"]);
        assert!(template.has_dates() && !template.is_plain());
        assert_eq!(
            template.with_paths(|p| format!("Program.{p}")),
            "https://x/{date-1:YY.MM}/{Program.Main.Area[2]}?{secret:K}"
        );
        assert_eq!(template.sample(), "https://x/69.12/x?x");
        assert!(parse("https://x/{date:YYYY").is_err());
        assert!(parse("https://x/}").is_err());
        assert!(parse("https://x/{date+400:YYYY}").is_err());
        assert!(parse("https://x/{date:YYYY MM}").is_err());
        assert!(parse("https://x/{secret:}").is_err());
        assert!(parse("https://x/{1abc}").is_err());
        assert!(parse("https://x/plain").unwrap().is_plain());
        assert_eq!(authority_end("https://host:8080/a/{b}"), 17);
        assert_eq!(authority_end("https://host?x"), 12);
    }

    fn utc(year: i64, month: u32, day: u32, hour: i64) -> i64 {
        days_from_civil(year, month, day) * 86_400 + hour * 3600
    }

    #[test]
    fn a_posix_rule_gives_summer_time_between_its_changes() {
        let Zone::Rule(oslo) = parse_zone("CET-1CEST,M3.5.0,M10.5.0/3").unwrap() else {
            panic!()
        };
        assert_eq!(oslo.offset_at(utc(2026, 12, 22, 12)), 3600);
        assert_eq!(oslo.offset_at(utc(2026, 7, 1, 12)), 7200);
        // 2026: summer time from 29 March 01:00 UTC to 25 October 01:00 UTC.
        assert_eq!(oslo.offset_at(utc(2026, 3, 29, 0)), 3600);
        assert_eq!(oslo.offset_at(utc(2026, 3, 29, 1)), 7200);
        assert_eq!(oslo.offset_at(utc(2026, 10, 25, 0)), 7200);
        assert_eq!(oslo.offset_at(utc(2026, 10, 25, 1)), 3600);
        // The southern half: summer over the new year.
        let Zone::Rule(sydney) = parse_zone("AEST-10AEDT,M10.1.0,M4.1.0/3").unwrap() else {
            panic!()
        };
        assert_eq!(sydney.offset_at(utc(2026, 1, 15, 0)), 11 * 3600);
        assert_eq!(sydney.offset_at(utc(2026, 7, 15, 0)), 10 * 3600);
        let Zone::Rule(new_york) = parse_zone("EST5EDT,M3.2.0,M11.1.0").unwrap() else {
            panic!()
        };
        assert_eq!(new_york.offset_at(utc(2026, 1, 15, 12)), -5 * 3600);
        assert_eq!(new_york.offset_at(utc(2026, 7, 15, 12)), -4 * 3600);
        assert_eq!(parse_zone("").unwrap(), Zone::Plc);
        assert_eq!(parse_zone("utc").unwrap(), Zone::Utc);
        assert_eq!(
            parse_zone("<+03>-3").unwrap(),
            Zone::Rule(Rule {
                standard: 3 * 3600,
                summer: None
            })
        );
        assert!(parse_zone("Europe/Oslo").is_err());
        assert!(parse_zone("CET-1CEST").is_err());
        for (rule, _) in ZONES {
            assert!(parse_zone(rule).is_ok(), "{rule}");
        }
    }
}
