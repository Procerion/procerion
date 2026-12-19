//! A BACnet/IP device's objects as points (F4, Studio 0.999.232): imported from the EDE file
//! (Engineering Data Exchange, the BACnet Interest Group's CSV template) a maker or integrator
//! publishes, checked by the rules the runtime reads them by (runtime v0.55.0 `bacnet`), kept
//! on the device in the project and exported again as EDE or as the device catalog's
//! `[[point]]` tables with `[point.bacnet]`.
//!
//! The import takes the objects of one device: analog, binary and multi-state inputs, outputs
//! and values, accumulators and integer values. Inputs are read; outputs and settable values
//! become `inout` points (the program reads what the device has and writes what it wants);
//! other objects (schedules, calendars, trend logs …) are left out, and the notes say so.
use crate::device_catalog::{Channel, Direction as Way};
use crate::io_topology::{BacnetPoint, BacnetSettings};
use std::collections::{BTreeMap, BTreeSet};

/// Most points of one device (the runtime's `bacnet::MAX_POINTS`).
pub const MAX_POINTS: usize = 1024;
/// Most errors an import lists.
const MAX_ERRORS: usize = 10;

/// The object types a point can be, with their numbers.
pub const OBJECTS: [(&str, u16); 14] = [
    ("analog-input", 0),
    ("analog-output", 1),
    ("analog-value", 2),
    ("binary-input", 3),
    ("binary-output", 4),
    ("binary-value", 5),
    ("multi-state-input", 13),
    ("multi-state-output", 14),
    ("multi-state-value", 19),
    ("accumulator", 23),
    ("pulse-converter", 24),
    ("integer-value", 45),
    ("large-analog-value", 46),
    ("positive-integer-value", 48),
];

/// Properties the runtime knows by name (others by number).
pub const PROPERTIES: [&str; 6] = [
    "present-value",
    "status-flags",
    "relinquish-default",
    "out-of-service",
    "reliability",
    "event-state",
];

/// The object type's number.
pub fn object_number(name: &str) -> Option<u16> {
    OBJECTS.iter().find(|(n, _)| *n == name).map(|(_, t)| *t)
}

/// The IEC type and the direction an object becomes (settable values: inout).
pub fn default_kind(object: u16, settable: bool) -> Option<(&'static str, &'static str)> {
    let writable = |yes: bool| if yes { "inout" } else { "input" };
    Some(match object {
        0 => ("REAL", "input"),
        1 => ("REAL", "inout"),
        2 => ("REAL", writable(settable)),
        3 => ("BOOL", "input"),
        4 => ("BOOL", "inout"),
        5 => ("BOOL", writable(settable)),
        13 => ("UINT", "input"),
        14 => ("UINT", "inout"),
        19 => ("UINT", writable(settable)),
        23 | 24 => ("UDINT", "input"),
        45 => ("DINT", writable(settable)),
        46 => ("LREAL", writable(settable)),
        48 => ("UDINT", writable(settable)),
        _ => return None,
    })
}

/// The text of a BACnet engineering unit, for the common ones.
pub fn unit_text(code: u32) -> Option<&'static str> {
    Some(match code {
        2 => "mA",
        3 => "A",
        5 => "V",
        6 => "kV",
        9 => "kVA",
        18 => "Wh",
        19 => "kWh",
        27 => "Hz",
        29 => "%RH",
        31 => "m",
        37 => "lx",
        47 => "W",
        48 => "kW",
        49 => "MW",
        53 => "Pa",
        54 => "kPa",
        55 => "bar",
        62 => "°C",
        63 => "K",
        64 => "°F",
        71 => "h",
        72 => "min",
        73 => "s",
        74 => "m/s",
        80 => "m³",
        82 => "l",
        87 => "l/s",
        88 => "l/min",
        96 => "ppm",
        98 => "%",
        104 => "rpm",
        _ => return None,
    })
}

/// The point as the catalog's channel model has it (what the layout and the build read).
pub fn channel(point: &BacnetPoint) -> Channel {
    let mut bacnet = serde_json::json!({"object": point.object, "instance": point.instance});
    if !point.property.is_empty() {
        bacnet["property"] = point.property.clone().into();
    }
    if let Some(priority) = point.priority {
        bacnet["priority"] = priority.into();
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
        protocol: BTreeMap::from([("bacnet".to_string(), bacnet)]),
    }
}

/// The settings as the runtime's `communication` of the device.
pub fn communication(settings: &BacnetSettings) -> serde_json::Value {
    let mut value = serde_json::json!({
        "priority": settings.priority,
        "max_objects": settings.max_objects,
        "on_stop": if settings.relinquish { "relinquish" } else { "hold" },
    });
    if let Some(instance) = settings.device_instance {
        value["device_instance"] = instance.into();
    }
    if settings.cov {
        value["cov"] = true.into();
        value["cov_lifetime"] = settings.cov_lifetime.into();
    }
    if let Some(network) = settings.network {
        value["network"] = network.into();
        value["mac"] = settings.mac.clone().into();
    }
    value
}

/// Whether the settings are within what the runtime takes.
pub fn check_settings(settings: &BacnetSettings) -> Result<(), String> {
    if !(30..=86_400).contains(&settings.cov_lifetime) {
        return Err(crate::i18n::tr("Levetiden for COV må være 30–86400 s.").to_owned());
    }
    if !(1..=16).contains(&settings.priority) || !(1..=64).contains(&settings.max_objects) {
        return Err(
            crate::i18n::tr("Prioriteten må være 1–16 og største lesing 1–64 egenskaper.")
                .to_owned(),
        );
    }
    if let Some(network) = settings.network {
        let mac = settings.mac.trim().trim_start_matches("0x");
        let hex = !mac.is_empty()
            && mac.len().is_multiple_of(2)
            && mac.len() <= 14
            && mac.chars().all(|c| c.is_ascii_hexdigit());
        if network == 0 || network == 0xFFFF || !hex {
            return Err(crate::i18n::tr("En enhet bak en ruter trenger nettverksnummeret (1–65534) og MAC-adressen i heks (for eksempel 05).").to_owned());
        }
    }
    Ok(())
}

/// One point by the runtime's rules (`bacnet::Setup::parse`); the error names it.
pub fn check_point(point: &BacnetPoint) -> Result<(), String> {
    let fail = |text: &str| Err(format!("{}: {}", point.name, crate::i18n::tr(text)));
    if !crate::field_list::valid_name(&point.name) {
        return Err(crate::i18n::format(
            "{}: ikke et gyldig IEC-navn",
            &[&point.name],
        ));
    }
    if !crate::field_list::DIRECTIONS.contains(&point.direction.as_str()) {
        return fail("retningen må være input, output eller inout");
    }
    if crate::field_points::type_bytes(&point.kind).is_none() {
        return fail("typen må være BOOL, SINT, USINT, BYTE, INT, UINT, WORD, DINT, UDINT, DWORD, LINT, ULINT, LWORD, REAL eller LREAL");
    }
    let Some(object) = object_number(&point.object) else {
        return fail("ukjent objekttype");
    };
    if point.instance > 4_194_302 {
        return fail("instansen må være 0–4194302");
    }
    let present = point.property.is_empty() || point.property == "present-value";
    if !present
        && !PROPERTIES.contains(&point.property.as_str())
        && point.property.parse::<u32>().is_err()
    {
        return fail("ukjent egenskap");
    }
    if point.priority.is_some_and(|p| !(1..=16).contains(&p)) {
        return fail("prioriteten må være 1–16");
    }
    if point.direction != "input" && present && matches!(object, 0 | 3 | 13 | 23 | 24) {
        return fail("nåverdien til en inngang kan ikke skrives");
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

/// What differs between the identity a catalog device has (`[identity.bacnet]`) and what a
/// device answered Who-Is and ReadProperty with: "vendor ID 7 (the project: 5)"; None when
/// every key the catalog has is the same.
pub fn identity_differs(
    wanted: &BTreeMap<String, serde_json::Value>,
    found: &BTreeMap<String, serde_json::Value>,
) -> Option<String> {
    let text = |v: &serde_json::Value| {
        v.as_str()
            .map(|s| s.trim().to_owned())
            .unwrap_or_else(|| v.to_string())
    };
    let differs: Vec<String> = wanted
        .iter()
        .filter_map(|(key, value)| {
            let label = match key.as_str() {
                "vendor_id" => crate::i18n::tr("produsent-ID"),
                "model_name" => crate::i18n::tr("modell"),
                "vendor_name" => crate::i18n::tr("produsent"),
                "device_type" => crate::i18n::tr("enhetstype"),
                "product_code" => crate::i18n::tr("produktkode"),
                other => other,
            };
            let Some(got) = found.get(key) else {
                return Some(crate::i18n::format(
                    "{} mangler (prosjektet: {})",
                    &[label, &text(value)],
                ));
            };
            let same = match (got.as_u64(), value.as_u64()) {
                (Some(a), Some(b)) => a == b,
                _ => text(got).eq_ignore_ascii_case(&text(value)),
            };
            (!same).then(|| {
                crate::i18n::format("{} {} (prosjektet: {})", &[label, &text(got), &text(value)])
            })
        })
        .collect();
    (!differs.is_empty()).then(|| differs.join(", "))
}

/// The list with a status flags point (BYTE: in-alarm %X0, fault %X1, overridden %X2,
/// out-of-service %X3) after the present value of every object that has none; None when
/// every object has one.
pub fn with_status_flags(points: &[BacnetPoint]) -> Option<Vec<BacnetPoint>> {
    let has_flags = |object: &str, instance: u32| {
        points
            .iter()
            .any(|p| p.object == object && p.instance == instance && p.property == "status-flags")
    };
    let mut names: BTreeSet<String> = points.iter().map(|p| p.name.to_ascii_uppercase()).collect();
    let mut out = Vec::with_capacity(points.len());
    let mut added = BTreeSet::new();
    for point in points {
        out.push(point.clone());
        let present = point.property.is_empty() || point.property == "present-value";
        if !present
            || point.object == "device"
            || has_flags(&point.object, point.instance)
            || !added.insert((point.object.clone(), point.instance))
            || out.len() >= MAX_POINTS
        {
            continue;
        }
        let mut name = format!("{}_Status", point.name);
        let mut n = 2;
        while names.contains(&name.to_ascii_uppercase()) {
            name = format!("{}_Status{n}", point.name);
            n += 1;
        }
        names.insert(name.to_ascii_uppercase());
        out.push(BacnetPoint {
            name,
            direction: "input".into(),
            kind: "BYTE".into(),
            object: point.object.clone(),
            instance: point.instance,
            property: "status-flags".into(),
            priority: None,
            scale: None,
            offset: None,
            unit: String::new(),
            description: "in-alarm %X0, fault %X1, overridden %X2, out-of-service %X3".into(),
        });
    }
    (out.len() > points.len()).then_some(out)
}

/// The whole list: every point, at most `MAX_POINTS`, names unique.
pub fn check(points: &[BacnetPoint]) -> Result<(), String> {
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

/// An imported object list and what the import did on its own.
#[derive(Debug)]
pub struct Import {
    pub points: Vec<BacnetPoint>,
    /// The device's instance, when the file names one device.
    pub device_instance: Option<u32>,
    pub notes: Vec<String>,
}

/// Lower case, without spaces, dots and dashes: how EDE column names are compared.
fn key(text: &str) -> String {
    text.trim()
        .trim_start_matches('#')
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Reads an EDE file (or the objects of `device` in one with several devices).
pub fn from_ede(text: &str, device: Option<u32>) -> Result<Import, String> {
    let text = text.trim_start_matches('\u{feff}');
    let header_line = text
        .lines()
        .find(|l| {
            let k = key(&l.replace([';', ',', '\t'], ""));
            k.contains("objecttype") && k.contains("objectinstance")
        })
        .ok_or_else(|| {
            crate::i18n::tr("Fant ikke kolonneraden i EDE-filen (object-type og object-instance).")
                .to_owned()
        })?;
    let separator = [';', '\t', ',']
        .into_iter()
        .max_by_key(|s| header_line.matches(*s).count())
        .unwrap_or(';');
    let rows = crate::recipes::parse_csv_with(text, separator);
    let header_at = rows
        .iter()
        .position(|row| {
            let keys: Vec<String> = row.iter().map(|f| key(f)).collect();
            keys.iter().any(|k| k == "objecttype") && keys.iter().any(|k| k == "objectinstance")
        })
        .ok_or_else(|| {
            crate::i18n::tr("Fant ikke kolonneraden i EDE-filen (object-type og object-instance).")
                .to_owned()
        })?;
    let columns: Vec<String> = rows[header_at].iter().map(|f| key(f)).collect();
    let column = |names: &[&str]| columns.iter().position(|c| names.contains(&c.as_str()));
    let (Some(object_column), Some(instance_column)) =
        (column(&["objecttype"]), column(&["objectinstance"]))
    else {
        return Err(crate::i18n::tr(
            "Fant ikke kolonneraden i EDE-filen (object-type og object-instance).",
        )
        .to_owned());
    };
    let device_column = column(&[
        "deviceobjinstance",
        "deviceobjectinstance",
        "deviceinstance",
    ]);
    let name_column = column(&["objectname"]);
    let description_column = column(&["description"]);
    let settable_column = column(&["settable"]);
    let unit_column = column(&["unitcode", "unit"]);
    let field = |row: &[String], at: Option<usize>| {
        at.and_then(|i| row.get(i))
            .map(|f| f.trim().to_owned())
            .unwrap_or_default()
    };

    let data: Vec<(usize, &Vec<String>)> = rows
        .iter()
        .enumerate()
        .skip(header_at + 1)
        .filter(|(_, row)| {
            row.iter().any(|f| !f.trim().is_empty()) && !row[0].trim_start().starts_with('#')
        })
        .collect();
    // The devices the file has objects of.
    let devices: BTreeSet<u32> = data
        .iter()
        .filter_map(|(_, row)| field(row, device_column).parse().ok())
        .collect();
    let chosen = match (device, devices.len()) {
        (Some(d), _) if devices.is_empty() || devices.contains(&d) => Some(d),
        (Some(d), _) => {
            return Err(crate::i18n::format(
                "Filen har ingen objekter for enhet {} (den har {}).",
                &[&d.to_string(), &list(&devices)],
            ))
        }
        (None, 0) => None,
        (None, 1) => devices.first().copied(),
        (None, _) => {
            return Err(crate::i18n::format(
                "Filen har objekter for flere enheter ({}). Skriv enhetens instans under «BACnet-enhet» først.",
                &[&list(&devices)],
            ))
        }
    };

    let mut points = Vec::new();
    let mut errors = Vec::new();
    let mut notes = Vec::new();
    let mut skipped: BTreeMap<u16, usize> = BTreeMap::new();
    let mut names = BTreeSet::new();
    let mut renamed = 0;
    for (number, row) in data {
        let line = number + 1;
        if let (Some(d), Ok(of)) = (chosen, field(row, device_column).parse::<u32>()) {
            if of != d {
                continue;
            }
        }
        let (Ok(object), Ok(instance)) = (
            field(row, Some(object_column)).parse::<u16>(),
            field(row, Some(instance_column)).parse::<u32>(),
        ) else {
            errors.push(crate::i18n::format(
                "Linje {}: objekttype og instans må være tall",
                &[&line.to_string()],
            ));
            continue;
        };
        if object == 8 {
            continue; // the device object itself
        }
        let settable = matches!(
            field(row, settable_column).to_ascii_uppercase().as_str(),
            "Y" | "YES" | "J" | "JA" | "1" | "TRUE" | "X"
        );
        let Some((kind, direction)) = default_kind(object, settable) else {
            *skipped.entry(object).or_default() += 1;
            continue;
        };
        if instance > 4_194_302 {
            errors.push(crate::i18n::format(
                "Linje {}: instansen må være 0–4194302",
                &[&line.to_string()],
            ));
            continue;
        }
        let original = field(row, name_column);
        let object_name = OBJECTS
            .iter()
            .find(|(_, t)| *t == object)
            .map(|(n, _)| *n)
            .unwrap_or_default();
        let base = if original.is_empty() {
            format!("{}_{instance}", short(object))
        } else {
            crate::field_list::identifier(&original)
        };
        let mut name = base.clone();
        let mut n = 2;
        while !names.insert(name.to_ascii_uppercase()) {
            name = format!("{base}_{n}");
            n += 1;
        }
        let mut description = field(row, description_column);
        if !original.is_empty() && original != name {
            renamed += 1;
            description = if description.is_empty() {
                original.clone()
            } else {
                format!("{original}: {description}")
            };
        }
        let unit = field(row, unit_column)
            .parse::<u32>()
            .ok()
            .and_then(unit_text)
            .map(str::to_owned)
            .unwrap_or_default();
        points.push(BacnetPoint {
            name,
            direction: direction.into(),
            kind: kind.into(),
            object: object_name.into(),
            instance,
            property: String::new(),
            priority: None,
            scale: None,
            offset: None,
            unit,
            description: description.chars().take(200).collect(),
        });
    }
    if !errors.is_empty() {
        let more = errors.len().saturating_sub(MAX_ERRORS);
        errors.truncate(MAX_ERRORS);
        if more > 0 {
            errors.push(crate::i18n::format("… og {} til", &[&more.to_string()]));
        }
        return Err(errors.join("\n"));
    }
    if points.is_empty() {
        return Err(crate::i18n::tr("Filen har ingen objekter runtimen kan lese (analog, binær, multi-state eller heltall).").to_owned());
    }
    if points.len() > MAX_POINTS {
        return Err(crate::i18n::format(
            "En enhet kan ha høyst {} punkter.",
            &[&MAX_POINTS.to_string()],
        ));
    }
    if renamed > 0 {
        notes.push(crate::i18n::format(
            "{} objektnavn er gjort om til IEC-navn; originalnavnet står i beskrivelsen.",
            &[&renamed.to_string()],
        ));
    }
    if !skipped.is_empty() {
        let text: Vec<String> = skipped.iter().map(|(t, n)| format!("{n} × {t}")).collect();
        notes.push(crate::i18n::format(
            "Utelatt (objekttyper som ikke er verdier, for eksempel tidsplaner og trendlogger): {}",
            &[&text.join(", ")],
        ));
    }
    check(&points)?;
    Ok(Import {
        points,
        device_instance: chosen,
        notes,
    })
}

fn list(devices: &BTreeSet<u32>) -> String {
    let shown: Vec<String> = devices.iter().take(8).map(u32::to_string).collect();
    if devices.len() > 8 {
        format!("{} …", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

/// The usual short name of an object type (AI, BO, MSV …).
pub fn short(object: u16) -> &'static str {
    match object {
        0 => "AI",
        1 => "AO",
        2 => "AV",
        3 => "BI",
        4 => "BO",
        5 => "BV",
        13 => "MSI",
        14 => "MSO",
        19 => "MSV",
        23 => "ACC",
        24 => "PC",
        45 => "IV",
        46 => "LAV",
        48 => "PIV",
        _ => "OBJ",
    }
}

fn ede_field(text: &str) -> String {
    if text.contains([';', '"', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// The points as an EDE file (layout 2.2): object name, type, instance, description, settable
/// and unit.
pub fn ede(points: &[BacnetPoint], device: Option<u32>, project: &str) -> String {
    let device = device.map(|d| d.to_string()).unwrap_or_default();
    let mut out = format!(
        "PROJECT_NAME;{}\nVERSION_OF_REFERENCEFILE;1\nTIMESTAMP_OF_LAST_CHANGE;\nAUTHOR_OF_LAST_CHANGE;Procerion Studio\nVERSION_OF_LAYOUT;2.2\n",
        ede_field(project)
    );
    out.push_str("#mandatory;mandatory;mandatory;mandatory;mandatory;optional;optional;optional;optional;optional;optional;optional;optional;optional;optional;optional;optional\n");
    out.push_str("# keyname;device obj.-instance;object-name;object-type;object-instance;description;present-value-default;min-present-value;max-present-value;settable;supports COV;hi-limit;low-limit;state-text-reference;unit-code;vendor-specific-address;notification-class\n");
    for p in points {
        let object = object_number(&p.object).unwrap_or_default();
        let unit = (0..=255u32)
            .find(|c| unit_text(*c) == Some(p.unit.as_str()))
            .map(|c| c.to_string())
            .unwrap_or_default();
        out.push_str(&format!(
            "{};{device};{};{object};{};{};;;;{};;;;;{unit};;\n",
            ede_field(&p.name),
            ede_field(&p.name),
            p.instance,
            ede_field(&p.description),
            if p.direction == "input" { "N" } else { "Y" },
        ));
    }
    out
}

/// The points as the device catalog's `[[point]]` tables with `[point.bacnet]`.
pub fn catalog_toml(points: &[BacnetPoint]) -> String {
    let text = crate::field_list::toml_text;
    let mut out = String::from("# Points of a BACnet/IP device, written by Procerion Studio.\n# Add vendor, article, name, category and a bacnet-ip port, see FORMAT.md.\n\n");
    for p in points {
        out.push_str("[[point]]\n");
        out.push_str(&format!(
            "name = {}\ndirection = {}\ntype = {}\n",
            text(&p.name),
            text(&p.direction),
            text(&p.kind)
        ));
        if !p.unit.is_empty() {
            out.push_str(&format!("unit = {}\n", text(&p.unit)));
        }
        if let Some(scale) = p.scale {
            out.push_str(&format!(
                "scale = {}\n",
                crate::field_list::toml_number(scale)
            ));
        }
        if let Some(offset) = p.offset {
            out.push_str(&format!(
                "offset = {}\n",
                crate::field_list::toml_number(offset)
            ));
        }
        if !p.description.is_empty() {
            out.push_str(&format!(
                "[point.description]\nen = {}\n",
                text(&p.description)
            ));
        }
        out.push_str(&format!(
            "[point.bacnet]\nobject = {}\ninstance = {}\n",
            text(&p.object),
            p.instance
        ));
        if !p.property.is_empty() {
            out.push_str(&format!("property = {}\n", text(&p.property)));
        }
        if let Some(priority) = p.priority {
            out.push_str(&format!("priority = {priority}\n"));
        }
        out.push('\n');
    }
    out
}

/// A catalog device's BACnet points as an own list.
pub fn from_channels(channels: &[Channel]) -> Vec<BacnetPoint> {
    channels
        .iter()
        .filter(|c| crate::field_points::type_bytes(&c.kind).is_some())
        .filter_map(|c| {
            let bacnet = c.protocol.get("bacnet")?;
            Some(BacnetPoint {
                name: c.name.clone(),
                direction: match c.direction {
                    Way::Input => "input",
                    Way::Output => "output",
                    Way::InOut => "inout",
                }
                .into(),
                kind: c.kind.clone(),
                object: bacnet.get("object")?.as_str()?.to_owned(),
                instance: u32::try_from(bacnet.get("instance")?.as_u64()?).ok()?,
                property: bacnet
                    .get("property")
                    .and_then(|p| p.as_str())
                    .unwrap_or("")
                    .to_owned(),
                priority: bacnet
                    .get("priority")
                    .and_then(|p| p.as_u64())
                    .and_then(|p| u8::try_from(p).ok()),
                scale: c.scale,
                offset: c.offset,
                unit: c.unit.clone().unwrap_or_default(),
                description: c.description.get("en").cloned().unwrap_or_default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDE: &str = "PROJECT_NAME;Skole\nVERSION_OF_REFERENCEFILE;3\nTIMESTAMP_OF_LAST_CHANGE;2026-12-01\nAUTHOR_OF_LAST_CHANGE;Integrator\nVERSION_OF_LAYOUT;2.2\n\
#mandatory;mandatory;mandatory;mandatory;mandatory;optional;optional;optional;optional;optional;optional;optional;optional;optional;optional;optional;optional\n\
# keyname;device obj.-instance;object-name;object-type;object-instance;description;present-value-default;min-present-value;max-present-value;settable;supports COV;hi-limit;low-limit;state-text-reference;unit-code;vendor-specific-address;notification-class\n\
RC1;1030;RC1;8;1030;Romregulator;;;;;;;;;;;\n\
RC1.T;1030;Rom 101 temperatur;0;1;Romføler;;;;N;Y;;;;62;;\n\
RC1.SP;1030;Setpunkt;2;2;;21;15;28;Y;;;;;62;;\n\
RC1.OCC;1030;Tilstede;3;1;;;;;N;;;;;;;\n\
RC1.FAN;1030;Vifte;4;1;;;;;Y;;;;;;;\n\
RC1.MODE;1030;Modus;19;1;Drift;;;;N;;;;1;;;\n\
RC1.SCH;1030;Ukeprogram;17;1;;;;;;;;;;;;\n\
RC2.T;1031;Rom 102 temperatur;0;1;;;;;N;;;;62;;\n";

    #[test]
    fn an_ede_file_becomes_points_of_one_device() {
        let error = from_ede(EDE, None).unwrap_err();
        assert!(error.contains("1030, 1031"), "{error}");
        let import = from_ede(EDE, Some(1030)).unwrap();
        assert_eq!(import.device_instance, Some(1030));
        let names: Vec<(&str, &str, &str, &str, u32)> = import
            .points
            .iter()
            .map(|p| {
                (
                    p.name.as_str(),
                    p.direction.as_str(),
                    p.kind.as_str(),
                    p.object.as_str(),
                    p.instance,
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                ("Rom_101_temperatur", "input", "REAL", "analog-input", 1),
                ("Setpunkt", "inout", "REAL", "analog-value", 2),
                ("Tilstede", "input", "BOOL", "binary-input", 1),
                ("Vifte", "inout", "BOOL", "binary-output", 1),
                ("Modus", "input", "UINT", "multi-state-value", 1),
            ]
        );
        assert_eq!(import.points[0].unit, "°C");
        assert_eq!(import.points[0].description, "Rom 101 temperatur: Romføler");
        assert_eq!(import.notes.len(), 2, "{:?}", import.notes);
        assert!(import.notes[1].contains("1 × 17"));
        // The EDE export reads back to the same points.
        let again = from_ede(&ede(&import.points, Some(1030), "Skole"), None).unwrap();
        assert_eq!(
            again
                .points
                .iter()
                .map(|p| (&p.name, &p.object, p.instance, &p.direction))
                .collect::<Vec<_>>(),
            import
                .points
                .iter()
                .map(|p| (&p.name, &p.object, p.instance, &p.direction))
                .collect::<Vec<_>>()
        );
        // The catalog tables and back.
        let toml = catalog_toml(&import.points);
        assert!(toml.contains("[point.bacnet]\nobject = \"binary-output\"\ninstance = 1\n"));
        let channels: Vec<Channel> = import.points.iter().map(channel).collect();
        assert_eq!(from_channels(&channels), import.points);
    }

    #[test]
    fn points_are_checked_as_the_runtime_reads_them() {
        let import = from_ede(EDE, Some(1030)).unwrap();
        check(&import.points).unwrap();
        let mut bad = import.points[0].clone();
        bad.direction = "inout".into();
        let error = check_point(&bad).unwrap_err();
        assert!(
            error.contains("kan ikke skrives") || error.contains("cannot be written"),
            "{error}"
        );
        bad = import.points[0].clone();
        bad.object = "analogue-input".into();
        assert!(check_point(&bad).is_err());
        bad = import.points[1].clone();
        bad.priority = Some(17);
        assert!(check_point(&bad).is_err());
        let mut twice = import.points.clone();
        twice.push(import.points[0].clone());
        assert!(check(&twice).is_err());
        let mut settings = BacnetSettings {
            network: Some(5),
            ..Default::default()
        };
        assert!(check_settings(&settings).is_err());
        settings.mac = "0A".into();
        check_settings(&settings).unwrap();
        let value = communication(&settings);
        assert_eq!(
            (
                value["network"].as_u64(),
                value["mac"].as_str(),
                value["on_stop"].as_str()
            ),
            (Some(5), Some("0A"), Some("hold"))
        );
        assert!(from_ede("name;address\nA;1\n", None).is_err());
    }

    fn point(name: &str, object: &str, instance: u32, property: &str) -> BacnetPoint {
        BacnetPoint {
            name: name.into(),
            direction: "input".into(),
            kind: "REAL".into(),
            object: object.into(),
            instance,
            property: property.into(),
            priority: None,
            scale: None,
            offset: None,
            unit: String::new(),
            description: String::new(),
        }
    }

    #[test]
    fn status_flags_are_added_once_per_object_and_cov_is_sent() {
        let points = vec![
            point("Supply", "analog-input", 1, ""),
            point("Fan", "binary-output", 2, "present-value"),
            point("Fan_Status", "analog-value", 9, ""),
            point("Alarm", "analog-input", 1, "event-state"),
        ];
        let with = with_status_flags(&points).unwrap();
        let added: Vec<(&str, &str, u32)> = with
            .iter()
            .filter(|p| p.property == "status-flags")
            .map(|p| (p.name.as_str(), p.object.as_str(), p.instance))
            .collect();
        assert_eq!(
            added,
            [
                ("Supply_Status", "analog-input", 1),
                ("Fan_Status2", "binary-output", 2),
                ("Fan_Status_Status", "analog-value", 9)
            ]
        );
        check(&with).unwrap();
        assert_eq!(with[1].kind, "BYTE");
        assert!(with_status_flags(&with).is_none());
        let mut settings = BacnetSettings::default();
        assert!(communication(&settings).get("cov").is_none());
        settings.cov = true;
        settings.cov_lifetime = 600;
        let value = communication(&settings);
        assert_eq!(
            (value["cov"].as_bool(), value["cov_lifetime"].as_u64()),
            (Some(true), Some(600))
        );
        settings.cov_lifetime = 10;
        assert!(check_settings(&settings).is_err());
    }
}
