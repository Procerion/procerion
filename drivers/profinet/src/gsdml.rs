//! GSDML, the XML file a PROFINET device's maker gives with it (docs/PROFINET.md, step P3).
//!
//! It says what the device is (VendorID and DeviceID, the same numbers DCP answers with), its
//! device access points (the head: a coupler's own module with its interface and ports), the
//! modules that fit in its slots, each with submodules (ident numbers, cyclic input and output
//! data) and parameter records with their default bytes. The IO controller needs exactly this
//! to connect (the Expected Submodules of P4) and to write the parameters before PrmEnd.
//!
//! Read from the published GSDML schema's element names (ISO 15745 profile, GSDML V2.x) and
//! files seen in the lab; no code from other tools. [`Gsdml::catalog`] writes one device
//! access point as the `[identity.profinet]` and `[communication.profinet]` tables of catalog
//! format 3, which Studio passes to the driver unread.
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Larger GSDML files than this are refused (the largest seen are a few MiB).
pub const MAX_BYTES: usize = 32 << 20;

/// A whole GSDML file.
#[derive(Clone, Debug, PartialEq)]
pub struct Gsdml {
    pub vendor_id: u16,
    pub device_id: u16,
    pub vendor_name: String,
    /// `DeviceFunction/Family`: main family and product family.
    pub family: String,
    pub info: String,
    pub daps: Vec<Dap>,
    pub modules: Vec<Module>,
    /// `ValueList`: the named values of settings (ValueItem ID → value and text).
    pub values: BTreeMap<String, Vec<(i64, String)>>,
}

/// A device access point: the head module in slot 0 and what may go in the other slots.
#[derive(Clone, Debug, PartialEq)]
pub struct Dap {
    pub id: String,
    pub ident: u32,
    pub name: String,
    pub order: String,
    pub info: String,
    /// `PhysicalSlots`, such as `0..64`.
    pub slots: String,
    /// `ObjectUUID_LocalIndex`: the instance in the device's object UUID.
    pub object_index: u16,
    /// `MinDeviceInterval` in units of 31.25 µs.
    pub min_device_interval: u32,
    /// `SendClock` of the interface (units of 31.25 µs; 32 = 1 ms).
    pub send_clock: Vec<u32>,
    pub reduction_ratios: Vec<u32>,
    pub max_input: u32,
    pub max_output: u32,
    /// The head's own submodules: the virtual ones, the interface (0x8000) and the ports.
    pub submodules: Vec<Submodule>,
    /// Modules that fit: (module ID, allowed slots, fixed slots).
    pub useable: Vec<Useable>,
}

/// A module the device access point allows.
#[derive(Clone, Debug, PartialEq)]
pub struct Useable {
    pub module: String,
    pub allowed: String,
    pub fixed: String,
}

/// A module that goes in a slot.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub id: String,
    pub ident: u32,
    pub name: String,
    pub order: String,
    pub info: String,
    pub submodules: Vec<Submodule>,
}

/// A submodule: what is exchanged cyclically and the parameters written at start-up.
#[derive(Clone, Debug, PartialEq)]
pub struct Submodule {
    pub id: String,
    pub ident: u32,
    pub api: u32,
    /// Fixed subslot (`FixedInSubslots`, or `SubslotNumber` of interface and ports), else 1.
    pub subslot: u16,
    pub name: String,
    /// Whether it is always there, the module's preset choice or one to choose instead.
    pub choice: Choice,
    pub input: Vec<DataItem>,
    pub output: Vec<DataItem>,
    pub records: Vec<Record>,
}

impl Submodule {
    pub fn input_bytes(&self) -> u32 {
        self.input.iter().map(|d| d.bytes).sum()
    }
    pub fn output_bytes(&self) -> u32 {
        self.output.iter().map(|d| d.bytes).sum()
    }
}

/// How a submodule belongs to its module (`UseableSubmodules`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Always there: `FixedInSubslots`, virtual, interface and port submodules.
    Fixed,
    /// The preset among several for the same subslot (`UsedInSubslots`).
    Default,
    /// One that may be chosen instead (a WAGO 750-430 as 1, 2 or 4 bytes).
    Alternative,
}

/// One item of cyclic data.
#[derive(Clone, Debug, PartialEq)]
pub struct DataItem {
    pub name: String,
    pub data_type: String,
    pub bytes: u32,
    /// `UseAsBits`: the item's bits are separate signals.
    pub bits: bool,
}

/// A parameter record (`ParameterRecordDataItem`) with the bytes written when nothing is set.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub index: u16,
    pub name: String,
    pub transfer: u32,
    pub data: Vec<u8>,
    /// The settings in it a user may change (visible and changeable `Ref`s of a type Studio
    /// can write; the others keep their default bytes).
    pub fields: Vec<Field>,
}

/// A setting in a parameter record (`Ref`).
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    /// The menu it stands in (`MenuList`), such as a channel; empty when none.
    pub group: String,
    pub byte: u32,
    pub bit: u32,
    /// `Bit`, `BitArea`, `Unsigned8/16/32` or `Integer8/16/32`.
    pub data_type: String,
    /// The bits of a `BitArea`.
    pub bits: u32,
    pub default: i64,
    /// `AllowedValues` as the file writes them (`0..2`, `1 3 5`); empty = any of the type.
    pub allowed: String,
    /// The `ValueItem` that names the values; empty when none.
    pub values: String,
}

/// The types of setting [`Field`] holds.
const FIELD_TYPES: &[&str] = &[
    "Bit",
    "BitArea",
    "Unsigned8",
    "Unsigned16",
    "Unsigned32",
    "Integer8",
    "Integer16",
    "Integer32",
];

/// One XML element, the little of it this needs.
#[derive(Debug, Default)]
struct Node {
    name: String,
    attrs: BTreeMap<String, String>,
    children: Vec<Node>,
}

impl Node {
    fn attr(&self, name: &str) -> &str {
        self.attrs.get(name).map_or("", String::as_str)
    }
    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }
    /// The first element named `name` anywhere below.
    fn find(&self, name: &str) -> Option<&Node> {
        self.children.iter().find_map(|c| {
            if c.name == name {
                Some(c)
            } else {
                c.find(name)
            }
        })
    }
    fn path(&self, names: &[&str]) -> Option<&Node> {
        names.iter().try_fold(self, |node, name| node.child(name))
    }
}

fn tree(text: &str) -> Result<Node, String> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_str(text);
    let mut stack = vec![Node::default()];
    let open = |node: &quick_xml::events::BytesStart,
                reader: &Reader<&[u8]>|
     -> Result<Node, String> {
        let mut attrs = BTreeMap::new();
        for attr in node.attributes() {
            let attr = attr.map_err(|e| e.to_string())?;
            let key = String::from_utf8_lossy(attr.key.local_name().as_ref()).into_owned();
            let value = attr
                .decoded_and_normalized_value(quick_xml::XmlVersion::Implicit1_0, reader.decoder())
                .map_err(|e| e.to_string())?
                .into_owned();
            attrs.insert(key, value);
        }
        Ok(Node {
            name: String::from_utf8_lossy(node.local_name().as_ref()).into_owned(),
            attrs,
            children: Vec::new(),
        })
    };
    loop {
        let position = reader.buffer_position();
        match reader
            .read_event()
            .map_err(|e| format!("XML at byte {position}: {e}"))?
        {
            Event::Start(ref node) => {
                if stack.len() > 64 {
                    return Err("The XML is nested too deeply.".into());
                }
                let node = open(node, &reader)?;
                stack.push(node);
            }
            Event::Empty(ref node) => {
                let node = open(node, &reader)?;
                stack.last_mut().expect("root").children.push(node);
            }
            Event::End(_) => {
                let node = stack.pop().expect("open element");
                stack
                    .last_mut()
                    .ok_or("An end tag has no start.")?
                    .children
                    .push(node);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return Err("The XML ends inside an element.".into());
    }
    Ok(stack.pop().expect("root"))
}

/// A number as GSDML writes it: decimal or `0x…`.
fn number(text: &str) -> Option<u64> {
    let text = text.trim();
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

/// A number that may be negative (`DefaultValue`, `Content`).
fn signed(text: &str) -> Option<i64> {
    let text = text.trim();
    match text.strip_prefix('-') {
        Some(rest) => number(rest).map(|n| -(n as i64)),
        None => number(text).map(|n| n as i64),
    }
}

fn numbers(text: &str) -> Vec<u32> {
    text.split_whitespace()
        .filter_map(number)
        .map(|n| n.min(u32::MAX as u64) as u32)
        .collect()
}

/// The first number of a slot list (`1`, `1..8`, `1 3 5`).
fn first_slot(text: &str) -> Option<u16> {
    let first = text.split_whitespace().next()?;
    number(first.split("..").next()?).map(|n| n.min(u16::MAX as u64) as u16)
}

/// The bytes of a GSDML data type; `length` for the types that carry one.
pub(crate) fn type_bytes(data_type: &str, length: Option<u64>) -> Option<u32> {
    let fixed = match data_type {
        "Boolean" | "Integer8" | "Unsigned8" | "Unsigned8_S" | "Integer8_S" => 1,
        "Integer16" | "Unsigned16" | "Unsigned16_S" | "Integer16_S" | "N2" | "V2" | "L2" | "R2"
        | "T2" | "D2" | "E2" | "X2" | "Unipolar2.16" => 2,
        "Integer32" | "Unsigned32" | "Float32" | "N4" | "T4" | "C4" | "X4" => 4,
        "Float32+Unsigned8" | "Float32+Status8" | "F_MessageTrailer5Byte" => 5,
        "F_MessageTrailer4Byte" => 4,
        "Unsigned8+Unsigned8" => 2,
        "Integer64"
        | "Unsigned64"
        | "Float64"
        | "TimeStamp"
        | "TimeStampDifference"
        | "TimeStampDifferenceShort" => 8,
        "TimeOfDay with date indication" | "TimeDifference with date indication" => 6,
        "TimeOfDay without date indication" | "TimeDifference without date indication" => 4,
        "Date" => 7,
        "OctetString"
        | "VisibleString"
        | "UnicodeString8"
        | "61131_STRING"
        | "61131_WSTRING"
        | "OctetString_S"
        | "OctetString2+Unsigned8" => {
            return length.map(|l| l.min(1440) as u32);
        }
        _ => return None,
    };
    Some(fixed)
}

fn data_items(
    io: Option<&Node>,
    side: &str,
    text: &Texts,
    owner: &str,
) -> Result<Vec<DataItem>, String> {
    let Some(part) = io.and_then(|io| io.child(side)) else {
        return Ok(Vec::new());
    };
    part.all("DataItem")
        .map(|item| {
            let data_type = item.attr("DataType").to_owned();
            let length = number(item.attr("Length"));
            let bytes = type_bytes(&data_type, length).ok_or_else(|| {
                format!("{owner}: {side} has the data type {data_type}, which is not known (or has no Length).")
            })?;
            Ok(DataItem {
                name: text.get(item.attr("TextId")),
                data_type,
                bytes,
                bits: item.attr("UseAsBits") == "true",
            })
        })
        .collect()
}

/// Writes `value` into `data` big-endian (PROFINET's order) at a byte and, for bits, bit offset.
fn put(data: &mut [u8], byte: usize, bit: u32, kind: &str, length: u32, value: i64) {
    let width = match kind {
        "Bit" => {
            if let Some(b) = data.get_mut(byte) {
                let mask = 1u8 << (bit % 8);
                *b = if value != 0 { *b | mask } else { *b & !mask };
            }
            return;
        }
        "BitArea" => {
            let length = length.clamp(1, 15);
            if let Some(b) = data.get_mut(byte) {
                let mask = (((1u16 << length) - 1) << (bit % 8)) as u8;
                *b = (*b & !mask) | (((value as u16) << (bit % 8)) as u8 & mask);
            }
            return;
        }
        "Unsigned8" | "Integer8" => 1,
        "Unsigned16" | "Integer16" => 2,
        "Unsigned32" | "Integer32" => 4,
        "Unsigned64" | "Integer64" => 8,
        _ => return,
    };
    let bytes = value.to_be_bytes();
    for (i, b) in bytes[8 - width..].iter().enumerate() {
        if let Some(slot) = data.get_mut(byte + i) {
            *slot = *b;
        }
    }
}

fn records(list: Option<&Node>, text: &Texts, owner: &str) -> Result<Vec<Record>, String> {
    let Some(list) = list else {
        return Ok(Vec::new());
    };
    list.all("ParameterRecordDataItem")
        .map(|item| {
            let index = number(item.attr("Index"))
                .filter(|i| *i <= 0xffff)
                .ok_or_else(|| format!("{owner}: a parameter record has no Index."))?
                as u16;
            let length = number(item.attr("Length")).unwrap_or(0);
            if length > 4096 {
                return Err(format!(
                    "{owner}: record {index} is longer than 4096 bytes."
                ));
            }
            let mut data = vec![0u8; length as usize];
            for constant in item.all("Const") {
                let offset = number(constant.attr("ByteOffset")).unwrap_or(0) as usize;
                for (i, byte) in constant
                    .attr("Data")
                    .split(',')
                    .filter(|b| !b.trim().is_empty())
                    .enumerate()
                {
                    let byte = number(byte).filter(|b| *b <= 0xff).ok_or_else(|| {
                        format!("{owner}: record {index} has Const data that is not bytes.")
                    })?;
                    if let Some(slot) = data.get_mut(offset + i) {
                        *slot = byte as u8;
                    }
                }
            }
            let name = item
                .child("Name")
                .map(|n| text.get(n.attr("TextId")))
                .unwrap_or_default();
            // The menu each setting stands in: the innermost item that names it.
            let mut groups: BTreeMap<&str, String> = BTreeMap::new();
            if let Some(menus) = item.child("MenuList") {
                for menu in menus.all("MenuItem") {
                    let title = menu
                        .child("Name")
                        .map(|n| text.get(n.attr("TextId")))
                        .unwrap_or_default();
                    for reference in menu.all("ParameterRef") {
                        let title = if title == name {
                            String::new()
                        } else {
                            title.clone()
                        };
                        groups.insert(reference.attr("ParameterTarget"), title);
                    }
                }
            }
            let mut fields = Vec::new();
            for reference in item.all("Ref") {
                let byte = number(reference.attr("ByteOffset")).unwrap_or(0) as u32;
                let bit = number(reference.attr("BitOffset")).unwrap_or(0) as u32;
                let kind = reference.attr("DataType");
                let bits = number(reference.attr("BitLength")).unwrap_or(1) as u32;
                let value = signed(reference.attr("DefaultValue"));
                if let Some(value) = value {
                    put(&mut data, byte as usize, bit, kind, bits, value);
                }
                let shown = |attr: &str| reference.attr(attr).trim() != "false";
                if shown("Changeable") && shown("Visible") && FIELD_TYPES.contains(&kind) {
                    fields.push(Field {
                        name: text.get(reference.attr("TextId")),
                        group: groups
                            .get(reference.attr("ID"))
                            .cloned()
                            .unwrap_or_default(),
                        byte,
                        bit: if kind.starts_with("Bit") { bit } else { 0 },
                        data_type: kind.to_owned(),
                        bits: if kind == "BitArea" {
                            bits.clamp(1, 8)
                        } else {
                            0
                        },
                        default: value.unwrap_or(0),
                        allowed: reference.attr("AllowedValues").trim().to_owned(),
                        values: reference.attr("ValueItemTarget").trim().to_owned(),
                    });
                }
            }
            Ok(Record {
                index,
                name,
                transfer: number(item.attr("TransferSequence")).unwrap_or(0) as u32,
                data,
                fields,
            })
        })
        .collect()
}

/// The texts of `ExternalTextList`, primary language first.
struct Texts(BTreeMap<String, String>);

impl Texts {
    fn get(&self, id: &str) -> String {
        self.0.get(id).cloned().unwrap_or_default()
    }
}

fn info(node: &Node, text: &Texts) -> (String, String, String) {
    let info = node.child("ModuleInfo");
    let get = |name: &str| info.and_then(|i| i.child(name));
    (
        get("Name")
            .map(|n| text.get(n.attr("TextId")))
            .unwrap_or_default(),
        get("OrderNumber")
            .map(|n| n.attr("Value").trim().to_owned())
            .unwrap_or_default(),
        get("InfoText")
            .map(|n| text.get(n.attr("TextId")))
            .unwrap_or_default(),
    )
}

fn submodule(node: &Node, text: &Texts, owner: &str) -> Result<Submodule, String> {
    let id = node.attr("ID").to_owned();
    let ident = number(node.attr("SubmoduleIdentNumber"))
        .filter(|n| *n <= u32::MAX as u64)
        .ok_or_else(|| format!("{owner}: submodule {id} has no SubmoduleIdentNumber."))?
        as u32;
    let where_ = format!("{owner}/{id}");
    let io = node.child("IOData");
    let subslot = number(node.attr("SubslotNumber"))
        .map(|n| n.min(0xffff) as u16)
        .or_else(|| first_slot(node.attr("FixedInSubslots")))
        .unwrap_or(1);
    Ok(Submodule {
        name: info(node, text).0,
        choice: Choice::Fixed,
        ident,
        api: number(node.attr("API")).unwrap_or(0) as u32,
        subslot,
        input: data_items(io, "Input", text, &where_)?,
        output: data_items(io, "Output", text, &where_)?,
        records: records(node.child("RecordDataList"), text, &where_)?,
        id,
    })
}

/// A GSDML file's bytes as text: UTF-8 (with or without a byte order mark), or ISO-8859-1 when
/// the declaration says so or the bytes are not UTF-8 (WAGO's files are ISO-8859-1).
pub fn decode(bytes: &[u8]) -> String {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_ascii_lowercase();
    let latin = head.contains("iso-8859-1") || head.contains("latin1");
    match std::str::from_utf8(bytes) {
        Ok(text) if !latin => text.trim_start_matches('\u{feff}').to_owned(),
        _ => bytes.iter().map(|&b| b as char).collect(),
    }
}

impl Gsdml {
    /// Reads a GSDML file.
    pub fn parse(text: &str) -> Result<Gsdml, String> {
        if text.len() > MAX_BYTES {
            return Err("The GSDML file is larger than 32 MiB.".into());
        }
        let root = tree(text.trim_start_matches('\u{feff}'))?;
        let body = root
            .find("ProfileBody")
            .ok_or("This is not a GSDML file (no ProfileBody).")?;
        let identity = body
            .child("DeviceIdentity")
            .ok_or("The GSDML file has no DeviceIdentity.")?;
        let id16 = |name: &str| {
            number(identity.attr(name))
                .filter(|n| *n <= 0xffff)
                .map(|n| n as u16)
                .ok_or_else(|| format!("DeviceIdentity has no {name}."))
        };
        let process = body
            .child("ApplicationProcess")
            .ok_or("The GSDML file has no ApplicationProcess.")?;
        let mut texts = BTreeMap::new();
        if let Some(list) = process.child("ExternalTextList") {
            // English first when there is a language list, the primary language over it.
            for language in list.all("Language").filter(|l| l.attr("lang") == "en") {
                for t in language.all("Text") {
                    texts.insert(t.attr("TextId").to_owned(), t.attr("Value").to_owned());
                }
            }
            if let Some(primary) = list.child("PrimaryLanguage") {
                for t in primary.all("Text") {
                    texts.insert(t.attr("TextId").to_owned(), t.attr("Value").to_owned());
                }
            }
        }
        let text = Texts(texts);
        // Submodules declared once (GSDML V2.3 and later) and pointed at from modules.
        let shared: BTreeMap<&str, &Node> = process
            .child("SubmoduleList")
            .map(|list| {
                list.all("SubmoduleItem")
                    .map(|s| (s.attr("ID"), s))
                    .collect()
            })
            .unwrap_or_default();
        let module_submodules =
            |node: &Node, owner: &str| -> Result<Vec<Submodule>, String> {
                let mut list = Vec::new();
                if let Some(virtual_) = node.child("VirtualSubmoduleList") {
                    for item in virtual_.all("VirtualSubmoduleItem") {
                        list.push(submodule(item, &text, owner)?);
                    }
                }
                if let Some(useable) = node.child("UseableSubmodules") {
                    for reference in useable.all("SubmoduleItemRef") {
                        let target = reference.attr("SubmoduleItemTarget");
                        let item = shared.get(target).ok_or_else(|| {
                            format!("{owner}: the submodule {target} is not in SubmoduleList.")
                        })?;
                        let mut sub = submodule(item, &text, owner)?;
                        let fixed = first_slot(reference.attr("FixedInSubslots"));
                        if let Some(slot) =
                            fixed.or_else(|| first_slot(reference.attr("AllowedInSubslots")))
                        {
                            sub.subslot = slot;
                        }
                        sub.choice = if fixed.is_some() {
                            Choice::Fixed
                        } else if !reference.attr("UsedInSubslots").trim().is_empty() {
                            Choice::Default
                        } else {
                            Choice::Alternative
                        };
                        list.push(sub);
                    }
                }
                if let Some(system) = node.child("SystemDefinedSubmoduleList") {
                    for item in system.children.iter().filter(|c| {
                        c.name == "InterfaceSubmoduleItem" || c.name == "PortSubmoduleItem"
                    }) {
                        list.push(submodule(item, &text, owner)?);
                    }
                }
                Ok(list)
            };
        let mut daps = Vec::new();
        for dap in process
            .child("DeviceAccessPointList")
            .ok_or("The GSDML file has no DeviceAccessPointList.")?
            .all("DeviceAccessPointItem")
        {
            let id = dap.attr("ID").to_owned();
            let (name, order, info_text) = info(dap, &text);
            let interface = dap.path(&["SystemDefinedSubmoduleList", "InterfaceSubmoduleItem"]);
            let timing =
                interface.and_then(|i| i.path(&["ApplicationRelations", "TimingProperties"]));
            let io = dap.child("IOConfigData");
            daps.push(Dap {
                ident: number(dap.attr("ModuleIdentNumber"))
                    .filter(|n| *n <= u32::MAX as u64)
                    .ok_or_else(|| {
                        format!("{id}: the device access point has no ModuleIdentNumber.")
                    })? as u32,
                name,
                order,
                info: info_text,
                slots: dap.attr("PhysicalSlots").to_owned(),
                object_index: number(dap.attr("ObjectUUID_LocalIndex"))
                    .map_or(1, |n| n.min(0xffff) as u16),
                min_device_interval: number(dap.attr("MinDeviceInterval")).unwrap_or(0) as u32,
                send_clock: timing
                    .map(|t| numbers(t.attr("SendClock")))
                    .filter(|v| !v.is_empty())
                    .unwrap_or(vec![32]),
                reduction_ratios: timing
                    .map(|t| numbers(t.attr("ReductionRatio")))
                    .unwrap_or_default(),
                max_input: io
                    .and_then(|io| number(io.attr("MaxInputLength")))
                    .unwrap_or(0) as u32,
                max_output: io
                    .and_then(|io| number(io.attr("MaxOutputLength")))
                    .unwrap_or(0) as u32,
                submodules: module_submodules(dap, &id)?,
                useable: dap
                    .child("UseableModules")
                    .map(|u| {
                        u.all("ModuleItemRef")
                            .map(|r| Useable {
                                module: r.attr("ModuleItemTarget").to_owned(),
                                allowed: r.attr("AllowedInSlots").to_owned(),
                                fixed: r.attr("FixedInSlots").to_owned(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                id,
            });
        }
        if daps.is_empty() {
            return Err("The GSDML file has no device access point.".into());
        }
        let mut modules = Vec::new();
        if let Some(list) = process.child("ModuleList") {
            for module in list.all("ModuleItem") {
                let id = module.attr("ID").to_owned();
                let (name, order, info_text) = info(module, &text);
                modules.push(Module {
                    ident: number(module.attr("ModuleIdentNumber"))
                        .filter(|n| *n <= u32::MAX as u64)
                        .ok_or_else(|| format!("{id}: the module has no ModuleIdentNumber."))?
                        as u32,
                    name,
                    order,
                    info: info_text,
                    submodules: module_submodules(module, &id)?,
                    id,
                });
            }
        }
        for dap in &daps {
            if let Some(missing) = dap
                .useable
                .iter()
                .find(|u| !modules.iter().any(|m| m.id == u.module))
            {
                return Err(format!(
                    "{}: the module {} is not in ModuleList.",
                    dap.id, missing.module
                ));
            }
        }
        let family = body.path(&["DeviceFunction", "Family"]);
        let mut values = BTreeMap::new();
        if let Some(list) = process.child("ValueList") {
            for item in list.all("ValueItem") {
                let named: Vec<(i64, String)> = item
                    .child("Assignments")
                    .into_iter()
                    .flat_map(|a| a.all("Assign"))
                    .filter_map(|a| Some((signed(a.attr("Content"))?, text.get(a.attr("TextId")))))
                    .collect();
                if !named.is_empty() {
                    values.insert(item.attr("ID").to_owned(), named);
                }
            }
        }
        Ok(Gsdml {
            values,
            vendor_id: id16("VendorID")?,
            device_id: id16("DeviceID")?,
            vendor_name: identity
                .child("VendorName")
                .map(|v| v.attr("Value").to_owned())
                .unwrap_or_default(),
            family: family
                .map(|f| {
                    format!("{} {}", f.attr("MainFamily"), f.attr("ProductFamily"))
                        .trim()
                        .to_owned()
                })
                .unwrap_or_default(),
            info: identity
                .child("InfoText")
                .map(|i| text.get(i.attr("TextId")))
                .unwrap_or_default(),
            daps,
            modules,
        })
    }

    /// The device access point with this ID or order number; the only one when `None`.
    pub fn dap(&self, wanted: Option<&str>) -> Result<&Dap, String> {
        match wanted {
            Some(wanted) => self
                .daps
                .iter()
                .find(|d| d.id == wanted || d.order == wanted)
                .ok_or_else(|| format!("No device access point is called {wanted}.")),
            None if self.daps.len() == 1 => Ok(&self.daps[0]),
            None => Err(format!(
                "The file has {} device access points; choose one with --dap: {}",
                self.daps.len(),
                self.daps
                    .iter()
                    .map(|d| d.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// A short description: the device and its access points and modules.
    pub fn summary(&self) -> String {
        let mut out = format!(
            "{} {} (VendorID 0x{:04x}, DeviceID 0x{:04x})\n",
            self.vendor_name, self.family, self.vendor_id, self.device_id
        );
        for dap in &self.daps {
            let _ = writeln!(
                out,
                "  access point {}: {} {} (ident 0x{:08x}, slots {}, {} modules fit)",
                dap.id,
                dap.order,
                dap.name,
                dap.ident,
                dap.slots,
                dap.useable.len()
            );
        }
        let _ = write!(out, "  {} modules", self.modules.len());
        out
    }

    /// The `[identity.profinet]` and `[communication.profinet]` tables of catalog format 3 for
    /// one device access point and the modules it takes. `file` is the GSDML file's name.
    pub fn catalog(&self, dap: &Dap, file: &str) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "# From {} by procerion-profinet gsdml. Do not edit by hand.",
            quoted(file)
        );
        let _ = writeln!(out, "[identity.profinet]");
        let _ = writeln!(out, "vendor_id = \"0x{:04x}\"", self.vendor_id);
        let _ = writeln!(out, "device_id = \"0x{:04x}\"", self.device_id);
        let _ = writeln!(out);
        let _ = writeln!(out, "[communication.profinet]");
        let _ = writeln!(out, "gsdml = {}", quoted(file));
        let _ = writeln!(out, "access_point = {}", quoted(&dap.id));
        let _ = writeln!(out, "ident = \"0x{:08x}\"", dap.ident);
        let _ = writeln!(out, "slots = {}", quoted(&dap.slots));
        let _ = writeln!(out, "object_index = {}", dap.object_index);
        let _ = writeln!(out, "min_device_interval = {}", dap.min_device_interval);
        let _ = writeln!(out, "send_clock = {}", list(&dap.send_clock));
        if !dap.reduction_ratios.is_empty() {
            let _ = writeln!(out, "reduction_ratios = {}", list(&dap.reduction_ratios));
        }
        let _ = writeln!(out, "max_input = {}", dap.max_input);
        let _ = writeln!(out, "max_output = {}", dap.max_output);
        let lists = self.field_lists(dap);
        for sub in &dap.submodules {
            let _ = writeln!(out);
            let _ = writeln!(out, "[[communication.profinet.submodule]]");
            write_submodule(&mut out, "communication.profinet.submodule", sub, &lists);
        }
        for useable in &dap.useable {
            let module = self
                .modules
                .iter()
                .find(|m| m.id == useable.module)
                .expect("checked in parse");
            let _ = writeln!(out);
            let _ = writeln!(out, "[[communication.profinet.module]]");
            let _ = writeln!(out, "id = {}", quoted(&module.id));
            if !module.order.is_empty() {
                let _ = writeln!(out, "order = {}", quoted(&module.order));
            }
            let _ = writeln!(out, "name = {}", quoted(&module.name));
            let _ = writeln!(out, "ident = \"0x{:08x}\"", module.ident);
            if !useable.allowed.is_empty() {
                let _ = writeln!(out, "slots = {}", quoted(&useable.allowed));
            }
            if !useable.fixed.is_empty() {
                let _ = writeln!(out, "fixed = {}", quoted(&useable.fixed));
            }
            for sub in &module.submodules {
                let _ = writeln!(out);
                let _ = writeln!(out, "[[communication.profinet.module.submodule]]");
                write_submodule(
                    &mut out,
                    "communication.profinet.module.submodule",
                    sub,
                    &lists,
                );
            }
        }
        if !lists.lists.is_empty() {
            let _ = writeln!(out);
            let _ = writeln!(out, "[communication.profinet.fields]");
            for (name, fields) in &lists.lists {
                let _ = writeln!(out, "{} = [", key(name));
                for field in fields {
                    let _ = writeln!(out, "  {},", inline(&field_json(field)));
                }
                let _ = writeln!(out, "]");
            }
        }
        let values = self.used_values(&lists);
        if !values.is_empty() {
            let _ = writeln!(out);
            let _ = writeln!(out, "[communication.profinet.values]");
            for (id, list) in &values {
                let _ = writeln!(out, "{} = {}", key(id), inline(list));
            }
        }
        out
    }
}

impl Gsdml {
    /// `[identity.profinet]` as JSON.
    pub fn identity(&self) -> serde_json::Value {
        serde_json::json!({
            "vendor_id": format!("0x{:04x}", self.vendor_id),
            "device_id": format!("0x{:04x}", self.device_id),
        })
    }

    /// `[communication.profinet]` of one access point as JSON, the same as `catalog` writes
    /// (and as Studio passes on to the driver in fieldbus.json).
    pub fn communication(&self, dap: &Dap) -> serde_json::Value {
        use serde_json::{json, Map, Value};
        let mut out = Map::new();
        out.insert("gsdml".into(), json!(""));
        out.insert("access_point".into(), json!(dap.id));
        out.insert("ident".into(), json!(format!("0x{:08x}", dap.ident)));
        out.insert("slots".into(), json!(dap.slots));
        out.insert("object_index".into(), json!(dap.object_index));
        out.insert("min_device_interval".into(), json!(dap.min_device_interval));
        out.insert("send_clock".into(), json!(dap.send_clock));
        if !dap.reduction_ratios.is_empty() {
            out.insert("reduction_ratios".into(), json!(dap.reduction_ratios));
        }
        out.insert("max_input".into(), json!(dap.max_input));
        out.insert("max_output".into(), json!(dap.max_output));
        let lists = self.field_lists(dap);
        let submodule = |sub: &Submodule| -> Value {
            let mut m = Map::new();
            m.insert("subslot".into(), json!(sub.subslot));
            m.insert("ident".into(), json!(format!("0x{:08x}", sub.ident)));
            if !sub.name.is_empty() {
                m.insert("name".into(), json!(sub.name));
            }
            match sub.choice {
                Choice::Fixed => {}
                Choice::Default => {
                    m.insert("use".into(), json!("default"));
                }
                Choice::Alternative => {
                    m.insert("use".into(), json!("alternative"));
                }
            }
            if sub.api != 0 {
                m.insert("api".into(), json!(sub.api));
            }
            m.insert("input".into(), json!(sub.input_bytes()));
            m.insert("output".into(), json!(sub.output_bytes()));
            if let Some(types) = item_types(&sub.input) {
                m.insert("input_types".into(), json!(types));
            }
            if let Some(types) = item_types(&sub.output) {
                m.insert("output_types".into(), json!(types));
            }
            if !sub.records.is_empty() {
                let records: Vec<Value> = sub
                    .records
                    .iter()
                    .map(|r| record_json(r, lists.key(sub, r)))
                    .collect();
                m.insert("record".into(), Value::Array(records));
            }
            Value::Object(m)
        };
        out.insert(
            "submodule".into(),
            Value::Array(dap.submodules.iter().map(submodule).collect()),
        );
        let modules: Vec<Value> = dap
            .useable
            .iter()
            .filter_map(|u| {
                self.modules
                    .iter()
                    .find(|m| m.id == u.module)
                    .map(|m| (u, m))
            })
            .map(|(u, module)| {
                let mut m = Map::new();
                m.insert("id".into(), json!(module.id));
                if !module.order.is_empty() {
                    m.insert("order".into(), json!(module.order));
                }
                m.insert("name".into(), json!(module.name));
                m.insert("ident".into(), json!(format!("0x{:08x}", module.ident)));
                if !u.allowed.is_empty() {
                    m.insert("slots".into(), json!(u.allowed));
                }
                if !u.fixed.is_empty() {
                    m.insert("fixed".into(), json!(u.fixed));
                }
                m.insert(
                    "submodule".into(),
                    Value::Array(module.submodules.iter().map(submodule).collect()),
                );
                Value::Object(m)
            })
            .collect();
        if !modules.is_empty() {
            out.insert("module".into(), Value::Array(modules));
        }
        if !lists.lists.is_empty() {
            let fields: Map<String, Value> = lists
                .lists
                .iter()
                .map(|(name, fields)| {
                    (
                        name.clone(),
                        Value::Array(fields.iter().map(field_json).collect()),
                    )
                })
                .collect();
            out.insert("fields".into(), Value::Object(fields));
        }
        let values = self.used_values(&lists);
        if !values.is_empty() {
            out.insert("values".into(), Value::Object(values));
        }
        Value::Object(out)
    }

    /// The settings of the records of one access point and its modules, each list once
    /// (many modules share a submodule, and many submodules the same settings).
    fn field_lists(&self, dap: &Dap) -> FieldLists {
        let mut submodules: Vec<&Submodule> = dap.submodules.iter().collect();
        for useable in &dap.useable {
            if let Some(module) = self.modules.iter().find(|m| m.id == useable.module) {
                submodules.extend(&module.submodules);
            }
        }
        let mut out = FieldLists::default();
        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        for sub in submodules {
            for record in sub.records.iter().filter(|r| !r.fields.is_empty()) {
                let content =
                    serde_json::Value::Array(record.fields.iter().map(field_json).collect())
                        .to_string();
                let name = seen
                    .entry(content)
                    .or_insert_with(|| {
                        let name = format!("{}/{}", sub.id, record.index);
                        out.lists.insert(name.clone(), record.fields.clone());
                        name
                    })
                    .clone();
                out.keys.insert((sub.id.clone(), record.index), name);
            }
        }
        out
    }

    /// The value lists the settings of one access point and its modules name, as JSON
    /// (`[communication.profinet.values]`: ID → `[{value, text}]`).
    fn used_values(&self, lists: &FieldLists) -> serde_json::Map<String, serde_json::Value> {
        let mut out = serde_json::Map::new();
        for field in lists.lists.values().flatten() {
            if let Some(list) = self.values.get(&field.values) {
                out.entry(field.values.clone()).or_insert_with(|| {
                    serde_json::Value::Array(
                        list.iter()
                            .map(|(value, text)| serde_json::json!({"value": value, "text": text}))
                            .collect(),
                    )
                });
            }
        }
        out
    }
}

/// The lists of settings of a catalog (`[communication.profinet.fields]`), named after the
/// first submodule and record that has them, and which list each record has.
#[derive(Default)]
struct FieldLists {
    lists: BTreeMap<String, Vec<Field>>,
    keys: BTreeMap<(String, u16), String>,
}

impl FieldLists {
    fn key(&self, sub: &Submodule, record: &Record) -> Option<&str> {
        self.keys
            .get(&(sub.id.clone(), record.index))
            .map(String::as_str)
    }
}

/// A parameter record as the catalog has it: index, transfer sequence, default bytes, name and
/// the list of the settings a user may change (`fields`, in `[communication.profinet.fields]`).
fn record_json(r: &Record, fields: Option<&str>) -> serde_json::Value {
    use serde_json::{json, Map, Value};
    let mut m = Map::new();
    m.insert("index".into(), json!(r.index));
    if r.transfer != 0 {
        m.insert("transfer".into(), json!(r.transfer));
    }
    let data: String = r.data.iter().map(|b| format!("{b:02x}")).collect();
    m.insert("data".into(), json!(data));
    if !r.name.is_empty() {
        m.insert("name".into(), json!(r.name));
    }
    if let Some(fields) = fields {
        m.insert("fields".into(), Value::String(fields.to_owned()));
    }
    Value::Object(m)
}

fn field_json(f: &Field) -> serde_json::Value {
    use serde_json::{json, Map, Value};
    let mut m = Map::new();
    m.insert("name".into(), json!(f.name));
    if !f.group.is_empty() {
        m.insert("group".into(), json!(f.group));
    }
    m.insert("byte".into(), json!(f.byte));
    if f.bit != 0 {
        m.insert("bit".into(), json!(f.bit));
    }
    m.insert("type".into(), json!(f.data_type));
    if f.bits != 0 {
        m.insert("bits".into(), json!(f.bits));
    }
    m.insert("default".into(), json!(f.default));
    if !f.allowed.is_empty() {
        m.insert("allowed".into(), json!(f.allowed));
    }
    if !f.values.is_empty() {
        m.insert("values".into(), json!(f.values));
    }
    Value::Object(m)
}

/// A JSON value as a TOML inline value (one line).
fn inline(value: &serde_json::Value) -> String {
    use serde_json::Value;
    match value {
        Value::String(s) => quoted(s),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Array(list) => format!(
            "[{}]",
            list.iter().map(inline).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(map) => format!(
            "{{ {} }}",
            map.iter()
                .map(|(k, v)| format!("{} = {}", key(k), inline(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Null => "\"\"".into(),
    }
}

/// A TOML key: bare when it may be, else quoted.
fn key(text: &str) -> String {
    if !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        text.to_owned()
    } else {
        quoted(text)
    }
}

/// The bytes of a number item whose order is turned around between the bus (big-endian) and
/// the process image (the runtime's own order, little-endian); `Float32+Status8` turns its
/// first four.
pub fn turned(data_type: &str) -> Option<usize> {
    match data_type {
        "Integer16" | "Unsigned16" | "Integer16_S" | "Unsigned16_S" => Some(2),
        "Integer32" | "Unsigned32" | "Float32" | "Float32+Unsigned8" | "Float32+Status8" => Some(4),
        "Integer64" | "Unsigned64" | "Float64" => Some(8),
        _ => None,
    }
}

/// The data types of a submodule's items, written only when one of them is a number whose byte
/// order matters (`Integer16`, `Float32`); a string type with its length (`OctetString[4]`).
fn item_types(items: &[DataItem]) -> Option<Vec<String>> {
    if !items
        .iter()
        .any(|i| turned(&i.data_type).is_some())
    {
        return None;
    }
    Some(
        items
            .iter()
            .map(|i| match type_bytes(&i.data_type, None) {
                Some(_) => i.data_type.clone(),
                None => format!("{}[{}]", i.data_type, i.bytes),
            })
            .collect(),
    )
}

fn write_submodule(out: &mut String, table: &str, sub: &Submodule, lists: &FieldLists) {
    let _ = writeln!(out, "subslot = {}", sub.subslot);
    let _ = writeln!(out, "ident = \"0x{:08x}\"", sub.ident);
    if !sub.name.is_empty() {
        let _ = writeln!(out, "name = {}", quoted(&sub.name));
    }
    match sub.choice {
        Choice::Fixed => {}
        Choice::Default => {
            let _ = writeln!(out, "use = \"default\"");
        }
        Choice::Alternative => {
            let _ = writeln!(out, "use = \"alternative\"");
        }
    }
    if sub.api != 0 {
        let _ = writeln!(out, "api = {}", sub.api);
    }
    let _ = writeln!(out, "input = {}", sub.input_bytes());
    let _ = writeln!(out, "output = {}", sub.output_bytes());
    for (key, items) in [("input_types", &sub.input), ("output_types", &sub.output)] {
        if let Some(types) = item_types(items) {
            let types: Vec<String> = types.iter().map(|t| quoted(t)).collect();
            let _ = writeln!(out, "{key} = [{}]", types.join(", "));
        }
    }
    for record in &sub.records {
        let _ = writeln!(out);
        let _ = writeln!(out, "[[{table}.record]]");
        let _ = writeln!(out, "index = {}", record.index);
        if record.transfer != 0 {
            let _ = writeln!(out, "transfer = {}", record.transfer);
        }
        let data: String = record.data.iter().map(|b| format!("{b:02x}")).collect();
        let _ = writeln!(out, "data = \"{data}\"");
        if !record.name.is_empty() {
            let _ = writeln!(out, "name = {}", quoted(&record.name));
        }
        if let Some(fields) = lists.key(sub, record) {
            let _ = writeln!(out, "fields = {}", quoted(fields));
        }
    }
}

fn list(values: &[u32]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// A TOML basic string.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A made-up GSDML in the shape of a real one; none of its numbers belong to a product.
    pub const SAMPLE: &str = include_str!("../tests/synthetic-gsdml.xml");

    #[test]
    fn the_device_its_access_point_and_modules_are_read() {
        let g = Gsdml::parse(SAMPLE).unwrap();
        assert_eq!((g.vendor_id, g.device_id), (0xfff0, 0x0042));
        assert_eq!(g.vendor_name, "Example Vendor");
        assert_eq!(g.daps.len(), 1);
        let dap = &g.daps[0];
        assert_eq!(dap.ident, 0x0000_0001);
        assert_eq!(dap.order, "EX-100");
        assert_eq!(dap.name, "Example coupler");
        assert_eq!(dap.slots, "0..8");
        assert_eq!(dap.send_clock, vec![32]);
        assert_eq!(dap.reduction_ratios, vec![1, 2, 4, 8, 16]);
        assert_eq!((dap.max_input, dap.max_output), (256, 256));
        let subslots: Vec<u16> = dap.submodules.iter().map(|s| s.subslot).collect();
        assert_eq!(subslots, vec![1, 0x8000, 0x8001, 0x8002]);
        assert_eq!(dap.useable.len(), 3);
        assert_eq!(g.modules.len(), 3);
        let di = &g.modules[0];
        assert_eq!((di.order.as_str(), di.ident), ("EX-DI8", 0x0000_0101));
        assert_eq!(di.submodules[0].input_bytes(), 1);
        assert!(di.submodules[0].input[0].bits);
        let ai = &g.modules[2];
        // Shared submodule (SubmoduleList) with two INT inputs and a status byte.
        assert_eq!(ai.submodules[0].input_bytes(), 5);
        assert_eq!(ai.submodules[0].output_bytes(), 0);
        // UsedInSubslots marks the preset; the other one for the same subslot is a choice.
        assert_eq!(ai.submodules[0].choice, Choice::Default);
        assert_eq!(
            (ai.submodules[1].choice, ai.submodules[1].input_bytes()),
            (Choice::Alternative, 4)
        );
        assert_eq!(dap.submodules[0].choice, Choice::Fixed);
    }

    #[test]
    fn a_records_default_bytes_come_from_const_and_ref() {
        let g = Gsdml::parse(SAMPLE).unwrap();
        let record = &g.modules[2].submodules[0].records[0];
        assert_eq!(record.index, 128);
        assert_eq!(record.name, "Channel settings");
        // Const 0x10 at 0, Unsigned16 1000 at 2 (big-endian), bit 1 of byte 1 set, BitArea of
        // three bits at bit 4 of byte 1 = 5.
        assert_eq!(record.data, vec![0x10, 0b0101_0010, 0x03, 0xe8]);
        // The settings a user may change, with their menu (the record's own menu is no group);
        // the unchangeable one is left out.
        let names: Vec<(&str, &str)> = record
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.group.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("Filter time", ""),
                ("Enable", "Channel 1"),
                ("Range", "Channel 1")
            ]
        );
        let range = &record.fields[2];
        assert_eq!(
            (range.byte, range.bit, range.bits, range.default),
            (1, 4, 3, 5)
        );
        assert_eq!(
            (range.allowed.as_str(), range.values.as_str()),
            ("0..2 5", "V_Range")
        );
        assert_eq!(g.values["V_Range"][3], (5, "4-20 mA".to_owned()));
        // Only the value lists that settings name go to the catalog.
        let json = g.communication(g.dap(None).unwrap());
        let values = json["values"].as_object().unwrap();
        assert_eq!(values.keys().collect::<Vec<_>>(), ["V_Range"]);
        assert_eq!(
            values["V_Range"][1],
            serde_json::json!({"value": 1, "text": "+-10 V"})
        );
        let list = &json["module"][2]["submodule"][0]["record"][0]["fields"];
        assert_eq!(list, "AI2 sub/128");
        let field = &json["fields"]["AI2 sub/128"][2];
        assert_eq!(
            field,
            &serde_json::json!({"name": "Range", "group": "Channel 1", "byte": 1, "bit": 4,
                "type": "BitArea", "bits": 3, "default": 5, "allowed": "0..2 5", "values": "V_Range"})
        );
    }

    #[test]
    fn the_catalog_tables_parse_as_toml_with_every_module() {
        let g = Gsdml::parse(SAMPLE).unwrap();
        let dap = g.dap(None).unwrap();
        let text = g.catalog(dap, "GSDML-V2.43-Example-EX100-20261207.xml");
        let value: serde_json::Value = toml_like(&text);
        assert_eq!(value["identity"]["profinet"]["device_id"], "0x0042");
        let modules = value["communication"]["profinet"]["module"]
            .as_array()
            .unwrap();
        assert_eq!(modules.len(), 3);
        assert_eq!(modules[2]["submodule"][0]["input"], 5);
        // Types where the byte order matters; none for a module of bytes.
        assert_eq!(
            modules[2]["submodule"][0]["input_types"],
            serde_json::json!(["Integer16", "Integer16", "Unsigned8"])
        );
        assert!(modules[0]["submodule"][0].get("input_types").is_none());
        assert_eq!(modules[2]["submodule"][0]["record"][0]["data"], "105203e8");
        assert_eq!(modules[2]["submodule"][0]["use"], "default");
        assert_eq!(modules[2]["submodule"][1]["use"], "alternative");
        assert_eq!(
            modules[2]["submodule"][1]["name"],
            "2 analog inputs, packed"
        );
        assert!(modules[0]["submodule"][0].get("use").is_none());
        assert_eq!(
            value["communication"]["profinet"]["submodule"][1]["subslot"],
            32768
        );
        // The JSON form is the same tables (with the file name filled in by `catalog`).
        let mut json = g.communication(dap);
        json["gsdml"] = "GSDML-V2.43-Example-EX100-20261207.xml".into();
        assert_eq!(value["communication"]["profinet"], json);
        assert_eq!(value["identity"]["profinet"], g.identity());
    }

    /// A maker's real file, when it lies in 3rd-party/ (never in git): every access point and
    /// module is read. `PROCERION_GSDML` = the file.
    #[test]
    #[ignore]
    fn a_makers_file_is_read_whole() {
        let path = std::env::var("PROCERION_GSDML").expect("PROCERION_GSDML");
        let g = Gsdml::parse(&decode(&std::fs::read(path).unwrap())).unwrap();
        // A switch (WAGO 852) has access points and no modules.
        assert!(!g.daps.is_empty());
        for dap in &g.daps {
            // Read back as Studio reads it, the same as the JSON form.
            let mut json = g.communication(dap);
            json["gsdml"] = "file.xml".into();
            assert_eq!(
                toml_like(&g.catalog(dap, "file.xml"))["communication"]["profinet"],
                json
            );
        }
    }

    #[test]
    fn latin_1_files_are_read() {
        let latin = SAMPLE
            .replace("UTF-8", "iso-8859-1")
            .replace("Example Vendor", "Exämple Vendor");
        let bytes: Vec<u8> = latin.chars().map(|c| c as u32 as u8).collect();
        assert_eq!(
            Gsdml::parse(&decode(&bytes)).unwrap().vendor_name,
            "Exämple Vendor"
        );
        assert_eq!(decode("\u{feff}<a/>".as_bytes()), "<a/>");
    }

    #[test]
    fn errors_say_what_is_missing() {
        assert!(Gsdml::parse("<a/>").unwrap_err().contains("ProfileBody"));
        let unknown = SAMPLE.replace("DataType=\"Integer16\"", "DataType=\"Mystery9\"");
        assert!(Gsdml::parse(&unknown).unwrap_err().contains("Mystery9"));
        let dangling = SAMPLE.replace("ModuleItemTarget=\"DI8\"", "ModuleItemTarget=\"Nowhere\"");
        assert!(Gsdml::parse(&dangling).unwrap_err().contains("Nowhere"));
        let g = Gsdml::parse(SAMPLE).unwrap();
        assert!(g.dap(Some("DAP 9")).is_err());
        assert_eq!(g.dap(Some("EX-100")).unwrap().id, "DAP 1");
    }

    /// The catalog's TOML read back with the toml crate Studio reads the catalog with.
    fn toml_like(text: &str) -> serde_json::Value {
        serde_json::to_value(text.parse::<toml::Value>().unwrap()).unwrap()
    }
}
