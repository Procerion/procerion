//! A field device's own register list (F1, Studio 0.999.229): imported from the CSV file a
//! maker publishes (or one written by hand), checked by the rules the runtime reads points by,
//! kept on the device in the project, and exported again as CSV or as the device catalog's
//! `[[point]]` tables (to add the device to the catalog).
//!
//! The import knows the usual column names (English and Norwegian) and values: `holding`,
//! `4x`, `HR` or function code 3; `int16`, `S16`, `signed`; `R/W`; Modicon addresses (40001 =
//! holding register 0) when the file has no function column or every address carries its
//! function's prefix; and lists that count from 1.
use crate::device_catalog::{Channel, Direction as Way};
use crate::io_topology::{FieldPoint, PointReading};
use std::collections::{BTreeMap, BTreeSet};

/// Most points of one device (the runtime's `modbus_points::MAX_POINTS`).
pub const MAX_POINTS: usize = 1024;
/// Most errors an import lists.
const MAX_ERRORS: usize = 10;

pub const FUNCTIONS: [&str; 4] = ["coil", "discrete", "input", "holding"];
pub const FORMATS: [&str; 6] = ["bool", "int16", "uint16", "int32", "uint32", "float32"];
pub const DIRECTIONS: [&str; 3] = ["input", "output", "inout"];

/// The point as the catalog's channel model has it (what the layout and the build read).
pub fn channel(point: &FieldPoint) -> Channel {
    let mut modbus = serde_json::json!({
        "function": point.function,
        "address": point.address,
        "format": point.format,
    });
    if !point.word_order.is_empty() {
        modbus["word_order"] = point.word_order.clone().into();
    }
    if let Some(bit) = point.bit {
        modbus["bit"] = bit.into();
    }
    Channel {
        name: point.name.clone(),
        count: 1,
        direction: match point.direction.as_str() {
            "output" => Way::Output,
            "inout" => Way::InOut,
            _ => Way::Input,
        },
        kind: point.kind.clone(),
        unit: (!point.unit.is_empty()).then(|| point.unit.clone()),
        scale: point.scale,
        offset: point.offset,
        point: true,
        description: if point.description.is_empty() {
            BTreeMap::new()
        } else {
            BTreeMap::from([("en".to_string(), point.description.clone())])
        },
        protocol: BTreeMap::from([("modbus".to_string(), modbus)]),
    }
}

/// The reading settings as the runtime's `communication` of the device.
pub fn communication(reading: &PointReading) -> serde_json::Value {
    let mut value = serde_json::json!({
        "max_registers": reading.max_registers,
        "max_gap": reading.max_gap,
        "write_multiple": reading.write_multiple,
    });
    if !reading.word_order.is_empty() {
        value["word_order"] = reading.word_order.clone().into();
    }
    value
}

/// Whether the reading settings are within what the runtime takes.
pub fn check_reading(reading: &PointReading) -> Result<(), String> {
    if !(1..=120).contains(&reading.max_registers) || reading.max_gap > 64 {
        return Err(
            crate::i18n::tr("Største lesing må være 1–120 registre og største hull 0–64.")
                .to_owned(),
        );
    }
    if !["", "big", "little"].contains(&reading.word_order.as_str()) {
        return Err(crate::i18n::tr("Ordrekkefølgen må være big eller little.").to_owned());
    }
    Ok(())
}

/// Whether `name` can name a point: an IEC identifier of at most 64 characters.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    name.len() <= 64
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.contains("__")
}

/// One point by the runtime's rules (`modbus_points::Setup::check`); the error names it.
pub fn check_point(point: &FieldPoint) -> Result<(), String> {
    let fail = |text: &str| Err(format!("{}: {}", point.name, crate::i18n::tr(text)));
    if !valid_name(&point.name) {
        return Err(crate::i18n::format(
            "{}: ikke et gyldig IEC-navn",
            &[&point.name],
        ));
    }
    if !DIRECTIONS.contains(&point.direction.as_str()) {
        return fail("retningen må være input, output eller inout");
    }
    if crate::field_points::type_bytes(&point.kind).is_none() {
        return fail("typen må være BOOL, SINT, USINT, BYTE, INT, UINT, WORD, DINT, UDINT, DWORD, LINT, ULINT, LWORD, REAL eller LREAL");
    }
    if !FUNCTIONS.contains(&point.function.as_str()) {
        return fail("funksjonen må være coil, discrete, input eller holding");
    }
    if !FORMATS.contains(&point.format.as_str()) {
        return fail("formatet må være bool, int16, uint16, int32, uint32 eller float32");
    }
    if !["", "big", "little"].contains(&point.word_order.as_str()) {
        return fail("ordrekkefølgen må være big eller little");
    }
    let bits = matches!(point.function.as_str(), "coil" | "discrete");
    if bits {
        if point.format != "bool" || point.kind != "BOOL" || point.bit.is_some() {
            return fail("en coil eller discrete input er en BOOL med formatet bool");
        }
    } else if point.format == "bool" {
        return fail("formatet bool er for coils og discrete inputs");
    }
    if let Some(bit) = point.bit {
        if bit > 15 || point.kind != "BOOL" || !matches!(point.format.as_str(), "int16" | "uint16")
        {
            return fail("en registerbit (0–15) er en BOOL i et 16-bits register");
        }
        if point.direction != "input" {
            return fail("én bit i et register kan ikke skrives alene");
        }
    }
    if point.direction != "input" && matches!(point.function.as_str(), "discrete" | "input") {
        return fail("discrete inputs og input-registre kan ikke skrives");
    }
    let words = if matches!(point.format.as_str(), "int32" | "uint32" | "float32") {
        2
    } else {
        1
    };
    if u32::from(point.address) + words > 0x1_0000 {
        return fail("adressen ligger utenfor enheten");
    }
    if point.scale.is_some_and(|s| !s.is_finite() || s == 0.0)
        || point.offset.is_some_and(|o| !o.is_finite())
    {
        return fail("skala og forskyvning må være endelige tall (skala ikke 0)");
    }
    if point.unit.chars().count() > 16 || point.description.chars().count() > 200 {
        return fail("enheten kan ha 16 tegn og beskrivelsen 200");
    }
    Ok(())
}

/// The whole list: every point, at most `MAX_POINTS`, names unique.
pub fn check(points: &[FieldPoint]) -> Result<(), String> {
    if points.len() > MAX_POINTS {
        return Err(crate::i18n::format(
            "En enhet kan ha høyst {} punkter.",
            &[&MAX_POINTS.to_string()],
        ));
    }
    let mut names = BTreeSet::new();
    for point in points {
        check_point(point)?;
        if !names.insert(point.name.to_ascii_uppercase()) {
            return Err(crate::i18n::format(
                "{}: navnet er brukt før",
                &[&point.name],
            ));
        }
    }
    Ok(())
}

/// An imported list and what the import did on its own.
#[derive(Debug)]
pub struct Import {
    pub points: Vec<FieldPoint>,
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Column {
    Name,
    Direction,
    Type,
    Function,
    Address,
    Format,
    WordOrder,
    Bit,
    Scale,
    Offset,
    Unit,
    Description,
}

/// Small letters and digits only, æøå written out: how column names and values are compared.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in text.trim().chars().flat_map(char::to_lowercase) {
        match c {
            'æ' => out.push_str("ae"),
            'ø' | 'ö' => out.push('o'),
            'å' | 'ä' => out.push('a'),
            c if c.is_ascii_alphanumeric() => out.push(c),
            _ => {}
        }
    }
    out
}

fn column(header: &str) -> Option<Column> {
    Some(match plain(header).as_str() {
        "name" | "navn" | "punkt" | "point" | "signal" | "tag" | "variable" | "variabel"
        | "parameter" => Column::Name,
        "direction" | "retning" | "access" | "tilgang" | "rw" | "readwrite" | "mode" => {
            Column::Direction
        }
        "type" | "datatype" | "iectype" | "iec" | "plctype" => Column::Type,
        "function" | "funksjon" | "fc" | "functioncode" | "registertype" | "table" | "tabell"
        | "objecttype" | "registerkind" => Column::Function,
        "address" | "adresse" | "register" | "reg" | "addr" | "registeraddress"
        | "registeradresse" | "startaddress" => Column::Address,
        "format" | "dataformat" | "encoding" | "koding" | "valuetype" | "datatypemodbus" => {
            Column::Format
        }
        "wordorder" | "ordrekkefolge" | "wordswap" | "byteorder" | "endianness" => {
            Column::WordOrder
        }
        "bit" | "bitnumber" | "bitnr" => Column::Bit,
        "scale" | "skala" | "factor" | "faktor" | "multiplier" | "gain" | "scaling"
        | "skalering" => Column::Scale,
        "offset" | "forskyvning" => Column::Offset,
        "unit" | "enhet" | "eining" | "units" => Column::Unit,
        "description" | "beskrivelse" | "comment" | "kommentar" | "text" | "tekst" | "remark" => {
            Column::Description
        }
        _ => return None,
    })
}

fn direction(text: &str) -> Option<&'static str> {
    Some(match plain(text).as_str() {
        "" | "input" | "in" | "r" | "read" | "ro" | "readonly" | "lese" | "les" | "inngang"
        | "i" => "input",
        "output" | "out" | "w" | "write" | "wo" | "writeonly" | "skrive" | "skriv" | "utgang"
        | "o" => "output",
        "inout" | "rw" | "readwrite" | "leseskrive" | "lesskriv" | "io" | "wr" => "inout",
        _ => return None,
    })
}

fn function(text: &str) -> Option<&'static str> {
    Some(match plain(text).as_str() {
        "coil" | "coils" | "0x" | "1" | "5" | "15" | "01" | "05" | "do" | "digitaloutput"
        | "co" => "coil",
        "discrete" | "discreteinput" | "discreteinputs" | "1x" | "2" | "02" | "di"
        | "digitalinput" | "inputstatus" | "contact" => "discrete",
        "input" | "inputregister" | "inputregisters" | "ir" | "3x" | "4" | "04" | "analoginput" => {
            "input"
        }
        "holding" | "holdingregister" | "holdingregisters" | "hr" | "4x" | "3" | "03" | "6"
        | "06" | "16" => "holding",
        _ => return None,
    })
}

/// The format, and a word order the format names (`FLOAT32_CDAB`).
fn format(text: &str) -> Option<(&'static str, Option<&'static str>)> {
    let plain = plain(text);
    let (stem, order) = if let Some(stem) = plain
        .strip_suffix("abcd")
        .or_else(|| plain.strip_suffix("be"))
    {
        (stem.to_owned(), Some("big"))
    } else if let Some(stem) = plain
        .strip_suffix("cdab")
        .or_else(|| plain.strip_suffix("swapped"))
    {
        (stem.to_owned(), Some("little"))
    } else {
        (plain, None)
    };
    let format = match stem.as_str() {
        "bool" | "bit" | "boolean" | "binary" => "bool",
        "int16" | "s16" | "i16" | "short" | "int" | "signed" | "signed16" | "sint16"
        | "integer" => "int16",
        "uint16" | "u16" | "word" | "unsigned" | "unsigned16" | "ushort" | "uint" => "uint16",
        "int32" | "s32" | "i32" | "long" | "dint" | "signed32" | "sint32" => "int32",
        "uint32" | "u32" | "udint" | "dword" | "unsigned32" | "ulong" => "uint32",
        "float32" | "float" | "f32" | "real" | "ieee754" | "single" | "float32bit" | "real32" => {
            "float32"
        }
        "" => return Some(("", order)),
        _ => return None,
    };
    Some((format, order))
}

fn word_order(text: &str) -> Option<&'static str> {
    Some(match plain(text).as_str() {
        "" => "",
        "big" | "bigendian" | "abcd" | "hilo" | "highlow" | "msw" | "mswfirst" | "normal"
        | "no" | "nei" => "big",
        "little" | "littleendian" | "cdab" | "lohi" | "lowhigh" | "swap" | "swapped" | "lsw"
        | "lswfirst" | "yes" | "ja" => "little",
        _ => return None,
    })
}

fn kind(text: &str) -> Option<String> {
    let upper = text.trim().to_ascii_uppercase();
    let upper = match upper.as_str() {
        "FLOAT" | "FLOAT32" => "REAL".to_owned(),
        "DOUBLE" | "FLOAT64" => "LREAL".to_owned(),
        "BOOLEAN" => "BOOL".to_owned(),
        _ => upper,
    };
    crate::field_points::type_bytes(&upper).map(|_| upper)
}

/// A number with a decimal point or comma, or a fraction (`1/10`).
fn number(text: &str) -> Option<f64> {
    let text = text
        .trim()
        .trim_start_matches(['x', 'X', '*', '×'])
        .trim()
        .replace(',', ".");
    if let Some((a, b)) = text.split_once('/') {
        let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
        return (b != 0.0).then_some(a / b).filter(|v| v.is_finite());
    }
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// An address in decimal or `0x` hex.
fn address(text: &str) -> Option<u32> {
    let text = text.trim();
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

/// A Modicon address (`40001`, `300001`): the function its first digit names and the address
/// from 0.
fn modicon(text: &str) -> Option<(&'static str, u32)> {
    let text = text.trim();
    if !(text.len() == 5 || text.len() == 6) || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let function = match text.as_bytes()[0] {
        b'0' => "coil",
        b'1' => "discrete",
        b'3' => "input",
        b'4' => "holding",
        _ => return None,
    };
    let number: u32 = text[1..].parse().ok()?;
    (number >= 1).then(|| (function, number - 1))
}

/// An IEC name from a register list's name: letters and digits, words joined with `_`, æøå
/// written out, a letter first.
pub fn identifier(text: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in text.trim().chars() {
        let part = match c {
            'æ' => "ae".to_owned(),
            'Æ' => "Ae".to_owned(),
            'ø' | 'ö' => "o".to_owned(),
            'Ø' | 'Ö' => "O".to_owned(),
            'å' | 'ä' => "a".to_owned(),
            'Å' | 'Ä' => "A".to_owned(),
            'ü' => "u".to_owned(),
            'Ü' => "U".to_owned(),
            c if c.is_ascii_alphanumeric() => c.to_string(),
            _ => {
                gap = true;
                continue;
            }
        };
        if gap && !out.is_empty() {
            out.push('_');
        }
        gap = false;
        out.push_str(&part);
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert_str(0, "P_");
    }
    out.truncate(60);
    out.trim_end_matches('_').to_owned()
}

/// The point list in a CSV text (`;`, `,` or tab between fields; the first row names the
/// columns). `one_based`: the list counts registers from 1. Nothing is kept on an error.
pub fn from_csv(text: &str, one_based: bool) -> Result<Import, String> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let separator = [';', '\t', ',']
        .into_iter()
        .max_by_key(|s| first.matches(*s).count())
        .filter(|s| first.contains(*s))
        .unwrap_or(';');
    let rows = crate::recipes::parse_csv_with(text, separator);
    let mut rows = rows.into_iter().enumerate().filter(|(_, row)| {
        row.iter().any(|f| !f.trim().is_empty()) && !row[0].trim_start().starts_with('#')
    });
    let Some((_, header)) = rows.next() else {
        return Err(crate::i18n::tr("Filen er tom.").to_owned());
    };
    let columns: Vec<Option<Column>> = header.iter().map(|h| column(h)).collect();
    let has = |c: Column| columns.contains(&Some(c));
    if !has(Column::Name) || !has(Column::Address) {
        return Err(crate::i18n::format(
            "Første rad må navngi kolonnene, minst navn og adresse (fant: {}).",
            &[&header.join(", ")],
        ));
    }
    let mut errors = Vec::new();
    let mut notes = Vec::new();
    // First pass: the fields of every row.
    let mut parsed: Vec<(usize, BTreeMap<Column, String>)> = Vec::new();
    for (number, row) in rows {
        let mut fields = BTreeMap::new();
        for (index, value) in row.iter().enumerate() {
            if let Some(Some(column)) = columns.get(index) {
                fields
                    .entry(*column)
                    .or_insert_with(|| value.trim().to_owned());
            }
        }
        parsed.push((number + 1, fields));
    }
    if parsed.is_empty() {
        return Err(crate::i18n::tr("Filen har ingen punkter.").to_owned());
    }
    if parsed.len() > MAX_POINTS {
        return Err(crate::i18n::format(
            "En enhet kan ha høyst {} punkter.",
            &[&MAX_POINTS.to_string()],
        ));
    }
    // Modicon addresses where a function is given: only when every such row has its
    // function's prefix (a holding register 40001 is also a plain address).
    let given = |f: &BTreeMap<Column, String>| {
        f.get(&Column::Function)
            .filter(|t| !t.is_empty())
            .and_then(|t| function(t))
    };
    let with_function: Vec<_> = parsed.iter().filter(|(_, f)| given(f).is_some()).collect();
    let modicon_given = !with_function.is_empty()
        && with_function.iter().all(|(_, f)| {
            let address = f.get(&Column::Address).map_or("", String::as_str);
            modicon(address).is_some_and(|(prefix, _)| Some(prefix) == given(f))
        });
    if modicon_given {
        notes.push(
            crate::i18n::tr("Adressene er lest som Modicon-adresser (40001 = holding-register 0).")
                .to_owned(),
        );
    }
    let mut names = BTreeSet::new();
    let mut points = Vec::new();
    for (line, fields) in parsed {
        let field = |c: Column| fields.get(&c).map_or("", String::as_str);
        let mut error = |text: String| {
            if errors.len() < MAX_ERRORS {
                errors.push(crate::i18n::format(
                    "Linje {}: {}",
                    &[&line.to_string(), &text],
                ));
            }
        };
        let source_name = field(Column::Name);
        if source_name.is_empty() {
            error(crate::i18n::tr("navnet mangler").to_owned());
            continue;
        }
        // Function and address.
        let address_text = field(Column::Address);
        let (function_name, raw) = match (given(&fields), field(Column::Function).is_empty()) {
            (Some(f), _) if modicon_given => (f, modicon(address_text).map(|(_, a)| a)),
            (Some(f), _) => (
                f,
                address(address_text).map(|a| if one_based { a.wrapping_sub(1) } else { a }),
            ),
            (None, true) => match modicon(address_text) {
                Some((f, a)) => (f, Some(a)),
                None => {
                    error(crate::i18n::format(
                        "funksjonen mangler, og {} er ingen Modicon-adresse (00001, 10001, 30001, 40001)",
                        &[address_text],
                    ));
                    continue;
                }
            },
            (None, false) => {
                error(crate::i18n::format(
                    "ukjent funksjon {}",
                    &[field(Column::Function)],
                ));
                continue;
            }
        };
        let Some(address) = raw.filter(|a| *a <= 0xFFFF) else {
            error(crate::i18n::format("ugyldig adresse {}", &[address_text]));
            continue;
        };
        let bits = matches!(function_name, "coil" | "discrete");
        // Format, word order and type, each from the others when missing.
        let Some((mut format_name, named_order)) = format(field(Column::Format)) else {
            error(crate::i18n::format(
                "ukjent format {}",
                &[field(Column::Format)],
            ));
            continue;
        };
        let Some(order) = word_order(field(Column::WordOrder)) else {
            error(crate::i18n::format(
                "ukjent ordrekkefølge {}",
                &[field(Column::WordOrder)],
            ));
            continue;
        };
        let order = if order.is_empty() {
            named_order.unwrap_or("")
        } else {
            order
        };
        let bit = match field(Column::Bit) {
            "" => None,
            text => match text.trim().parse::<u8>() {
                Ok(bit) => Some(bit),
                Err(_) => {
                    error(crate::i18n::format("ugyldig bit {}", &[text]));
                    continue;
                }
            },
        };
        let scale = match field(Column::Scale) {
            "" => None,
            text => match number(text) {
                Some(1.0) => None,
                Some(scale) => Some(scale),
                None => {
                    error(crate::i18n::format("ugyldig skala {}", &[text]));
                    continue;
                }
            },
        };
        let offset = match field(Column::Offset) {
            "" => None,
            text => match number(text) {
                Some(0.0) => None,
                Some(offset) => Some(offset),
                None => {
                    error(crate::i18n::format("ugyldig forskyvning {}", &[text]));
                    continue;
                }
            },
        };
        let scaled = scale.is_some() || offset.is_some();
        let kind_name = match field(Column::Type) {
            "" => None,
            text => match kind(text) {
                Some(kind) => Some(kind),
                None => {
                    error(crate::i18n::format(
                        "typen {} kan ikke holdes av runtimen",
                        &[text],
                    ));
                    continue;
                }
            },
        };
        if format_name.is_empty() {
            format_name = if bits {
                "bool"
            } else if bit.is_some() {
                "uint16"
            } else {
                match kind_name.as_deref() {
                    Some("UINT" | "WORD" | "USINT" | "BYTE") => "uint16",
                    Some("DINT" | "LINT") => "int32",
                    Some("UDINT" | "DWORD" | "ULINT" | "LWORD") => "uint32",
                    Some("REAL" | "LREAL") if !scaled => "float32",
                    _ => "int16",
                }
            };
        }
        let kind_name = kind_name.unwrap_or_else(|| {
            match format_name {
                "bool" => "BOOL",
                _ if bit.is_some() => "BOOL",
                "float32" => "REAL",
                _ if scaled => "REAL",
                "uint16" => "UINT",
                "int32" => "DINT",
                "uint32" => "UDINT",
                _ => "INT",
            }
            .to_owned()
        });
        let Some(direction_name) = direction(field(Column::Direction)) else {
            error(crate::i18n::format(
                "ukjent retning {}",
                &[field(Column::Direction)],
            ));
            continue;
        };
        // A name the program can use, unique in the list.
        let mut name = identifier(source_name);
        let mut description = field(Column::Description).to_owned();
        if name != source_name && description.is_empty() {
            description = source_name.to_owned();
        }
        let stem = name.clone();
        let mut n = 2;
        while !names.insert(name.to_ascii_uppercase()) {
            name = format!("{stem}_{n}");
            n += 1;
        }
        if name != stem {
            notes.push(crate::i18n::format(
                "{} fantes før og heter {}.",
                &[&stem, &name],
            ));
        }
        description = description.chars().take(200).collect();
        let point = FieldPoint {
            name,
            direction: direction_name.into(),
            kind: kind_name,
            function: function_name.into(),
            address: address as u16,
            format: format_name.into(),
            word_order: order.into(),
            bit,
            scale,
            offset,
            unit: field(Column::Unit).chars().take(16).collect(),
            description,
        };
        match check_point(&point) {
            Ok(()) => points.push(point),
            Err(text) => error(text),
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    if notes.len() > MAX_ERRORS {
        let more = notes.len() - MAX_ERRORS;
        notes.truncate(MAX_ERRORS);
        notes.push(crate::i18n::format("… og {} til.", &[&more.to_string()]));
    }
    Ok(Import { points, notes })
}

fn csv_field(text: &str) -> String {
    if text.contains([';', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

fn number_text(value: Option<f64>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

/// The list as CSV with `;`, addresses from 0; `from_csv` reads it back as it was.
pub fn csv(points: &[FieldPoint]) -> String {
    let mut out = String::from("name;direction;type;function;address;format;word_order;bit;scale;offset;unit;description\n");
    for p in points {
        let fields = [
            p.name.clone(),
            p.direction.clone(),
            p.kind.clone(),
            p.function.clone(),
            p.address.to_string(),
            p.format.clone(),
            p.word_order.clone(),
            p.bit.map(|b| b.to_string()).unwrap_or_default(),
            number_text(p.scale),
            number_text(p.offset),
            p.unit.clone(),
            p.description.clone(),
        ];
        out.push_str(
            &fields
                .iter()
                .map(|f| csv_field(f))
                .collect::<Vec<_>>()
                .join(";"),
        );
        out.push('\n');
    }
    out
}

pub(crate) fn toml_text(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

pub(crate) fn toml_number(value: f64) -> String {
    toml::Value::Float(value).to_string()
}

/// The list as the device catalog's tables (`[communication.modbus]` and `[[point]]`), to put
/// in a device file of `procerion-devices` beside its `vendor`, `article`, `name` and ports.
pub fn catalog_toml(points: &[FieldPoint], reading: Option<&PointReading>) -> String {
    let mut out = String::from("# Points of a Modbus field device, written by Procerion Studio.\n# Add vendor, article, name, category and a modbus-tcp port, see FORMAT.md.\n\n");
    if let Some(r) = reading {
        out.push_str("[communication.modbus]\n");
        out.push_str(&format!(
            "max_registers = {}\nmax_gap = {}\n",
            r.max_registers, r.max_gap
        ));
        if !r.word_order.is_empty() {
            out.push_str(&format!("word_order = {}\n", toml_text(&r.word_order)));
        }
        if r.write_multiple {
            out.push_str("write_multiple = true\n");
        }
        out.push('\n');
    }
    for p in points {
        out.push_str("[[point]]\n");
        out.push_str(&format!(
            "name = {}\ndirection = {}\ntype = {}\n",
            toml_text(&p.name),
            toml_text(&p.direction),
            toml_text(&p.kind)
        ));
        if !p.unit.is_empty() {
            out.push_str(&format!("unit = {}\n", toml_text(&p.unit)));
        }
        if let Some(scale) = p.scale {
            out.push_str(&format!("scale = {}\n", toml_number(scale)));
        }
        if let Some(offset) = p.offset {
            out.push_str(&format!("offset = {}\n", toml_number(offset)));
        }
        if !p.description.is_empty() {
            out.push_str(&format!(
                "[point.description]\nen = {}\n",
                toml_text(&p.description)
            ));
        }
        out.push_str(&format!(
            "[point.modbus]\nfunction = {}\naddress = {}\nformat = {}\n",
            toml_text(&p.function),
            p.address,
            toml_text(&p.format)
        ));
        if !p.word_order.is_empty() {
            out.push_str(&format!("word_order = {}\n", toml_text(&p.word_order)));
        }
        if let Some(bit) = p.bit {
            out.push_str(&format!("bit = {bit}\n"));
        }
        out.push('\n');
    }
    out
}

/// A catalog field device's points as an own list, to change them (types the runtime cannot
/// hold are left out).
pub fn from_channels(channels: &[Channel]) -> Vec<FieldPoint> {
    channels
        .iter()
        .filter(|c| crate::field_points::type_bytes(&c.kind).is_some())
        .filter_map(|c| {
            let modbus = c.protocol.get("modbus")?;
            let text = |key: &str| {
                modbus
                    .get(key)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_owned()
            };
            let function = text("function");
            let format = match text("format") {
                f if !f.is_empty() => f,
                _ if matches!(function.as_str(), "coil" | "discrete") => "bool".into(),
                _ if modbus.get("bit").is_some() => "uint16".into(),
                _ => "int16".into(),
            };
            Some(FieldPoint {
                name: c.name.clone(),
                direction: match c.direction {
                    Way::Input => "input",
                    Way::Output => "output",
                    Way::InOut => "inout",
                }
                .into(),
                kind: c.kind.clone(),
                function,
                address: modbus.get("address")?.as_u64()? as u16,
                format,
                word_order: text("word_order"),
                bit: modbus.get("bit").and_then(|b| b.as_u64()).map(|b| b as u8),
                scale: c.scale,
                offset: c.offset,
                unit: c.unit.clone().unwrap_or_default(),
                description: c
                    .description
                    .get(crate::i18n::code())
                    .or_else(|| c.description.get("en"))
                    .cloned()
                    .unwrap_or_default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_makers_register_list_is_read_with_its_own_words() {
        // As a heat pump maker writes it: Norwegian headers, Modicon addresses, a scale as a
        // fraction, a comma decimal and a register bit.
        let text = "\u{feff}Navn;Adresse;Retning;Format;Skala;Enhet;Bit\n\
            Turtemperatur;30001;R;S16;1/10;°C;\n\
            Effekt;30003;R;U32 CDAB;;W;\n\
            # en kommentar\n\
            Settpunkt varmtvann;40010;R/W;int16;0,1;°C;\n\
            Driftsmodus;40011;W;uint16;;;\n\
            Alarm kompressor;30020;R;;;;3\n\
            Pumpe på;00001;W;;;;\n\
            Turtemperatur;30030;R;;;;\n";
        let import = from_csv(text, false).unwrap();
        let p = &import.points;
        assert_eq!(p.len(), 7);
        assert_eq!(
            (
                p[0].name.as_str(),
                p[0].function.as_str(),
                p[0].address,
                p[0].kind.as_str(),
                p[0].scale
            ),
            ("Turtemperatur", "input", 0, "REAL", Some(0.1))
        );
        assert_eq!(p[0].format, "int16");
        assert_eq!(
            (
                p[1].format.as_str(),
                p[1].word_order.as_str(),
                p[1].kind.as_str()
            ),
            ("uint32", "little", "UDINT")
        );
        assert_eq!(
            (
                p[2].name.as_str(),
                p[2].direction.as_str(),
                p[2].address,
                p[2].scale
            ),
            ("Settpunkt_varmtvann", "inout", 9, Some(0.1))
        );
        assert_eq!(p[2].description, "Settpunkt varmtvann");
        assert_eq!(
            (p[3].direction.as_str(), p[3].kind.as_str()),
            ("output", "UINT")
        );
        assert_eq!(
            (p[4].kind.as_str(), p[4].format.as_str(), p[4].bit),
            ("BOOL", "uint16", Some(3))
        );
        assert_eq!(
            (
                p[5].name.as_str(),
                p[5].function.as_str(),
                p[5].kind.as_str()
            ),
            ("Pumpe_pa", "coil", "BOOL")
        );
        // The second Turtemperatur gets a name of its own.
        assert_eq!(p[6].name, "Turtemperatur_2");
        assert!(import.notes.iter().any(|n| n.contains("Turtemperatur_2")));
        check(p).unwrap();
        // Written out and read again, it is the same list.
        assert_eq!(from_csv(&csv(p), false).unwrap().points, *p);
    }

    #[test]
    fn functions_and_addresses_are_read_as_the_file_has_them() {
        // A function column with Modicon addresses on every row: Modicon.
        let modicon = from_csv(
            "name,function,address\nA,holding,40001\nB,input,30002\n",
            false,
        )
        .unwrap();
        assert_eq!(
            modicon.points.iter().map(|p| p.address).collect::<Vec<_>>(),
            [0, 1]
        );
        assert_eq!(modicon.notes.len(), 1);
        // Plain addresses, also hex and from 1.
        let plain = from_csv("name\tfc\taddress\nA\t3\t40001\nB\t4\t0x10\n", false).unwrap();
        assert_eq!(
            plain
                .points
                .iter()
                .map(|p| (p.function.as_str(), p.address))
                .collect::<Vec<_>>(),
            [("holding", 40001), ("input", 16)]
        );
        let from_one = from_csv("name;function;address\nA;HR;1\n", true).unwrap();
        assert_eq!(from_one.points[0].address, 0);
        // A float with a type gives float32; an explicit REAL with a scale reads an int16.
        let typed = from_csv(
            "name;function;address;type;scale\nA;input;0;REAL;\nB;input;2;REAL;0.1\n",
            false,
        )
        .unwrap();
        assert_eq!(
            (
                typed.points[0].format.as_str(),
                typed.points[1].format.as_str()
            ),
            ("float32", "int16")
        );
    }

    #[test]
    fn what_the_runtime_would_refuse_is_refused_with_its_line() {
        let error = from_csv(
            "name;function;address;direction\nA;input;5;write\nB;discrete;1;\nC;holding;x;\n",
            false,
        )
        .unwrap_err();
        assert!(
            error.contains("Linje 2") || error.contains("Line 2"),
            "{error}"
        );
        assert!(
            error.contains("Linje 4") || error.contains("Line 4"),
            "{error}"
        );
        assert!(
            !error.contains("Linje 3") && !error.contains("Line 3"),
            "{error}"
        );
        assert!(from_csv("navn;tekst\nA;b\n", false).is_err());
        // A bit of a register is input only; a coil is a BOOL.
        assert!(from_csv(
            "name;function;address;bit;direction\nA;holding;1;3;rw\n",
            false
        )
        .is_err());
        assert!(from_csv("name;function;address;type\nA;coil;1;INT\n", false).is_err());
        // Without a function, the address must say it.
        assert!(from_csv("name;address\nA;12\n", false).is_err());
    }

    #[test]
    fn names_become_iec_names() {
        assert_eq!(identifier("Tilluft temp. (°C)"), "Tilluft_temp_C");
        assert_eq!(identifier("2. trinn"), "P_2_trinn");
        assert_eq!(identifier("Ærlig ØKT åpning"), "Aerlig_OKT_apning");
        assert!(valid_name("Tilluft_temp_C"));
        assert!(!valid_name("a__b"));
    }

    #[test]
    fn the_list_goes_to_the_catalog_and_back() {
        let import = from_csv("name;function;address;format;scale;unit;description;word_order\nSupply;input;5;int16;0.1;°C;\"Supply \"\"air\"\"\";\nEnergy;input;10;uint32;;kWh;;little\n", false).unwrap();
        let reading = PointReading {
            max_registers: 60,
            max_gap: 2,
            word_order: "big".into(),
            write_multiple: true,
        };
        let text = catalog_toml(&import.points, Some(&reading));
        let value: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(
            value["communication"]["modbus"]["max_registers"].as_integer(),
            Some(60)
        );
        let points = value["point"].as_array().unwrap();
        assert_eq!(points[0]["scale"].as_float(), Some(0.1));
        assert_eq!(
            points[0]["description"]["en"].as_str(),
            Some("Supply \"air\"")
        );
        assert_eq!(points[1]["modbus"]["word_order"].as_str(), Some("little"));
        // The channels a catalog would give, back to a list.
        let channels: Vec<Channel> = import.points.iter().map(channel).collect();
        assert_eq!(from_channels(&channels), import.points);
        check_reading(&reading).unwrap();
        assert!(check_reading(&PointReading {
            max_registers: 0,
            ..reading
        })
        .is_err());
    }
}
