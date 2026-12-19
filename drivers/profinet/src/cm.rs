//! PROFINET context management (CM): the blocks an IO controller sends to set up an
//! application relation (AR) with a device and the blocks it gets back (docs/PROFINET.md, P4).
//!
//! The order of a start-up (legacy start-up mode): Connect (AR, IO CRs, alarm CR, expected
//! submodules) → the device answers with the frame IDs and any module difference → Write of
//! each parameter record → Control PrmEnd → the device calls the controller's Control with
//! ApplicationReady → cyclic data runs (P5) → Release.
//!
//! Field layout from the public descriptions of the PNIO blocks (all big-endian). Values this
//! side has had to choose without the standard at hand are named constants and marked
//! "check in the lab".
use crate::rpc::Uuid;

/// Block types.
pub const AR_BLOCK_REQ: u16 = 0x0101;
pub const IOCR_BLOCK_REQ: u16 = 0x0102;
pub const ALARM_CR_BLOCK_REQ: u16 = 0x0103;
pub const EXPECTED_SUBMODULE_BLOCK_REQ: u16 = 0x0104;
pub const WRITE_REQ_HEADER: u16 = 0x0008;
pub const READ_REQ_HEADER: u16 = 0x0009;
pub const CONTROL_PRM_END_REQ: u16 = 0x0110;
pub const CONTROL_APP_READY_REQ: u16 = 0x0112;
pub const RELEASE_REQ: u16 = 0x0114;
pub const AR_BLOCK_RES: u16 = 0x8101;
pub const IOCR_BLOCK_RES: u16 = 0x8102;
pub const ALARM_CR_BLOCK_RES: u16 = 0x8103;
pub const MODULE_DIFF_BLOCK: u16 = 0x8104;
pub const I_AND_M_0: u16 = 0x0020;
pub const REAL_IDENTIFICATION: u16 = 0x0013;

/// Control commands.
pub const PRM_END: u16 = 0x0001;
pub const APPLICATION_READY: u16 = 0x0002;
pub const RELEASE: u16 = 0x0004;
pub const DONE: u16 = 0x0008;

/// Record indexes.
pub const INDEX_I_AND_M_0: u16 = 0xaff0;
pub const INDEX_REAL_IDENTIFICATION: u16 = 0xf000;

/// The EtherType of PROFINET real-time frames (the UDP-RT port field carries it too).
pub const LT: u16 = 0x8892;
/// IOCR types.
pub const INPUT_CR: u16 = 1;
pub const OUTPUT_CR: u16 = 2;
/// The smallest and largest cyclic frame payload (C_SDU).
pub const MIN_DATA: usize = 40;
pub const MAX_DATA: usize = 1440;

/// AR properties: state active, parameter server = CM initiator, legacy start-up. Check in the lab.
pub const AR_PROPERTIES: u32 = 0x0000_0011;
/// The CM initiator's activity timeout in 100 ms (60 s).
pub const ACTIVITY_TIMEOUT: u16 = 600;
/// IOCR properties: the real-time class (1 = RT_CLASS_1, legacy frame IDs 0xC000–0xF7FF).
/// Check in the lab; some devices want 2 (RT_CLASS_2 without synchronisation).
pub const RT_CLASS_1: u32 = 1;
/// VLAN tag of the cyclic frames: priority 6, VLAN 0.
pub const IOCR_TAG: u16 = 0xc000;
/// The object UUID the controller gives as its own. Procerion has no PROFINET vendor ID; the
/// instance 1, device 1, vendor 0 is a placeholder that devices are not known to check.
pub const CONTROLLER_OBJECT: (u16, u16, u16) = (1, 0x0001, 0x0000);

/// The controller's end of the alarm CR (the device's alarm frames are addressed to it).
pub const LOCAL_ALARM_REFERENCE: u16 = 1;

/// What the controller expects in the device, and how often the data goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub vendor_id: u16,
    pub device_id: u16,
    /// The instance of the device's object UUID (`ObjectUUID_LocalIndex`).
    pub instance: u16,
    /// The device's name of station.
    pub station: String,
    /// The controller's name and MAC address.
    pub controller: String,
    pub controller_mac: [u8; 6],
    /// Send clock factor (×31.25 µs; 32 = 1 ms) and reduction ratio: cycle = both multiplied.
    pub send_clock: u16,
    pub reduction_ratio: u16,
    /// The device drops the AR after this many cycles without frames.
    pub watchdog: u16,
    pub rt_class: u32,
    /// Slot 0 is the device access point.
    pub modules: Vec<PlannedModule>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedModule {
    pub slot: u16,
    pub ident: u32,
    pub name: String,
    pub submodules: Vec<PlannedSubmodule>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedSubmodule {
    pub subslot: u16,
    pub ident: u32,
    pub api: u32,
    pub input: u16,
    pub output: u16,
    /// Parameter records written before PrmEnd: (index, transfer sequence, data).
    pub records: Vec<(u16, u32, Vec<u8>)>,
    /// The GSDML data types of the input and output items (`Integer16`, `OctetString[4]`);
    /// empty when every byte stands for itself.
    pub input_types: Vec<String>,
    pub output_types: Vec<String>,
}

// In gsdml.rs, which Studio also compiles (it reads GSDML files the user imports).
pub use crate::gsdml::turned;

/// The bytes of one item written as in the catalog: a GSDML type, `Type[n]` for a string type.
pub fn item_bytes(item: &str) -> Option<usize> {
    match item.split_once('[') {
        Some((name, rest)) => {
            let n: u64 = rest.strip_suffix(']')?.parse().ok()?;
            crate::gsdml::type_bytes(name, Some(n)).map(|n| n as usize)
        }
        None => crate::gsdml::type_bytes(item, None).map(|n| n as usize),
    }
}

/// A submodule's turns ((offset in its data, bytes) per number), its bytes, and the multiple its
/// data starts at in the image.
pub type Turns = (Vec<(usize, usize)>, usize, usize);

/// The turns of a submodule's items: (offset in its data, bytes), and where its data starts in
/// the image: at a multiple of its widest number, at most 4 (`%IW`, `%ID`).
pub fn turns(types: &[String]) -> Result<Turns, String> {
    let mut turns = Vec::new();
    let mut at = 0;
    let mut align = 1;
    for item in types {
        let bytes = item_bytes(item).ok_or_else(|| format!("unknown data type {item}"))?;
        if let Some(width) = turned(item.split('[').next().unwrap_or(item)) {
            turns.push((at, width));
            align = align.max(width.min(4));
        }
        at += bytes;
    }
    Ok((turns, at, align))
}

/// Where one submodule's data lies in the process image: from `frame` in the frame to `at` in
/// the image, with its numbers turned.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub frame: usize,
    pub length: usize,
    pub at: usize,
    pub turns: Vec<(usize, usize)>,
}

/// One direction of the process image: the spans in slot order, the bytes in all, and the
/// multiple the device's part must start at (its widest number, at most 4).
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub spans: Vec<Span>,
    pub bytes: usize,
    pub align: usize,
}

impl Default for Image {
    fn default() -> Self {
        Image {
            spans: Vec::new(),
            bytes: 0,
            align: 1,
        }
    }
}

impl Image {
    /// A frame's data in image order.
    pub fn read(&self, frame: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; self.bytes];
        for s in &self.spans {
            out[s.at..s.at + s.length].copy_from_slice(&frame[s.frame..s.frame + s.length]);
            for &(o, w) in &s.turns {
                out[s.at + o..s.at + o + w].reverse();
            }
        }
        out
    }

    /// Image bytes into a frame; missing bytes are 0.
    pub fn write(&self, image: &[u8], frame: &mut [u8]) {
        for s in &self.spans {
            for i in 0..s.length {
                frame[s.frame + i] = image.get(s.at + i).copied().unwrap_or(0);
            }
            for &(o, w) in &s.turns {
                frame[s.frame + o..s.frame + o + w].reverse();
            }
        }
    }
}

impl PlannedSubmodule {
    fn kind(&self) -> u16 {
        match (self.input > 0, self.output > 0) {
            (false, false) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (true, true) => 3,
        }
    }
    /// Whether it is a data object of the input CR: input data, or no data at all (its IOPS
    /// still goes in the input frame).
    fn in_input(&self) -> bool {
        self.input > 0 || self.output == 0
    }
}

/// Where one submodule's data, provider status or consumer status lies in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub api: u32,
    pub slot: u16,
    pub subslot: u16,
    pub offset: u16,
    pub length: u16,
}

/// One IO CR's frame: the data objects (data then a provider status byte each) and the
/// consumer status bytes for the other direction.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub length: u16,
    pub data: Vec<Placed>,
    pub iocs: Vec<Placed>,
}

/// The input frame (device → controller) and the output frame (controller → device).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub input: Frame,
    pub output: Frame,
}

impl Plan {
    fn submodules(&self) -> impl Iterator<Item = (&PlannedModule, &PlannedSubmodule)> {
        self.modules
            .iter()
            .flat_map(|m| m.submodules.iter().map(move |s| (m, s)))
    }

    /// The device's object UUID.
    pub fn object(&self) -> Uuid {
        Uuid::object(self.instance, self.device_id, self.vendor_id)
    }

    /// The cycle time in microseconds.
    pub fn cycle_us(&self) -> u32 {
        u32::from(self.send_clock) * u32::from(self.reduction_ratio) * 3125 / 100
    }

    /// The frames, in slot and subslot order.
    pub fn layout(&self) -> Result<Layout, String> {
        let mut subs: Vec<(&PlannedModule, &PlannedSubmodule)> = self.submodules().collect();
        subs.sort_by_key(|(m, s)| (m.slot, s.subslot));
        let place = |m: &PlannedModule, s: &PlannedSubmodule, offset: usize, length: u16| Placed {
            api: s.api,
            slot: m.slot,
            subslot: s.subslot,
            offset: offset as u16,
            length,
        };
        let frame = |data_of: &dyn Fn(&PlannedSubmodule) -> Option<u16>,
                     iocs_of: &dyn Fn(&PlannedSubmodule) -> bool| {
            let mut f = Frame::default();
            let mut offset = 0usize;
            for (m, s) in &subs {
                if let Some(length) = data_of(s) {
                    f.data.push(place(m, s, offset, length));
                    offset += usize::from(length) + 1;
                }
            }
            for (m, s) in &subs {
                if iocs_of(s) {
                    f.iocs.push(place(m, s, offset, 1));
                    offset += 1;
                }
            }
            if offset > MAX_DATA {
                return Err(format!(
                    "{offset} bytes do not fit in one frame (at most {MAX_DATA})."
                ));
            }
            f.length = offset.max(MIN_DATA) as u16;
            Ok(f)
        };
        let input = frame(&|s| s.in_input().then_some(s.input), &|s| s.output > 0)?;
        let output = frame(&|s| (s.output > 0).then_some(s.output), &|s| s.in_input())?;
        Ok(Layout { input, output })
    }

    /// The process image of the device: each submodule's data after the one before in slot
    /// order, at a multiple of its widest number, numbers in little-endian order.
    pub fn image(&self) -> Result<(Image, Image), String> {
        let layout = self.layout()?;
        let find = |slot: u16, subslot: u16| {
            self.modules
                .iter()
                .filter(|m| m.slot == slot)
                .flat_map(|m| &m.submodules)
                .find(|s| s.subslot == subslot)
        };
        let image = |frame: &Frame, input: bool| -> Result<Image, String> {
            let mut out = Image::default();
            for p in frame.data.iter().filter(|p| p.length > 0) {
                let s = find(p.slot, p.subslot).ok_or("a submodule is missing")?;
                let types = if input {
                    &s.input_types
                } else {
                    &s.output_types
                };
                let (turns, bytes, align) = turns(types)
                    .map_err(|e| format!("Slot {} subslot {}: {e}", p.slot, p.subslot))?;
                if !types.is_empty() && bytes != usize::from(p.length) {
                    return Err(format!(
                        "Slot {} subslot {}: the data types make {bytes} bytes, not {}.",
                        p.slot, p.subslot, p.length
                    ));
                }
                let at = out.bytes.div_ceil(align) * align;
                out.align = out.align.max(align);
                out.spans.push(Span {
                    frame: usize::from(p.offset),
                    length: usize::from(p.length),
                    at,
                    turns,
                });
                out.bytes = at + usize::from(p.length);
            }
            Ok(out)
        };
        Ok((image(&layout.input, true)?, image(&layout.output, false)?))
    }

    /// The Connect request's blocks.
    pub fn connect_blocks(&self, ar: Uuid, session: u16) -> Result<Vec<u8>, String> {
        if self.controller.is_empty() || self.controller.len() > 240 {
            return Err("The controller needs a name of 1–240 characters.".into());
        }
        let layout = self.layout()?;
        let mut out = Vec::new();
        // ARBlockReq
        let mut b = Vec::new();
        b.extend_from_slice(&1u16.to_be_bytes()); // IOCARSingle
        b.extend_from_slice(&ar.0);
        b.extend_from_slice(&session.to_be_bytes());
        b.extend_from_slice(&self.controller_mac);
        let (instance, device, vendor) = CONTROLLER_OBJECT;
        b.extend_from_slice(&Uuid::object(instance, device, vendor).0);
        b.extend_from_slice(&AR_PROPERTIES.to_be_bytes());
        b.extend_from_slice(&ACTIVITY_TIMEOUT.to_be_bytes());
        b.extend_from_slice(&LT.to_be_bytes());
        b.extend_from_slice(&(self.controller.len() as u16).to_be_bytes());
        b.extend_from_slice(self.controller.as_bytes());
        out.extend(block(AR_BLOCK_REQ, 0, &b));
        // IOCRBlockReq, input then output.
        for (kind, reference, frame, frame_id) in [
            (INPUT_CR, 1u16, &layout.input, 0xc001u16),
            (OUTPUT_CR, 2, &layout.output, 0xc002),
        ] {
            let mut b = Vec::new();
            b.extend_from_slice(&kind.to_be_bytes());
            b.extend_from_slice(&reference.to_be_bytes());
            b.extend_from_slice(&LT.to_be_bytes());
            b.extend_from_slice(&self.rt_class.to_be_bytes());
            b.extend_from_slice(&frame.length.to_be_bytes());
            b.extend_from_slice(&frame_id.to_be_bytes());
            b.extend_from_slice(&self.send_clock.to_be_bytes());
            b.extend_from_slice(&self.reduction_ratio.to_be_bytes());
            b.extend_from_slice(&1u16.to_be_bytes()); // phase
            b.extend_from_slice(&0u16.to_be_bytes()); // sequence
            b.extend_from_slice(&0xffff_ffffu32.to_be_bytes()); // frame send offset: any
            b.extend_from_slice(&self.watchdog.to_be_bytes());
            b.extend_from_slice(&self.watchdog.to_be_bytes()); // data hold factor
            b.extend_from_slice(&IOCR_TAG.to_be_bytes());
            b.extend_from_slice(&[0; 6]); // multicast MAC
            let mut apis: Vec<u32> = frame
                .data
                .iter()
                .chain(&frame.iocs)
                .map(|p| p.api)
                .collect();
            apis.sort_unstable();
            apis.dedup();
            b.extend_from_slice(&(apis.len() as u16).to_be_bytes());
            for api in apis {
                b.extend_from_slice(&api.to_be_bytes());
                for list in [&frame.data, &frame.iocs] {
                    let items: Vec<&Placed> = list.iter().filter(|p| p.api == api).collect();
                    b.extend_from_slice(&(items.len() as u16).to_be_bytes());
                    for p in items {
                        b.extend_from_slice(&p.slot.to_be_bytes());
                        b.extend_from_slice(&p.subslot.to_be_bytes());
                        b.extend_from_slice(&p.offset.to_be_bytes());
                    }
                }
            }
            out.extend(block(IOCR_BLOCK_REQ, 0, &b));
        }
        // AlarmCRBlockReq
        let mut b = Vec::new();
        b.extend_from_slice(&1u16.to_be_bytes()); // alarm CR type
        b.extend_from_slice(&LT.to_be_bytes());
        b.extend_from_slice(&0u32.to_be_bytes()); // properties: layer 2
        b.extend_from_slice(&1u16.to_be_bytes()); // RTA timeout factor (100 ms)
        b.extend_from_slice(&3u16.to_be_bytes()); // RTA retries
        b.extend_from_slice(&LOCAL_ALARM_REFERENCE.to_be_bytes());
        b.extend_from_slice(&200u16.to_be_bytes()); // max alarm data length
        b.extend_from_slice(&0xc000u16.to_be_bytes()); // tag header high priority
        b.extend_from_slice(&0xa000u16.to_be_bytes()); // tag header low priority
        out.extend(block(ALARM_CR_BLOCK_REQ, 0, &b));
        // ExpectedSubmoduleBlockReq, one per module.
        let mut modules: Vec<&PlannedModule> = self.modules.iter().collect();
        modules.sort_by_key(|m| m.slot);
        for module in modules {
            let mut apis: Vec<u32> = module.submodules.iter().map(|s| s.api).collect();
            apis.sort_unstable();
            apis.dedup();
            let mut b = Vec::new();
            b.extend_from_slice(&(apis.len() as u16).to_be_bytes());
            for api in apis {
                let subs: Vec<&PlannedSubmodule> =
                    module.submodules.iter().filter(|s| s.api == api).collect();
                b.extend_from_slice(&api.to_be_bytes());
                b.extend_from_slice(&module.slot.to_be_bytes());
                b.extend_from_slice(&module.ident.to_be_bytes());
                b.extend_from_slice(&0u16.to_be_bytes()); // module properties
                b.extend_from_slice(&(subs.len() as u16).to_be_bytes());
                for s in subs {
                    b.extend_from_slice(&s.subslot.to_be_bytes());
                    b.extend_from_slice(&s.ident.to_be_bytes());
                    b.extend_from_slice(&s.kind().to_be_bytes());
                    // DataDescription: input (also for a submodule without data), then output.
                    let mut describe = |direction: u16, length: u16| {
                        b.extend_from_slice(&direction.to_be_bytes());
                        b.extend_from_slice(&length.to_be_bytes());
                        b.extend_from_slice(&[1, 1]); // IOPS and IOCS are one byte
                    };
                    if s.in_input() {
                        describe(1, s.input);
                    }
                    if s.output > 0 {
                        describe(2, s.output);
                    }
                }
            }
            out.extend(block(EXPECTED_SUBMODULE_BLOCK_REQ, 0, &b));
        }
        Ok(out)
    }

    /// The parameter records in the order they are written: by transfer sequence, those
    /// without one (0) last, then by slot, subslot and index.
    pub fn records(&self) -> Vec<RecordWrite<'_>> {
        let mut list: Vec<(RecordWrite, u32)> = self
            .submodules()
            .flat_map(|(m, s)| {
                s.records.iter().map(move |(index, transfer, data)| {
                    (
                        (s.api, m.slot, s.subslot, *index, data.as_slice()),
                        *transfer,
                    )
                })
            })
            .collect();
        list.sort_by_key(|(r, transfer)| (*transfer == 0, *transfer, r.1, r.2, r.3));
        list.into_iter().map(|(r, _)| r).collect()
    }
}

/// A record to write: (API, slot, subslot, index, data).
pub type RecordWrite<'a> = (u32, u16, u16, u16, &'a [u8]);

/// A block of a body: (type, version low, body after the version).
pub type RawBlock<'a> = (u16, u8, &'a [u8]);

/// A block: type, length (after the length field), version 1.low, body.
pub fn block(kind: u16, version_low: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(6 + body.len());
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(&[1, version_low]);
    out.extend_from_slice(body);
    out
}

/// The blocks of a body: (type, version low, body).
pub fn blocks(mut bytes: &[u8]) -> Result<Vec<RawBlock<'_>>, String> {
    let mut list = Vec::new();
    while bytes.len() >= 6 {
        let kind = u16::from_be_bytes([bytes[0], bytes[1]]);
        let length = usize::from(u16::from_be_bytes([bytes[2], bytes[3]]));
        if length < 2 || bytes.len() < 4 + length {
            return Err(format!("block 0x{kind:04x} is longer than the packet"));
        }
        list.push((kind, bytes[5], &bytes[6..4 + length]));
        bytes = &bytes[4 + length..];
    }
    Ok(list)
}

/// Reads big-endian fields from a block body.
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Reader { bytes, at: 0 }
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let part = self
            .bytes
            .get(self.at..self.at + n)
            .ok_or_else(|| "a block is cut short".to_string())?;
        self.at += n;
        Ok(part)
    }
    pub fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    pub fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn uuid(&mut self) -> Result<Uuid, String> {
        Ok(Uuid(self.take(16)?.try_into().expect("16 bytes")))
    }
}

/// What the device answered to Connect.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Connected {
    pub ar: Uuid,
    pub session: u16,
    pub device_mac: [u8; 6],
    pub input_frame_id: u16,
    pub output_frame_id: u16,
    pub alarm_reference: u16,
    /// Modules and submodules that are not as expected; empty when all are.
    pub differences: Vec<ModuleDiff>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModuleDiff {
    pub api: u32,
    pub slot: u16,
    pub ident: u32,
    /// 0 no module, 1 wrong module, 2 proper module, 3 substitute.
    pub state: u16,
    pub submodules: Vec<SubmoduleDiff>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubmoduleDiff {
    pub subslot: u16,
    pub ident: u32,
    pub state: u16,
}

impl SubmoduleDiff {
    /// The identification part of the state: 0 OK, 1 substitute, 2 wrong, 3 no submodule.
    pub fn ident_info(&self) -> u16 {
        if self.state & 0x8000 != 0 {
            (self.state >> 11) & 0x0f
        } else {
            // The older form: 0 no submodule, 1 wrong, 2 locked by IO controller, 7 substitute.
            match self.state & 0x07 {
                0 => 3,
                1 => 2,
                7 => 1,
                _ => 0,
            }
        }
    }
}

impl ModuleDiff {
    /// One line per module and submodule that differs.
    pub fn text(&self) -> Vec<String> {
        let module = match self.state {
            0 => "no module".to_string(),
            1 => format!("wrong module (the device has 0x{:08x})", self.ident),
            3 => format!("substitute module 0x{:08x}", self.ident),
            _ => String::new(),
        };
        let mut lines = Vec::new();
        if !module.is_empty() {
            lines.push(format!("slot {}: {module}", self.slot));
        }
        for s in &self.submodules {
            let what = match s.ident_info() {
                0 => continue,
                1 => format!("substitute submodule 0x{:08x}", s.ident),
                2 => format!("wrong submodule (the device has 0x{:08x})", s.ident),
                _ => "no submodule".to_string(),
            };
            lines.push(format!(
                "slot {} subslot 0x{:04x}: {what}",
                self.slot, s.subslot
            ));
        }
        lines
    }
}

/// An IOCRBlockReq as a device reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IocrRequest {
    pub kind: u16,
    pub reference: u16,
    pub length: u16,
    pub frame_id: u16,
    pub send_clock: u16,
    pub reduction_ratio: u16,
    pub watchdog: u16,
    /// (API, slot, subslot, offset) of the data objects and of the consumer status bytes.
    pub data: Vec<(u32, u16, u16, u16)>,
    pub iocs: Vec<(u32, u16, u16, u16)>,
}

/// The IO CRs of a Connect request.
pub fn iocr_requests(list: &[RawBlock]) -> Result<Vec<IocrRequest>, String> {
    let mut out = Vec::new();
    for (_, _, b) in list.iter().filter(|b| b.0 == IOCR_BLOCK_REQ) {
        let mut r = Reader::new(b);
        let mut c = IocrRequest {
            kind: r.u16()?,
            reference: r.u16()?,
            ..IocrRequest::default()
        };
        r.u16()?; // LT
        r.u32()?; // properties
        c.length = r.u16()?;
        c.frame_id = r.u16()?;
        c.send_clock = r.u16()?;
        c.reduction_ratio = r.u16()?;
        r.take(8)?; // phase, sequence, frame send offset
        c.watchdog = r.u16()?;
        r.take(10)?; // data hold factor, tag, multicast MAC
        for _ in 0..r.u16()? {
            let api = r.u32()?;
            for list in [&mut c.data, &mut c.iocs] {
                for _ in 0..r.u16()? {
                    list.push((api, r.u16()?, r.u16()?, r.u16()?));
                }
            }
        }
        out.push(c);
    }
    Ok(out)
}

/// The data lengths of one expected submodule: ((slot, subslot), (input, output)).
pub type ExpectedLength = ((u16, u16), (u16, u16));

/// The data lengths the controller expects per submodule.
pub fn expected_lengths(list: &[RawBlock]) -> Result<Vec<ExpectedLength>, String> {
    let mut out = Vec::new();
    for (_, _, b) in list.iter().filter(|b| b.0 == EXPECTED_SUBMODULE_BLOCK_REQ) {
        let mut r = Reader::new(b);
        for _ in 0..r.u16()? {
            r.u32()?;
            let slot = r.u16()?;
            r.take(6)?; // ident, properties
            for _ in 0..r.u16()? {
                let subslot = r.u16()?;
                r.u32()?;
                let kind = r.u16()?;
                let mut lengths = (0, 0);
                for _ in 0..if kind == 3 { 2 } else { 1 } {
                    let direction = r.u16()?;
                    let length = r.u16()?;
                    r.take(2)?;
                    if direction == 2 {
                        lengths.1 = length;
                    } else {
                        lengths.0 = length;
                    }
                }
                out.push(((slot, subslot), lengths));
            }
        }
    }
    Ok(out)
}

/// Reads Connect's answer.
pub fn connected(body: &[u8]) -> Result<Connected, String> {
    let mut c = Connected::default();
    let mut ar_seen = false;
    for (kind, _, b) in blocks(body)? {
        let mut r = Reader::new(b);
        match kind {
            AR_BLOCK_RES => {
                r.u16()?;
                c.ar = r.uuid()?;
                c.session = r.u16()?;
                c.device_mac = r.take(6)?.try_into().expect("6 bytes");
                ar_seen = true;
            }
            IOCR_BLOCK_RES => {
                let kind = r.u16()?;
                r.u16()?;
                let frame = r.u16()?;
                if kind == INPUT_CR {
                    c.input_frame_id = frame;
                } else {
                    c.output_frame_id = frame;
                }
            }
            ALARM_CR_BLOCK_RES => {
                r.u16()?;
                c.alarm_reference = r.u16()?;
            }
            MODULE_DIFF_BLOCK => c.differences = module_diff(&mut r)?,
            _ => {}
        }
    }
    if !ar_seen {
        return Err("The device's answer to Connect has no ARBlockRes.".into());
    }
    Ok(c)
}

fn module_diff(r: &mut Reader) -> Result<Vec<ModuleDiff>, String> {
    let mut list = Vec::new();
    for _ in 0..r.u16()? {
        let api = r.u32()?;
        for _ in 0..r.u16()? {
            let slot = r.u16()?;
            let ident = r.u32()?;
            let state = r.u16()?;
            let mut submodules = Vec::new();
            for _ in 0..r.u16()? {
                submodules.push(SubmoduleDiff {
                    subslot: r.u16()?,
                    ident: r.u32()?,
                    state: r.u16()?,
                });
            }
            list.push(ModuleDiff {
                api,
                slot,
                ident,
                state,
                submodules,
            });
        }
    }
    Ok(list)
}

/// Writes a module difference block (the simulated device uses it).
pub fn module_diff_block(list: &[ModuleDiff]) -> Vec<u8> {
    let mut b = Vec::new();
    let mut apis: Vec<u32> = list.iter().map(|m| m.api).collect();
    apis.dedup();
    b.extend_from_slice(&(apis.len() as u16).to_be_bytes());
    for api in apis {
        let modules: Vec<&ModuleDiff> = list.iter().filter(|m| m.api == api).collect();
        b.extend_from_slice(&api.to_be_bytes());
        b.extend_from_slice(&(modules.len() as u16).to_be_bytes());
        for m in modules {
            b.extend_from_slice(&m.slot.to_be_bytes());
            b.extend_from_slice(&m.ident.to_be_bytes());
            b.extend_from_slice(&m.state.to_be_bytes());
            b.extend_from_slice(&(m.submodules.len() as u16).to_be_bytes());
            for s in &m.submodules {
                b.extend_from_slice(&s.subslot.to_be_bytes());
                b.extend_from_slice(&s.ident.to_be_bytes());
                b.extend_from_slice(&s.state.to_be_bytes());
            }
        }
    }
    block(MODULE_DIFF_BLOCK, 0, &b)
}

/// The header of a record write or read (64 bytes) and, for a write, the data.
#[allow(clippy::too_many_arguments)]
pub fn record_header(
    kind: u16,
    sequence: u16,
    ar: Uuid,
    api: u32,
    slot: u16,
    subslot: u16,
    index: u16,
    length: u32,
    target: Option<Uuid>,
) -> Vec<u8> {
    let mut b = Vec::with_capacity(58);
    b.extend_from_slice(&sequence.to_be_bytes());
    b.extend_from_slice(&ar.0);
    b.extend_from_slice(&api.to_be_bytes());
    b.extend_from_slice(&slot.to_be_bytes());
    b.extend_from_slice(&subslot.to_be_bytes());
    b.extend_from_slice(&[0, 0]);
    b.extend_from_slice(&index.to_be_bytes());
    b.extend_from_slice(&length.to_be_bytes());
    if let Some(target) = target {
        b.extend_from_slice(&target.0);
    }
    b.resize(58, 0);
    block(kind, 0, &b)
}

/// The record write's header from the device: its PNIO status.
pub fn written(body: &[u8]) -> Result<[u8; 4], String> {
    let (_, _, b) = blocks(body)?
        .into_iter()
        .find(|(kind, _, _)| *kind == 0x8008)
        .ok_or("The answer to Write has no IODWriteResHeader.")?;
    let mut r = Reader::new(b);
    r.take(2 + 16 + 4 + 2 + 2 + 2 + 2 + 4 + 2 + 2)?;
    Ok(r.take(4)?.try_into().expect("4 bytes"))
}

/// A read's data (after the 64-byte IODReadResHeader).
pub fn read_data(body: &[u8]) -> Result<&[u8], String> {
    if body.len() < 64 || u16::from_be_bytes([body[0], body[1]]) != 0x8009 {
        return Err("The answer to Read has no IODReadResHeader.".into());
    }
    let length =
        u32::from_be_bytes([body[6 + 30], body[6 + 31], body[6 + 32], body[6 + 33]]) as usize;
    Ok(&body[64..(64 + length).min(body.len())])
}

/// A control block (PrmEnd, ApplicationReady, Release and their answers).
pub fn control(kind: u16, ar: Uuid, session: u16, command: u16) -> Vec<u8> {
    let mut b = Vec::with_capacity(26);
    b.extend_from_slice(&[0, 0]);
    b.extend_from_slice(&ar.0);
    b.extend_from_slice(&session.to_be_bytes());
    b.extend_from_slice(&[0, 0]);
    b.extend_from_slice(&command.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    block(kind, 0, &b)
}

/// A control block's AR, session key and command.
pub fn control_fields(body: &[u8]) -> Result<(u16, Uuid, u16, u16), String> {
    let (kind, _, b) = blocks(body)?
        .into_iter()
        .next()
        .ok_or("The control call has no block.")?;
    let mut r = Reader::new(b);
    r.take(2)?;
    let ar = r.uuid()?;
    let session = r.u16()?;
    r.take(2)?;
    Ok((kind, ar, session, r.u16()?))
}

/// I&M0: what the device says it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Identification {
    pub vendor_id: u16,
    pub order: String,
    pub serial: String,
    pub hardware: u16,
    /// For example "V2.8.1".
    pub software: String,
}

pub fn identification(data: &[u8]) -> Result<Identification, String> {
    let (kind, _, b) = blocks(data)?
        .into_iter()
        .next()
        .ok_or("The I&M0 record is empty.")?;
    if kind != I_AND_M_0 {
        return Err(format!("The record is block 0x{kind:04x}, not I&M0."));
    }
    let mut r = Reader::new(b);
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
    let vendor_id = r.u16()?;
    let order = text(r.take(20)?);
    let serial = text(r.take(16)?);
    let hardware = r.u16()?;
    let prefix = r.u8()? as char;
    let (a, b2, c) = (r.u8()?, r.u8()?, r.u8()?);
    Ok(Identification {
        vendor_id,
        order,
        serial,
        hardware,
        software: format!("{prefix}{a}.{b2}.{c}"),
    })
}

/// RealIdentificationData: the modules and submodules the device has, (api, slot, module
/// ident, [(subslot, submodule ident)]).
pub type RealModule = (u32, u16, u32, Vec<(u16, u32)>);

pub fn real_identification(data: &[u8]) -> Result<Vec<RealModule>, String> {
    let (kind, version, b) = blocks(data)?
        .into_iter()
        .next()
        .ok_or("The RealIdentificationData record is empty.")?;
    if kind != REAL_IDENTIFICATION {
        return Err(format!(
            "The record is block 0x{kind:04x}, not RealIdentificationData."
        ));
    }
    let mut r = Reader::new(b);
    let mut list = Vec::new();
    // Version 1.1 lists APIs; 1.0 only API 0.
    let apis = if version >= 1 { r.u16()? } else { 1 };
    for _ in 0..apis {
        let api = if version >= 1 { r.u32()? } else { 0 };
        for _ in 0..r.u16()? {
            let slot = r.u16()?;
            let ident = r.u32()?;
            let mut subs = Vec::new();
            for _ in 0..r.u16()? {
                subs.push((r.u16()?, r.u32()?));
            }
            list.push((api, slot, ident, subs));
        }
    }
    Ok(list)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A coupler with a digital input module (1 byte), a digital output module (1 byte) and a
    /// module with both, like a WAGO rack.
    pub fn plan() -> Plan {
        let sub = |subslot: u16, ident: u32, input: u16, output: u16| PlannedSubmodule {
            subslot,
            ident,
            api: 0,
            input,
            output,
            records: Vec::new(),
            input_types: Vec::new(),
            output_types: Vec::new(),
        };
        let mut dap = sub(1, 0x0000_0001, 0, 0);
        // Longer than a block header, and shaped like one, as real records are.
        dap.records
            .push((4096, 0, vec![0x00, 0x20, 0x00, 0x40, 1, 2, 3, 4]));
        let mut both = sub(1, 0x0000_0003, 4, 2);
        both.records.push((128, 1, vec![0x10]));
        Plan {
            vendor_id: 0xfff0,
            device_id: 0x0042,
            instance: 1,
            station: "ex-1".into(),
            controller: "procerion".into(),
            controller_mac: [0x02, 0x50, 0x52, 0x43, 0, 2],
            send_clock: 32,
            reduction_ratio: 4,
            watchdog: 3,
            rt_class: RT_CLASS_1,
            modules: vec![
                PlannedModule {
                    slot: 0,
                    ident: 0x0000_0001,
                    name: "Example coupler".into(),
                    submodules: vec![dap, sub(0x8000, 0x8000, 0, 0), sub(0x8001, 0x8001, 0, 0)],
                },
                PlannedModule {
                    slot: 1,
                    ident: 0x101,
                    name: "DI8".into(),
                    submodules: vec![sub(1, 1, 1, 0)],
                },
                PlannedModule {
                    slot: 2,
                    ident: 0x102,
                    name: "DO8".into(),
                    submodules: vec![sub(1, 2, 0, 1)],
                },
                PlannedModule {
                    slot: 3,
                    ident: 0x201,
                    name: "Both".into(),
                    submodules: vec![both],
                },
            ],
        }
    }

    #[test]
    fn the_frames_hold_data_provider_and_consumer_status() {
        let layout = plan().layout().unwrap();
        // Input: DAP 1, 0x8000, 0x8001 (no data, IOPS only), DI8 (1 + IOPS), Both (4 + IOPS),
        // then the consumer status of DO8 and Both.
        let offsets: Vec<(u16, u16, u16)> = layout
            .input
            .data
            .iter()
            .map(|p| (p.slot, p.subslot, p.offset))
            .collect();
        assert_eq!(
            offsets,
            vec![
                (0, 1, 0),
                (0, 0x8000, 1),
                (0, 0x8001, 2),
                (1, 1, 3),
                (3, 1, 5)
            ]
        );
        let iocs: Vec<(u16, u16)> = layout
            .input
            .iocs
            .iter()
            .map(|p| (p.slot, p.offset))
            .collect();
        assert_eq!(iocs, vec![(2, 10), (3, 11)]);
        assert_eq!(layout.input.length, 40);
        // Output: DO8 (1 + IOPS), Both (2 + IOPS), then the consumer status of every input object.
        let out: Vec<(u16, u16)> = layout
            .output
            .data
            .iter()
            .map(|p| (p.slot, p.offset))
            .collect();
        assert_eq!(out, vec![(2, 0), (3, 2)]);
        assert_eq!(layout.output.iocs.len(), 5);
        assert_eq!(layout.output.iocs[0].offset, 5);
        assert_eq!(plan().cycle_us(), 4000);
    }

    #[test]
    fn numbers_lie_on_their_own_width_in_the_image_and_in_the_runtimes_order() {
        let mut plan = plan();
        // After the others: an analog module with two Integer16 and a status byte.
        let mut ai = plan.modules[1].submodules[0].clone();
        ai.input = 5;
        ai.input_types = vec!["Integer16".into(), "Integer16".into(), "Unsigned8".into()];
        plan.modules.push(PlannedModule {
            slot: 4,
            ident: 0x104,
            name: "AI2".into(),
            submodules: vec![ai],
        });
        let (input, output) = plan.image().unwrap();
        let spans: Vec<(usize, usize)> = input.spans.iter().map(|s| (s.at, s.length)).collect();
        // DI8 at 0, the module with 4 input bytes at 1 (bytes only), the AI2 on an even byte.
        assert_eq!(spans, vec![(0, 1), (1, 4), (6, 5)]);
        assert_eq!((input.bytes, input.align, output.align), (11, 2, 1));
        assert_eq!(input.spans[2].turns, vec![(0, 2), (2, 2)]);
        let layout = plan.layout().unwrap();
        let mut frame = vec![0u8; usize::from(layout.input.length)];
        let ai_at = input.spans[2].frame;
        frame[ai_at..ai_at + 5].copy_from_slice(&[0x12, 0x34, 0xff, 0xfe, 0x07]);
        let image = input.read(&frame);
        assert_eq!(&image[6..11], &[0x34, 0x12, 0xfe, 0xff, 0x07]);
        // Outputs go to the bus as they are when they have no types.
        let mut out = vec![0u8; usize::from(layout.output.length)];
        output.write(&[0xaa, 0xbb, 0xcc], &mut out);
        assert_eq!(out[output.spans[0].frame], 0xaa);
        assert_eq!(
            turns(&["OctetString[3]".into(), "Float32".into()]).unwrap(),
            (vec![(3, 4)], 7, 4)
        );
        assert!(turns(&["Nothing".into()]).is_err());
        // Types that do not add up to the data are an error.
        plan.modules[4].submodules[0].input = 6;
        assert!(plan.image().unwrap_err().contains("make 5 bytes, not 6"));
    }

    #[test]
    fn the_connect_request_has_its_blocks_in_order() {
        let ar = Uuid::new();
        let bytes = plan().connect_blocks(ar, 1).unwrap();
        let list = blocks(&bytes).unwrap();
        let kinds: Vec<u16> = list.iter().map(|b| b.0).collect();
        assert_eq!(
            kinds,
            vec![0x0101, 0x0102, 0x0102, 0x0103, 0x0104, 0x0104, 0x0104, 0x0104]
        );
        // ARBlockReq: type, AR UUID, session, MAC, object, properties, timeout, port, name.
        let ar_block = list[0].2;
        assert_eq!(&ar_block[2..18], &ar.0);
        assert_eq!(
            ar_block.len(),
            2 + 16 + 2 + 6 + 16 + 4 + 2 + 2 + 2 + "procerion".len()
        );
        assert!(ar_block.ends_with(b"procerion"));
        // The input IOCR: 40 bytes, 5 data objects and 2 consumer statuses in API 0.
        let mut r = Reader::new(list[1].2);
        assert_eq!(r.u16().unwrap(), INPUT_CR);
        r.take(2 + 2 + 4).unwrap();
        assert_eq!(r.u16().unwrap(), 40);
        r.take(2 + 2 + 2 + 2 + 2 + 4 + 2 + 2 + 2 + 6).unwrap();
        assert_eq!(
            (r.u16().unwrap(), r.u32().unwrap(), r.u16().unwrap()),
            (1, 0, 5)
        );
        // The module with both: input 4 and output 2 described.
        let mut r = Reader::new(list[7].2);
        assert_eq!(
            (
                r.u16().unwrap(),
                r.u32().unwrap(),
                r.u16().unwrap(),
                r.u32().unwrap()
            ),
            (1, 0, 3, 0x201)
        );
        r.take(2).unwrap();
        assert_eq!(r.u16().unwrap(), 1);
        assert_eq!(
            (r.u16().unwrap(), r.u32().unwrap(), r.u16().unwrap()),
            (1, 3, 3)
        );
        assert_eq!((r.u16().unwrap(), r.u16().unwrap()), (1, 4));
        r.take(2).unwrap();
        assert_eq!((r.u16().unwrap(), r.u16().unwrap()), (2, 2));
    }

    #[test]
    fn a_device_reads_the_io_crs_and_lengths_of_a_connect() {
        let p = plan();
        let request = p.connect_blocks(Uuid::new(), 1).unwrap();
        let list = blocks(&request).unwrap();
        let crs = iocr_requests(&list).unwrap();
        let layout = p.layout().unwrap();
        assert_eq!(crs.len(), 2);
        assert_eq!(
            (crs[0].kind, crs[0].length, crs[0].watchdog),
            (INPUT_CR, 40, 3)
        );
        assert_eq!(crs[0].data.len(), layout.input.data.len());
        assert_eq!(crs[1].iocs.len(), layout.output.iocs.len());
        assert_eq!(crs[1].data[1], (0, 3, 1, 2));
        let lengths = expected_lengths(&list).unwrap();
        assert!(lengths.contains(&((3, 1), (4, 2))));
        assert!(lengths.contains(&((0, 0x8000), (0, 0))));
    }

    #[test]
    fn records_go_by_transfer_sequence_then_place() {
        let plan = plan();
        let order: Vec<(u16, u16)> = plan.records().iter().map(|r| (r.1, r.3)).collect();
        assert_eq!(order, vec![(3, 128), (0, 4096)]);
    }

    #[test]
    fn the_answers_are_read() {
        let ar = Uuid::new();
        let mut body = Vec::new();
        let mut b = vec![0, 1];
        b.extend_from_slice(&ar.0);
        b.extend_from_slice(&[0, 7, 0, 0x30, 0xde, 1, 2, 3, 0x88, 0x92]);
        body.extend(block(AR_BLOCK_RES, 0, &b));
        body.extend(block(IOCR_BLOCK_RES, 0, &[0, 1, 0, 1, 0xc0, 0x10]));
        body.extend(block(IOCR_BLOCK_RES, 0, &[0, 2, 0, 2, 0xc0, 0x11]));
        body.extend(module_diff_block(&[ModuleDiff {
            api: 0,
            slot: 2,
            ident: 0x999,
            state: 1,
            submodules: vec![SubmoduleDiff {
                subslot: 1,
                ident: 7,
                state: 0x8000 | (2 << 11),
            }],
        }]));
        let c = connected(&body).unwrap();
        assert_eq!(
            (c.ar, c.session, c.input_frame_id, c.output_frame_id),
            (ar, 7, 0xc010, 0xc011)
        );
        let text = c.differences[0].text();
        assert_eq!(text[0], "slot 2: wrong module (the device has 0x00000999)");
        assert!(text[1].contains("wrong submodule"));
        assert!(connected(&[]).is_err());
        let (kind, back, session, command) =
            control_fields(&control(CONTROL_PRM_END_REQ, ar, 7, PRM_END)).unwrap();
        assert_eq!((kind, back, session, command), (0x0110, ar, 7, 1));
        assert_eq!(
            record_header(WRITE_REQ_HEADER, 0, ar, 0, 0, 1, 4096, 4, None).len(),
            64
        );
    }

    #[test]
    fn identification_and_real_modules_are_read() {
        let mut b = vec![0x01, 0x1d];
        b.extend_from_slice(b"750-375             ");
        b.extend_from_slice(b"1234567890      ");
        b.extend_from_slice(&[0, 1, b'V', 2, 8, 1]);
        b.extend_from_slice(&[0; 10]);
        let id = identification(&block(I_AND_M_0, 0, &b)).unwrap();
        assert_eq!(
            (id.order.as_str(), id.software.as_str(), id.hardware),
            ("750-375", "V2.8.1", 1)
        );
        let mut b = vec![0, 1, 0, 0, 0, 0, 0, 2];
        b.extend_from_slice(&[0, 0, 0x0b, 0, 0x01, 0x77, 0, 1, 0, 1, 0x1a, 0, 0, 0]);
        b.extend_from_slice(&[0, 1, 0, 0, 0x88, 0x01, 0, 1, 0, 1, 0x43, 0, 0, 3]);
        let real = real_identification(&block(REAL_IDENTIFICATION, 1, &b)).unwrap();
        assert_eq!(real[0], (0, 0, 0x0b00_0177, vec![(1, 0x1a00_0000)]));
        assert_eq!(real[1].2, 0x8801);
    }
}
