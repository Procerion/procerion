//! EDS files (Electronic Data Sheets) of EtherNet/IP adapters (F3 step 2, Studio 0.999.237):
//! the identity in `[Device]` and the I/O connections in `[Connection Manager]`, with their
//! assembly instances (from the connection path), sizes (a number, a parameter or the format
//! assembly's members), configuration data (the path's data segment, or the configuration
//! assembly's parameters with their defaults), run/idle headers and priority. Studio fills a
//! device's connection settings from the connection the user picks.
//!
//! The format is the text format of the CIP specification's EDS chapter: sections in brackets,
//! entries `Key = value, value, …;`, strings in quotes (adjacent strings joined) and `$`
//! comments to the end of the line. This reader is written from that description.
use crate::io_topology::{EipKey, EipSettings};

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Text(String),
    Word(String),
}

impl Value {
    fn word(&self) -> &str {
        match self {
            Value::Word(w) => w.as_str(),
            Value::Text(_) => "",
        }
    }
    fn text(&self) -> String {
        match self {
            Value::Text(t) => t.clone(),
            Value::Word(w) => w.clone(),
        }
    }
}

#[derive(Debug)]
struct Entry {
    key: String,
    values: Vec<Value>,
}

#[derive(Debug)]
struct Section {
    name: String,
    entries: Vec<Entry>,
}

/// The sections of an EDS text.
fn lex(text: &str) -> Result<Vec<Section>, String> {
    let mut sections: Vec<Section> = Vec::new();
    let mut key: Option<String> = None;
    let mut values: Vec<Value> = Vec::new();
    let mut word = String::new();
    let mut quoted: Option<String> = None;
    let mut line = 1usize;
    let mut chars = text.chars().peekable();
    let push = |values: &mut Vec<Value>, word: &mut String, quoted: &mut Option<String>| {
        values.push(match quoted.take() {
            Some(text) => Value::Text(text),
            None => Value::Word(word.trim().to_owned()),
        });
        word.clear();
    };
    while let Some(c) = chars.next() {
        match c {
            '\n' => line += 1,
            '$' => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        line += 1;
                        break;
                    }
                }
            }
            '"' => {
                let text = quoted.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        None => return Err(format!("line {line}: a string is not closed")),
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some('n') => text.push('\n'),
                            Some(c) => text.push(c),
                            None => return Err(format!("line {line}: a string is not closed")),
                        },
                        Some('\n') => {
                            line += 1;
                            text.push('\n');
                        }
                        Some(c) => text.push(c),
                    }
                }
            }
            '[' if key.is_none() && word.trim().is_empty() => {
                let mut name = String::new();
                for c in chars.by_ref() {
                    if c == ']' {
                        break;
                    }
                    if c == '\n' {
                        return Err(format!("line {line}: a section name is not closed"));
                    }
                    name.push(c);
                }
                word.clear();
                sections.push(Section {
                    name: name.trim().to_owned(),
                    entries: Vec::new(),
                });
            }
            '=' if key.is_none() => {
                key = Some(word.trim().to_owned());
                word.clear();
            }
            ',' if key.is_some() => push(&mut values, &mut word, &mut quoted),
            ';' if key.is_some() => {
                push(&mut values, &mut word, &mut quoted);
                let entry = Entry {
                    key: key.take().unwrap_or_default(),
                    values: std::mem::take(&mut values),
                };
                match sections.last_mut() {
                    Some(section) => section.entries.push(entry),
                    None => return Err(format!("line {line}: an entry before the first section")),
                }
            }
            c => word.push(c),
        }
    }
    if key.is_some() {
        return Err(format!("line {line}: the last entry has no ';'"));
    }
    Ok(sections)
}

fn number(text: &str) -> Option<i64> {
    let t = text.trim();
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return i64::from_str_radix(hex, 16).ok();
    }
    t.parse().ok()
}

/// The digits after a reference's name: `Param3` → 3 (also `[Param3]`).
fn reference<'a>(text: &'a str, kind: &str) -> Option<&'a str> {
    let t = text.trim().trim_start_matches('[').trim_end_matches(']');
    let rest = t.get(..kind.len())?;
    (rest.eq_ignore_ascii_case(kind)
        && t.len() > kind.len()
        && t[kind.len()..].bytes().all(|b| b.is_ascii_digit()))
    .then_some(t)
}

#[derive(Clone, Debug)]
struct Param {
    size: u32,
    default: Option<i64>,
}

#[derive(Clone, Debug)]
struct Assembly {
    path: String,
    size: Option<u32>,
    /// (size in bits, reference)
    members: Vec<(Option<u32>, String)>,
}

/// One I/O connection of the adapter.
#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    /// N of `ConnectionN`.
    pub number: u32,
    pub name: String,
    /// exclusive-owner, input-only, listen-only, redundant-owner, or empty.
    pub application: String,
    pub input_instance: u32,
    /// None: the file does not say (a modular device); the user enters it.
    pub input_size: Option<u16>,
    pub output_instance: u32,
    pub output_size: Option<u16>,
    /// 0: none in the path.
    pub config_instance: u32,
    pub config_data: Vec<u8>,
    pub run_idle_output: bool,
    pub run_idle_input: bool,
    pub rpi_ms: Option<u32>,
    pub priority: String,
    /// Why the runtime cannot open it (multicast only, not class 1, …); empty when it can.
    pub problems: Vec<String>,
}

/// What an EDS file says about an adapter.
#[derive(Clone, Debug, PartialEq)]
pub struct Eds {
    pub vendor_id: u16,
    pub vendor_name: String,
    pub device_type: u16,
    pub product_code: u16,
    pub major: u8,
    pub minor: u8,
    pub product_name: String,
    pub connections: Vec<Connection>,
}

impl Eds {
    /// For example "WAGO 750-363".
    pub fn label(&self) -> String {
        format!("{} {}", self.vendor_name, self.product_name)
            .trim()
            .to_owned()
    }
    /// The identity as an electronic key; a compatible revision is enough.
    pub fn key(&self) -> EipKey {
        EipKey {
            vendor_id: self.vendor_id,
            device_type: self.device_type,
            product_code: self.product_code,
            major: self.major,
            minor: self.minor,
            compatible: true,
        }
    }
    /// A device's settings from connection `connection`: its assemblies, sizes (0 where the
    /// file does not say), configuration, run/idle, priority and RPI (10 ms without one).
    pub fn settings(&self, connection: &Connection, keyed: bool) -> EipSettings {
        EipSettings {
            rpi_ms: connection.rpi_ms.unwrap_or(10).clamp(1, 10_000),
            input_instance: connection.input_instance,
            input_size: connection.input_size.unwrap_or(0),
            output_instance: connection.output_instance,
            output_size: connection.output_size.unwrap_or(0),
            config_instance: connection.config_instance,
            config_data: connection
                .config_data
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect(),
            run_idle_output: connection.run_idle_output,
            run_idle_input: connection.run_idle_input,
            multiplier: 2,
            priority: connection.priority.clone(),
            product: self.label(),
            key: keyed.then(|| self.key()),
        }
    }
}

struct Tables {
    params: std::collections::HashMap<String, Param>,
    assemblies: std::collections::HashMap<String, Assembly>,
}

impl Tables {
    fn param(&self, text: &str) -> Option<&Param> {
        self.params
            .get(&reference(text, "Param")?.to_ascii_lowercase())
    }
    fn assembly(&self, text: &str) -> Option<&Assembly> {
        let t = text.trim();
        let name = reference(t, "Assem").or_else(|| reference(t, "ProxyAssem"))?;
        self.assemblies.get(&name.to_ascii_lowercase())
    }
    /// A size field: a number, a parameter's default, or else the format's size.
    fn size(&self, size: &str, format: &str) -> Option<u32> {
        if let Some(n) = number(size) {
            return u32::try_from(n).ok();
        }
        if let Some(param) = self.param(size) {
            return param.default.and_then(|d| u32::try_from(d).ok());
        }
        if let Some(assembly) = self.assembly(format) {
            return self.assembly_size(assembly, 0);
        }
        self.param(format).map(|p| p.size)
    }
    fn assembly_size(&self, assembly: &Assembly, depth: usize) -> Option<u32> {
        if let Some(size) = assembly.size {
            return Some(size);
        }
        if depth > 8 || assembly.members.is_empty() {
            return None;
        }
        let mut bits = 0u32;
        for (size, member) in &assembly.members {
            bits += match size {
                Some(b) => *b,
                None => match (self.assembly(member), self.param(member)) {
                    (Some(inner), _) => self.assembly_size(inner, depth + 1)? * 8,
                    (_, Some(param)) => param.size * 8,
                    _ => return None,
                },
            };
        }
        Some(bits.div_ceil(8))
    }
    /// The configuration bytes of an assembly: its parameters' defaults, little-endian.
    fn assembly_data(&self, assembly: &Assembly, depth: usize, bits: &mut Vec<bool>) -> Option<()> {
        if depth > 8 {
            return None;
        }
        for (size, member) in &assembly.members {
            if let Some(inner) = self.assembly(member) {
                self.assembly_data(inner, depth + 1, bits)?;
                continue;
            }
            let param = self.param(member);
            let width = size.or(param.map(|p| p.size * 8))?;
            let value = param.and_then(|p| p.default).unwrap_or(0);
            for bit in 0..width {
                bits.push(bit < 64 && (value >> bit) & 1 == 1);
            }
        }
        Some(())
    }
    /// An assembly's instance: from its path, else the number in its name.
    fn instance(&self, text: &str) -> Option<u32> {
        let name = reference(text, "Assem")?;
        if let Some(assembly) = self.assemblies.get(&name.to_ascii_lowercase()) {
            if let Ok(segments) = path_segments(&assembly.path, self) {
                if let Some((_, instance)) =
                    segments.iter().find(|(kind, _)| *kind == Segment::Instance)
                {
                    return Some(*instance);
                }
            }
        }
        name[5..].parse().ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Segment {
    Class,
    Instance,
    Point,
}

/// The logical segments of a path and a data segment's bytes.
type PathParts = (Vec<(Segment, u32)>, Vec<u8>);

/// Reads a connection path (hex bytes, `AssemN` and `ParamN`).
fn path_parts(path: &str, tables: &Tables) -> Result<PathParts, String> {
    #[derive(Clone, Copy)]
    enum Tok {
        Byte(u8),
        Value(u32),
    }
    let mut toks = Vec::new();
    for token in path.split_whitespace() {
        if let Some(param) = tables.param(token) {
            let value = param
                .default
                .ok_or_else(|| format!("{token} has no default value"))?;
            toks.push(Tok::Value(
                u32::try_from(value).map_err(|_| format!("{token}: {value}"))?,
            ));
        } else if reference(token, "Assem").is_some() {
            toks.push(Tok::Value(
                tables
                    .instance(token)
                    .ok_or_else(|| format!("{token}: unknown assembly"))?,
            ));
        } else {
            let byte =
                u8::from_str_radix(token, 16).map_err(|_| format!("the path has {token}"))?;
            toks.push(Tok::Byte(byte));
        }
    }
    let mut segments = Vec::new();
    let mut data = Vec::new();
    let mut i = 0;
    let value = |toks: &[Tok], i: usize| -> Result<u32, String> {
        match toks.get(i) {
            Some(Tok::Byte(b)) => Ok(u32::from(*b)),
            Some(Tok::Value(v)) => Ok(*v),
            None => Err("the path is cut short".into()),
        }
    };
    while i < toks.len() {
        let Tok::Byte(kind) = toks[i] else {
            return Err("the path has a value where a segment starts".into());
        };
        let (segment, wide) = match kind {
            0x20 => (Some(Segment::Class), false),
            0x21 => (Some(Segment::Class), true),
            0x24 => (Some(Segment::Instance), false),
            0x25 => (Some(Segment::Instance), true),
            0x2C => (Some(Segment::Point), false),
            0x2D => (Some(Segment::Point), true),
            0x34 => {
                // An electronic key: format 4 and eight bytes.
                i += 10;
                continue;
            }
            0x80 => {
                let words = value(&toks, i + 1)? as usize;
                for n in 0..words * 2 {
                    data.push(value(&toks, i + 2 + n)? as u8);
                }
                i += 2 + words * 2;
                continue;
            }
            other => return Err(format!("the path has the segment {other:02X}")),
        };
        let number = if wide {
            // A pad byte, then the 16-bit value (or one symbolic value).
            match toks.get(i + 2) {
                Some(Tok::Value(v)) => {
                    i += 3;
                    *v
                }
                _ => {
                    let low = value(&toks, i + 2)?;
                    let high = value(&toks, i + 3)?;
                    i += 4;
                    low | high << 8
                }
            }
        } else {
            let v = value(&toks, i + 1)?;
            i += 2;
            v
        };
        if let Some(segment) = segment {
            segments.push((segment, number));
        }
    }
    Ok((segments, data))
}

fn path_segments(path: &str, tables: &Tables) -> Result<Vec<(Segment, u32)>, String> {
    path_parts(path, tables).map(|(s, _)| s)
}

/// The first bit set in a field of four, as a priority.
fn priority(bits: u32) -> String {
    match bits & 0xF {
        b if b & 0b0100 != 0 => "scheduled",
        b if b & 0b0010 != 0 => "high",
        b if b & 0b1000 != 0 => "urgent",
        b if b & 0b0001 != 0 => "low",
        _ => "scheduled",
    }
    .into()
}

/// Reads an EDS file.
pub fn parse(text: &str) -> Result<Eds, String> {
    let sections = lex(text)?;
    let section = |name: &str| sections.iter().find(|s| s.name.eq_ignore_ascii_case(name));
    let get = |section: &Section, key: &str| -> Option<Vec<Value>> {
        section
            .entries
            .iter()
            .find(|e| e.key.eq_ignore_ascii_case(key))
            .map(|e| e.values.clone())
    };
    let device = section("Device").ok_or("the file has no [Device] section")?;
    let int = |key: &str| -> Result<i64, String> {
        get(device, key)
            .and_then(|v| v.first().and_then(|v| number(v.word())))
            .ok_or_else(|| format!("[Device] has no {key}"))
    };
    let text_of = |key: &str| {
        get(device, key)
            .and_then(|v| v.first().map(Value::text))
            .unwrap_or_default()
    };
    let narrow = |key: &str| -> Result<u16, String> {
        u16::try_from(int(key)?).map_err(|_| format!("[Device] {key} is too large"))
    };
    let mut tables = Tables {
        params: Default::default(),
        assemblies: Default::default(),
    };
    if let Some(params) = section("Params") {
        for entry in params
            .entries
            .iter()
            .filter(|e| reference(&e.key, "Param").is_some())
        {
            let at = |i: usize| {
                entry
                    .values
                    .get(i)
                    .map(|v| v.word().to_owned())
                    .unwrap_or_default()
            };
            tables.params.insert(
                entry.key.to_ascii_lowercase(),
                Param {
                    size: number(&at(5))
                        .and_then(|n| u32::try_from(n).ok())
                        .unwrap_or(0),
                    default: number(&at(11)),
                },
            );
        }
    }
    if let Some(assemblies) = section("Assembly") {
        for entry in assemblies.entries.iter().filter(|e| {
            reference(&e.key, "Assem").is_some() || reference(&e.key, "ProxyAssem").is_some()
        }) {
            let v = &entry.values;
            let members = v
                .get(6..)
                .unwrap_or_default()
                .chunks(2)
                .map(|pair| {
                    (
                        number(pair[0].word()).and_then(|n| u32::try_from(n).ok()),
                        pair.get(1).map(|r| r.word().to_owned()).unwrap_or_default(),
                    )
                })
                .filter(|(size, member)| size.is_some() || !member.is_empty())
                .collect();
            tables.assemblies.insert(
                entry.key.to_ascii_lowercase(),
                Assembly {
                    path: v.get(1).map(Value::text).unwrap_or_default(),
                    size: v
                        .get(2)
                        .and_then(|s| number(s.word()))
                        .and_then(|n| u32::try_from(n).ok()),
                    members,
                },
            );
        }
    }
    let mut connections = Vec::new();
    if let Some(manager) = section("Connection Manager") {
        for entry in &manager.entries {
            let Some(name) = reference(&entry.key, "Connection") else {
                continue;
            };
            let number_of = name[10..].parse().unwrap_or(0);
            let v = &entry.values;
            let word = |i: usize| v.get(i).map(|v| v.word().to_owned()).unwrap_or_default();
            if v.len() < 15 {
                return Err(format!("{} has {} fields, not 15", entry.key, v.len()));
            }
            let trigger = number(&word(0)).unwrap_or(0) as u32;
            let params = number(&word(1)).unwrap_or(0) as u32;
            let mut problems = Vec::new();
            let application = match (trigger >> 24) & 0xF {
                b if b & 0b0100 != 0 => "exclusive-owner",
                b if b & 0b0010 != 0 => "input-only",
                b if b & 0b0001 != 0 => "listen-only",
                b if b & 0b1000 != 0 => "redundant-owner",
                _ => "",
            };
            if trigger & 0x0002 == 0 {
                problems.push("not a class 1 connection".to_owned());
            }
            if trigger & (1 << 16) == 0 {
                problems.push("not cyclic".to_owned());
            }
            // T→O: point-to-point (bit 22) is what the runtime asks for.
            if params & (1 << 22) == 0 {
                problems.push("T→O is multicast only".to_owned());
            }
            if params & (1 << 18) == 0 && params & (1 << 16) == 0 {
                problems.push("O→T is not point-to-point".to_owned());
            }
            let path_text = v.get(14).map(Value::text).unwrap_or_default();
            let (segments, path_data) = match path_parts(&path_text, &tables) {
                Ok(parts) => parts,
                Err(e) => {
                    problems.push(format!("path: {e}"));
                    (Vec::new(), Vec::new())
                }
            };
            let config_instance = segments
                .iter()
                .find(|(s, _)| *s == Segment::Instance)
                .map_or(0, |(_, n)| *n);
            let points: Vec<u32> = segments
                .iter()
                .filter(|(s, _)| *s == Segment::Point)
                .map(|(_, n)| *n)
                .collect();
            let (output_instance, input_instance) = match points.as_slice() {
                [output, input, ..] => (*output, *input),
                [input] => (0, *input),
                [] => {
                    problems.push("the path has no connection points".to_owned());
                    (0, 0)
                }
            };
            let fit = |size: Option<u32>, problems: &mut Vec<String>, what: &str| -> Option<u16> {
                let size = size?;
                if size > u32::from(crate::eip_view::MAX_ASSEMBLY) {
                    problems.push(format!("{what} has {size} bytes (more than 505)"));
                }
                u16::try_from(size).ok()
            };
            let output_size = fit(tables.size(&word(3), &word(4)), &mut problems, "O→T");
            let input_size = fit(tables.size(&word(6), &word(7)), &mut problems, "T→O");
            // Configuration: the path's data segment, else the target configuration format.
            let config_data = if !path_data.is_empty() {
                path_data
            } else if let Some(assembly) = tables.assembly(&word(11)) {
                let mut bits = Vec::new();
                let mut bytes = match tables.assembly_data(assembly, 0, &mut bits) {
                    Some(()) => bits
                        .chunks(8)
                        .map(|byte| {
                            byte.iter()
                                .enumerate()
                                .fold(0u8, |a, (i, &b)| a | (u8::from(b) << i))
                        })
                        .collect(),
                    None => Vec::new(),
                };
                if let Some(size) = number(&word(10)).and_then(|n| usize::try_from(n).ok()) {
                    bytes.resize(size, 0);
                }
                bytes
            } else {
                number(&word(10))
                    .and_then(|n| usize::try_from(n).ok())
                    .map_or(Vec::new(), |n| vec![0; n])
            };
            if config_data.len() > 400 {
                problems.push("the configuration has more than 400 bytes".to_owned());
            }
            if config_instance == 0 && !config_data.is_empty() {
                problems.push("configuration data without a configuration instance".to_owned());
            }
            let rpi = |field: &str| -> Option<u32> {
                let micro =
                    number(field).or_else(|| tables.param(field).and_then(|p| p.default))?;
                u32::try_from(micro).ok().map(|us| us.div_ceil(1000).max(1))
            };
            connections.push(Connection {
                number: number_of,
                name: v.get(12).map(Value::text).unwrap_or_default(),
                application: application.into(),
                input_instance,
                input_size,
                output_instance,
                output_size,
                config_instance,
                config_data,
                run_idle_output: (params >> 8) & 0x7 == 4,
                run_idle_input: (params >> 12) & 0x7 == 4,
                rpi_ms: rpi(&word(2)).or_else(|| rpi(&word(5))),
                priority: priority(params >> 24),
                problems,
            });
        }
    }
    connections.sort_by_key(|c| c.number);
    Ok(Eds {
        vendor_id: narrow("VendCode")?,
        vendor_name: text_of("VendName"),
        device_type: narrow("ProdType")?,
        product_code: narrow("ProdCode")?,
        major: u8::try_from(int("MajRev")?)
            .map_err(|_| "[Device] MajRev is too large".to_string())?,
        minor: u8::try_from(int("MinRev")?)
            .map_err(|_| "[Device] MinRev is too large".to_string())?,
        product_name: text_of("ProdName"),
        connections,
    })
}

/// An EDS file's text: UTF-8, else Latin-1 as many makers write them.
pub fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An invented adapter (vendor 9999 is no real maker) with the forms an EDS file uses: a
    /// size from the format assembly's members, a size from a parameter, a symbolic path, a
    /// configuration assembly of parameters, an input-only connection with a heartbeat and a
    /// multicast-only listen-only connection.
    pub(crate) const SAMPLE: &str = r#"$ An invented adapter for the tests
[File]
        DescText = "Test adapter";
        Revision = 1.0;

[Device]
        VendCode = 9999;
        VendName = "Test" " Maker";   $ joined strings
        ProdType = 12;
        ProdTypeStr = "Communications Adapter";
        ProdCode = 0x16B;
        MajRev = 2;
        MinRev = 3;
        ProdName = "IO-16";

[Params]
        Param1 =
                0, ,, 0x0000, 0xC7, 2,
                "Filter time", "ms", "",
                0, 100, 10,
                ,,,, ,,,, ;
        Param2 =
                0, ,, 0x0000, 0xC6, 1,
                "Mode", "", "",
                0, 3, 2,
                ,,,, ,,,, ;
        Param3 =
                0, ,, 0x0000, 0xC8, 4,
                "RPI", "us", "",
                1000, 100000, 20000,
                ,,,, ,,,, ;
        Param4 =
                0, ,, 0x0000, 0xC7, 2,
                "Output size", "", "",
                0, 64, 6,
                ,,,, ,,,, ;

[Assembly]
        Object_Name = "Assembly Object";
        Assem100 = "Outputs", "20 04 24 64", , 0x0000, ,, ,Assem110;
        Assem110 = "Output words", "", 4, 0x0000, ,,;
        Assem101 = "Inputs", "20 04 24 65", , 0x0000, ,,
                16, , 16, , 32,;
        Assem102 = "Configuration", "20 04 24 66", , 0x0000, ,,
                16, Param1, 8, Param2;

[Connection Manager]
        Object_Name = "Connection Manager Object";
        Connection1 =
                0x04010002, 0x44640405,
                Param3, , Assem100,
                Param3, , Assem101,
                ,,
                3, Assem102,
                "Exclusive Owner", "",
                "20 04 24 Assem102 2C Assem100 2C Assem101";
        Connection2 =
                0x02010002, 0x44640305,
                , 0, ,
                , , Assem101,
                ,,
                ,,
                "Input Only", "",
                "20 04 2C C6 2C 65";
        Connection3 =
                0x02010002, 0x44640405,
                , Param4, ,
                , 8, ,
                ,,
                ,,
                "Owner with data", "",
                "20 04 24 66 2C 64 2C 65 80 01 0A 00";
        Connection4 =
                0x01010002, 0x44240305,
                , 0, ,
                , , Assem101,
                ,,
                ,,
                "Listen Only", "",
                "20 04 2C C7 2C 65";
"#;

    #[test]
    fn the_identity_and_the_connections_are_read() {
        let eds = parse(SAMPLE).unwrap();
        assert_eq!(
            (
                eds.vendor_id,
                eds.device_type,
                eds.product_code,
                eds.major,
                eds.minor
            ),
            (9999, 12, 0x16B, 2, 3)
        );
        assert_eq!(eds.label(), "Test Maker IO-16");
        assert_eq!(eds.connections.len(), 4);
        let owner = &eds.connections[0];
        assert_eq!(
            (owner.name.as_str(), owner.application.as_str()),
            ("Exclusive Owner", "exclusive-owner")
        );
        assert_eq!(
            (
                owner.config_instance,
                owner.output_instance,
                owner.input_instance
            ),
            (102, 100, 101)
        );
        // O→T from the nested assembly, T→O from the members (16 + 16 + 32 bits).
        assert_eq!((owner.output_size, owner.input_size), (Some(4), Some(8)));
        // The configuration's parameters with their defaults: 10 (16 bits) and 2 (8 bits).
        assert_eq!(owner.config_data, [10, 0, 2]);
        assert!(owner.run_idle_output && !owner.run_idle_input);
        assert_eq!(owner.rpi_ms, Some(20));
        assert_eq!(owner.priority, "scheduled");
        assert!(owner.problems.is_empty(), "{:?}", owner.problems);
        let input = &eds.connections[1];
        assert_eq!(
            (
                input.application.as_str(),
                input.config_instance,
                input.output_instance,
                input.input_instance
            ),
            ("input-only", 0, 198, 101)
        );
        assert_eq!((input.output_size, input.input_size), (Some(0), Some(8)));
        assert!(!input.run_idle_output, "a heartbeat has no run/idle header");
        assert!(input.problems.is_empty(), "{:?}", input.problems);
        // A size from a parameter, a literal size and data in the path.
        let data = &eds.connections[2];
        assert_eq!((data.output_size, data.input_size), (Some(6), Some(8)));
        assert_eq!(data.config_data, [0x0A, 0x00]);
        // Listen-only with a multicast T→O: the runtime cannot open it.
        assert!(eds.connections[3]
            .problems
            .iter()
            .any(|p| p.contains("multicast")));
    }

    #[test]
    fn a_connection_becomes_a_devices_settings() {
        let eds = parse(SAMPLE).unwrap();
        let settings = eds.settings(&eds.connections[0], true);
        assert_eq!(
            (
                settings.input_instance,
                settings.input_size,
                settings.output_instance,
                settings.output_size
            ),
            (101, 8, 100, 4)
        );
        assert_eq!(
            (settings.config_instance, settings.config_data.as_str()),
            (102, "0A0002")
        );
        assert_eq!(settings.rpi_ms, 20);
        assert_eq!(settings.product, "Test Maker IO-16");
        assert_eq!(settings.key.unwrap().product_code, 0x16B);
        assert!(crate::eip_view::check_settings(&settings).is_ok());
        let input = eds.settings(&eds.connections[1], false);
        assert_eq!(
            (input.config_instance, input.output_size, input.key),
            (0, 0, None)
        );
        assert!(crate::eip_view::check_settings(&input).is_ok());
    }

    #[test]
    fn broken_files_are_refused_with_the_place() {
        assert!(parse("[Device]\n VendCode = 1;\n")
            .unwrap_err()
            .contains("ProdType"));
        assert!(parse("[Device]\n ProdName = \"open\n")
            .unwrap_err()
            .contains("not closed"));
        assert!(parse("[Device]\n VendCode = 1\n")
            .unwrap_err()
            .contains("';'"));
        let short = SAMPLE.replace("\"Input Only\", \"\",", "");
        assert!(parse(&short).unwrap_err().contains("Connection2"));
    }

    /// A maker's EDS file (not in the repository): PROCERION_EDS=path.
    #[test]
    #[ignore]
    fn a_makers_file_is_read() {
        let path = std::env::var("PROCERION_EDS").expect("PROCERION_EDS");
        let eds = parse(&decode(std::fs::read(path).unwrap())).unwrap();
        println!(
            "{} ({}/{}/{} {}.{})",
            eds.label(),
            eds.vendor_id,
            eds.device_type,
            eds.product_code,
            eds.major,
            eds.minor
        );
        for c in &eds.connections {
            println!("{c:?}");
        }
    }
}
